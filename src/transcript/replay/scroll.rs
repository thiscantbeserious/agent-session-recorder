//! Scroll continuity of overlay pages (ADR 6.3, decision 40).
//!
//! When the user scrolls up from a placed page, each overlay frame shows rows of the frame before
//! it, moved by some rows. Two frames chain by a shift only when every overlapping row agrees (see
//! `shift`). The frames of one chain are laid over each other into one strip of rows, where each
//! row has a place (its row on the placed page, rows above it are negative). A row that still
//! equals the placed page's row at its place is the placed page's own, the ledger already holds it.
//! Everything else is new to the ledger.
//!
//! A frame that does not chain, or that draws other text over a row an earlier frame drew,
//! ends the strip and starts the next one.

use crate::transcript::ledger::screen_row_identity;
use crate::transcript::Row;
use std::collections::{BTreeMap, HashMap};

/// Puts back what the screen blinked away in a frame, from the frame before
/// (`Agent::restore_blinked`).
pub(super) type Restore<'a> = &'a dyn Fn(&mut [Row], &[Row]);

/// The rows of one chain of overlay frames, top to bottom.
pub(super) struct Strip {
    pub rows: Vec<Row>,
    /// Per row: it is the placed page's own row, unchanged.
    pub known: Vec<bool>,
    pub time_ms: u64,
    /// The cast event index of the strip's first overlay frame.
    pub event: u64,
    /// The rows the strip did not keep, with their drop rule (ADR 7.3): `strip-overwritten` for a
    /// strip row a later row took the place of, `strip-held` for a new row whose words the strip
    /// row already holds.
    pub dropped: Vec<(&'static str, Row)>,
    /// Every frame of the strip was drawn under the new-messages pill: a scroll-back view.
    pub pill_only: bool,
}

/// One row of the strip and where it came from.
#[derive(Clone)]
struct Cell {
    row: Row,
    known: bool,
    /// The words the agent left of a row it drew over, what the row is compared on.
    cover: Cover,
}

/// Per row: `Some((before, after))` when the agent drew over the row (the pill inside it) or it is
/// a row that says little, the words it still shows of its own text before and after the drawing.
/// `None` for a row as drawn. A row the agent hides is blank.
pub(super) type Cover = Option<(String, String)>;

#[derive(Default)]
pub(super) struct Scroll {
    /// The frame before (the placed page for the first overlay frame), and the place of its
    /// first row in the strip.
    prev: Vec<Row>,
    /// Per row of `prev`, see `Cover`.
    prev_cover: Vec<Cover>,
    offset: i64,
    /// The rows of the strip, empty until the first overlay frame.
    cells: BTreeMap<i64, Cell>,
    frames: usize,
    time_ms: u64,
    event: u64,
    /// The rows `lay` did not keep since the strip started, see `Strip::dropped`.
    dropped: Vec<(&'static str, Row)>,
    /// The strip so far holds only pill frames, and whether the frame before was one.
    pill_only: Option<bool>,
    last_pill: bool,
}

impl Scroll {
    /// A placed page ends any strip, its rows are what the next overlay frame is laid over. The
    /// caller takes the strip first.
    pub(super) fn place(&mut self, rows: &[Row], cover: &[Cover]) {
        self.prev = rows.to_vec();
        self.prev_cover = cover.to_vec();
        self.offset = 0;
        self.cells.clear();
        self.frames = 0;
        self.pill_only = None;
    }

    /// An overlay frame, with its `Cover` per row. When it
    /// does not chain to the frame before, or draws other text over a row an earlier frame drew,
    /// the strip so far is returned and the frame starts the next one.
    pub(super) fn add(
        &mut self,
        rows: &[Row],
        cover: &[Cover],
        time_ms: u64,
        event: u64,
        restore: Restore,
        pill: bool,
    ) -> Option<Strip> {
        let last_pill = std::mem::replace(&mut self.last_pill, pill);
        let marked = |c: &[Cover]| c.iter().map(Option::is_some).collect::<Vec<bool>>();
        let found = shift(
            &self.prev,
            &marked(&self.prev_cover),
            rows,
            &marked(cover),
            restore,
        );
        let (k, rows) = match found {
            Some(fit) => {
                self.unblink(fit.prev);
                (Some(fit.k), fit.next)
            }
            None => (None, rows.to_vec()),
        };
        let offset = k
            .map(|k| self.offset - k)
            .filter(|&o| !self.contradicts(o, &rows, cover));
        if let (None, Some(k), true) = (offset, k, self.frames > 0) {
            // The frame chains but draws other text over a row an earlier frame drew: the strip so
            // far ends with that row, the frame before is the base of the next strip, its rows
            // are in the ended strip already (impl-boundaries-3, an animated label).
            let base_offset = self.offset;
            let old = self.cells.clone();
            let flushed = self.take();
            self.pill_only = Some(last_pill && pill);
            self.cells = old;
            self.offset = base_offset;
            self.time_ms = time_ms;
            self.event = event;
            self.lay_base(false);
            self.offset = base_offset - k;
            self.lay(&rows, cover);
            return flushed;
        }
        let Some(offset) = offset else {
            let flushed = self.take();
            self.pill_only = Some(pill);
            self.cells.clear();
            self.prev = Vec::new();
            self.prev_cover = Vec::new();
            self.offset = 0;
            self.time_ms = time_ms;
            self.event = event;
            self.lay(&rows, cover);
            return flushed;
        };
        if self.frames == 0 {
            // The first frame lies over the placed page: its rows are the ledger's own.
            self.time_ms = time_ms;
            self.event = event;
            self.lay_base(true);
        }
        self.offset = offset;
        self.pill_only = Some(self.pill_only.unwrap_or(true) && pill);
        self.lay(&rows, cover);
        None
    }

    /// The frame before, at the current offset, as the strip's first rows. On the first frame
    /// they are the placed page's own. On a restart only the rows the ended strip held as the
    /// placed page's stay known, an overlay row never places or covers anything by its text.
    fn lay_base(&mut self, first: bool) {
        let old = std::mem::take(&mut self.cells);
        let covers = std::mem::take(&mut self.prev_cover);
        for (j, row) in std::mem::take(&mut self.prev).into_iter().enumerate() {
            let at = self.offset + j as i64;
            let known = first
                || old
                    .get(&at)
                    .is_some_and(|c| c.known && c.row.text == row.text);
            let cell = Cell::new(row, covers.get(j).cloned().flatten(), known);
            self.cells.insert(at, cell);
        }
    }

    /// The frame before with the markers put back that it blinked away and the new frame shows:
    /// in the strip too, where the strip still holds that frame's row.
    fn unblink(&mut self, prev: Vec<Row>) {
        for (j, (old, new)) in self.prev.iter().zip(&prev).enumerate() {
            if old.text == new.text {
                continue;
            }
            if let Some(c) = self.cells.get_mut(&(self.offset + j as i64)) {
                if c.row.text == old.text {
                    c.row = new.clone();
                }
            }
        }
        self.prev = prev;
    }

    /// The rows of the frame at the current offset. A row that differs from the strip's takes its
    /// place and is no longer the placed page's own, unless the strip's holds all its words.
    fn lay(&mut self, rows: &[Row], cover: &[Cover]) {
        for (i, row) in rows.iter().enumerate() {
            let at = self.offset + i as i64;
            let new = Cell::new(row.clone(), cover.get(i).cloned().flatten(), false);
            // The strip keeps its row only when it holds every word of the new one, else the new
            // row takes the place: it holds the strip's row, or the two cannot be one row (a
            // restart or a known row, the strip's row is in the ended strip or the ledger).
            let keep = self.cells.get(&at).is_some_and(|c| c.holds(&new));
            let differs = |a: &Row, b: &Row| a.text != b.text && !a.text.trim().is_empty();
            match self.cells.get(&at) {
                Some(c) if keep && differs(&new.row, &c.row) => {
                    self.dropped.push(("strip-held", new.row.clone()))
                }
                Some(c) if !keep && differs(&c.row, &new.row) => {
                    self.dropped.push(("strip-overwritten", c.row.clone()))
                }
                _ => {}
            }
            if !keep {
                self.cells.insert(at, new);
            }
        }
        self.prev = rows.to_vec();
        self.prev_cover = cover.to_vec();
        self.frames += 1;
    }

    /// The strip so far, when a frame of it was seen.
    pub(super) fn take(&mut self) -> Option<Strip> {
        if self.frames == 0 || self.cells.is_empty() {
            return None;
        }
        let cells = std::mem::take(&mut self.cells);
        self.frames = 0;
        Some(Strip {
            rows: cells.values().map(|c| c.row.clone()).collect(),
            known: cells.values().map(|c| c.known).collect(),
            time_ms: self.time_ms,
            event: self.event,
            dropped: std::mem::take(&mut self.dropped),
            pill_only: self.pill_only.take().unwrap_or(false),
        })
    }

    /// A row of the frame lies over a row an earlier overlay frame drew and the two cannot be one
    /// row (`Cell::fits`), whatever either says. A known row that changed is no contradiction, the
    /// ledger holds its old text and `lay` makes the new text a row to check against the ledger.
    fn contradicts(&self, offset: i64, rows: &[Row], cover: &[Cover]) -> bool {
        rows.iter().enumerate().any(|(i, row)| {
            self.cells.get(&(offset + i as i64)).is_some_and(|c| {
                let new = Cell::new(row.clone(), cover.get(i).cloned().flatten(), false);
                !c.known && !c.fits(&new)
            })
        })
    }
}

impl Cell {
    fn new(row: Row, cover: Cover, known: bool) -> Self {
        Self { row, known, cover }
    }

    /// What the row still shows of its own text: the words before and after a drawing over it,
    /// else its text and nothing after, identity-normalised.
    fn words(&self) -> (String, String) {
        match &self.cover {
            Some((before, after)) => (screen_row_identity(before), screen_row_identity(after)),
            None => (screen_row_identity(&self.row.text), String::new()),
        }
    }

    /// `new` at the place of this row can be the same row: one of the two holds every word the
    /// other shows, so keeping that one loses nothing.
    fn fits(&self, new: &Cell) -> bool {
        self.holds(new) || new.holds(self)
    }

    /// This row shows every word `other` shows of its own text: `other` says nothing, both are
    /// the same row or this one grew from it, or the words `other` shows before and after a
    /// drawing over it begin and end this row's text. A drawn-over row holds another only within
    /// its words before the drawing.
    fn holds(&self, other: &Cell) -> bool {
        let (o1, o2) = other.words();
        if o1.is_empty() && o2.is_empty() {
            return true;
        }
        let (s1, s2) = self.words();
        match (self.cover.is_some(), other.cover.is_some()) {
            (false, false) => same_or_grown(&other.row.text, &self.row.text),
            (false, true) => s1.starts_with(&o1) && s1.ends_with(&o2),
            (true, false) => s1.starts_with(&o1),
            (true, true) => s1.starts_with(&o1) && s2.ends_with(&o2),
        }
    }
}

/// Two rows are the same row: equal text, or equal but for a running counter (decision 30).
fn same(a: &str, b: &str) -> bool {
    a == b || screen_row_identity(a) == screen_row_identity(b)
}

/// `new` is the row `old`, or `old` grew in place (a streaming text).
fn same_or_grown(old: &str, new: &str) -> bool {
    let old = old.trim_end();
    same(old, new) || (!old.trim().is_empty() && new.trim_end().starts_with(old))
}

/// A shift that fits: `k` and both frames with the markers put back that one of them blinked away.
struct Fit {
    k: i64,
    next: Vec<Row>,
    prev: Vec<Row>,
}

/// How many rows the frame `next` moved against `prev`: the row at `i` of `next` is the row at
/// `i - k` of `prev`, with the markers put back that either frame blinked away. Trusted only
/// when it is the clear best by equal rows, every overlapping pair of non-blank rows that is not
/// marked is the same row or grew in place (`same_or_grown`), at least 2 of them are equal and at least 1 of those is
/// unique on both frames by its exact text. A real scroll has no mismatch, so one mismatch means
/// the shift is wrong.
fn shift(
    prev: &[Row],
    prev_marked: &[bool],
    next: &[Row],
    next_marked: &[bool],
    restore: Restore,
) -> Option<Fit> {
    let marked = |m: &[bool], i: usize| m.get(i).copied().unwrap_or(false);
    let mut at: HashMap<&str, Vec<usize>> = HashMap::new();
    let said = |&(j, row): &(usize, &Row)| !marked(prev_marked, j) && !row.text.trim().is_empty();
    for (j, row) in prev.iter().enumerate().filter(said) {
        at.entry(row.text.trim_end()).or_default().push(j);
    }
    let mut counts: HashMap<i64, usize> = HashMap::new();
    for (i, row) in next.iter().enumerate() {
        for &j in at.get(row.text.trim_end()).into_iter().flatten() {
            *counts.entry(i as i64 - j as i64).or_default() += 1;
        }
    }
    let mut fits: Vec<(i64, usize)> = counts.into_iter().filter(|&(_, n)| n >= 2).collect();
    fits.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k));
    let k = match fits.as_slice() {
        [] => return None,
        [(k, _)] => *k,
        [(k, best), (_, second), ..] if *best >= 2 * second => *k,
        _ => return None,
    };
    let under = |i: usize| {
        usize::try_from(i as i64 - k)
            .ok()
            .filter(|&j| j < prev.len())
    };
    let aligned: Vec<Row> = (0..next.len())
        .map(|i| match under(i) {
            Some(j) => prev[j].clone(),
            None => Row::new("", next[i].first),
        })
        .collect();
    let mut fixed = next.to_vec();
    restore(&mut fixed, &aligned);
    let mut back = aligned.clone();
    restore(&mut back, next);
    let mut prev_fixed = prev.to_vec();
    for (i, row) in back.into_iter().enumerate() {
        if let Some(j) = under(i) {
            prev_fixed[j] = row;
        }
    }
    let mut here: HashMap<&str, usize> = HashMap::new();
    for row in &fixed {
        *here.entry(row.text.trim_end()).or_default() += 1;
    }
    let (mut equal, mut unique) = (0, false);
    for (i, row) in fixed.iter().enumerate() {
        let Some(j) = under(i).filter(|&j| !marked(next_marked, i) && !marked(prev_marked, j))
        else {
            continue;
        };
        let (a, b) = (row.text.trim_end(), prev_fixed[j].text.trim_end());
        if a.trim().is_empty() || b.trim().is_empty() {
            continue;
        }
        if !same_or_grown(b, a) {
            return None;
        }
        if a == b {
            equal += 1;
            unique |=
                here[a] == 1 && prev_fixed.iter().filter(|r| r.text.trim_end() == a).count() == 1;
        }
    }
    (equal >= 2 && unique).then_some(Fit {
        k,
        next: fixed,
        prev: prev_fixed,
    })
}
