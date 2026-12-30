//! The row canvas (ADR 69): one row sheet per terminal width, fed by the pages the ledger
//! placed, each row with the window block id it showed. A strip block is known by id when its rows
//! stand at the strip's one place on the sheet and all carry one id, the ledger then checks the
//! item of that id holds it whole (ledger/overlay.rs). The canvas never writes to the output.
//!
//! Placement rests on row equality alone: the key is `screen_row_identity` (whitespace collapsed,
//! a running counter left out). Repeated rows are refused, not guessed: a candidate offset needs a
//! window of 4 rows (at least 2 non-blank, blanks as blanks) equal in order, every candidate is
//! scored by the non-blank rows equal at that offset, and two candidates with the top score are a
//! tie. A placed page replaces the rows from its top down to its bottom and cuts the rows under
//! it: in follow mode the page ends the conversation.

use crate::transcript::ledger::screen_row_identity;
use crate::transcript::Row;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// One canvas row: its key (`None` for a blank row) and the window block id it showed (`None` for
/// chrome, a held block or a page whose blocks the window does not hold one for one).
#[derive(Clone)]
struct Slot {
    key: Option<String>,
    block: Option<u64>,
    /// The block of the row was finished and not chrome when a page last showed the row here. A
    /// running or chrome block is not final, a later page may draw other rows at its place (a tool
    /// group that collapses, a tip under the spinner).
    done: bool,
}

#[derive(Default)]
struct Sheet {
    rows: Vec<Slot>,
    index: HashMap<String, BTreeSet<usize>>,
}

impl Sheet {
    fn reindex(&mut self) {
        self.index.clear();
        for (i, s) in self.rows.iter().enumerate() {
            if let Some(k) = &s.key {
                self.index.entry(k.clone()).or_default().insert(i);
            }
        }
    }

    fn push(&mut self, slot: Slot) {
        if let Some(k) = &slot.key {
            self.index
                .entry(k.clone())
                .or_default()
                .insert(self.rows.len());
        }
        self.rows.push(slot);
    }

    fn set(&mut self, at: usize, slot: Slot) {
        if let Some(k) = &self.rows[at].key {
            if let Some(set) = self.index.get_mut(k) {
                set.remove(&at);
            }
        }
        if let Some(k) = &slot.key {
            self.index.entry(k.clone()).or_default().insert(at);
        }
        self.rows[at] = slot;
    }
}

/// A page row as placement sees it: `None` is a blank row, `Some(None)` a row that says nothing
/// about what lies under it (hidden or drawn over), compared with nothing.
type Key = Option<Option<String>>;

enum Placed {
    At(i64),
    Tie,
    NoAnchor,
}

/// Rows per anchor window, blanks included and compared as blanks.
const WINDOW: usize = 4;
/// Non-blank rows an anchor window needs.
const MIN_TEXT: usize = 2;

#[derive(Default)]
pub(super) struct Canvas {
    width: usize,
    sheets: HashMap<usize, Sheet>,
    /// The offset of the last placed page on the current sheet: a page in follow mode moves down
    /// from it by at most a screen, or up by at most a screen when the content shrinks.
    live_at: Option<i64>,
    /// Refusals by name (`rc_tie`, `rc_no_anchor`, `rc_row_off_slot`, `rc_two_ids`).
    pub counts: BTreeMap<&'static str, u64>,
}

fn keys(rows: &[Row], wild: &dyn Fn(&Row) -> bool) -> Vec<Key> {
    let mut k: Vec<Key> = rows
        .iter()
        .map(|r| {
            if r.text.trim().is_empty() {
                None
            } else if wild(r) {
                Some(None)
            } else {
                Some(Some(screen_row_identity(&r.text)))
            }
        })
        .collect();
    while matches!(k.last(), Some(None)) {
        k.pop();
    }
    k
}

impl Canvas {
    pub(super) fn new(width: usize) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    fn bump(&mut self, k: &'static str, n: u64) {
        *self.counts.entry(k).or_default() += n;
    }

    fn place(sheet: &Sheet, page: &[Key], near: Option<(i64, i64)>) -> Placed {
        let mut cands: Vec<i64> = Vec::new();
        for i in 0..(page.len() + 1).saturating_sub(WINDOW) {
            let w = &page[i..i + WINDOW];
            let Some(Some(first)) = &w[0] else { continue };
            let text = w.iter().filter(|k| matches!(k, Some(Some(_)))).count();
            if text < MIN_TEXT || w.iter().any(|k| matches!(k, Some(None))) {
                continue;
            }
            let Some(set) = sheet.index.get(first) else {
                continue;
            };
            let (lo, hi) = near.map_or((0, usize::MAX), |(lo, hi)| {
                (
                    (lo + i as i64).max(0) as usize,
                    (hi + i as i64).max(0) as usize,
                )
            });
            for &j in set.range(lo..=hi) {
                let ok = (0..WINDOW).all(|d| match (&w[d], sheet.rows.get(j + d)) {
                    (Some(Some(a)), Some(s)) => s.key.as_deref() == Some(a.as_str()),
                    (None, Some(s)) => s.key.is_none(),
                    _ => false,
                });
                let o = j as i64 - i as i64;
                let inside = near.is_none_or(|(lo, hi)| (lo..=hi).contains(&o));
                if ok && inside && !cands.contains(&o) {
                    cands.push(o);
                }
            }
        }
        if cands.is_empty() {
            return Placed::NoAnchor;
        }
        let score = |o: i64| {
            page.iter()
                .enumerate()
                .filter(|(i, k)| {
                    let at = o + *i as i64;
                    match (k, (at >= 0).then(|| sheet.rows.get(at as usize)).flatten()) {
                        (Some(Some(a)), Some(s)) => s.key.as_deref() == Some(a.as_str()),
                        _ => false,
                    }
                })
                .count()
        };
        let mut scored: Vec<(usize, i64)> = cands.iter().map(|&o| (score(o), o)).collect();
        scored.sort_by(|a, b| b.cmp(a));
        if scored.len() > 1 && scored[0].0 == scored[1].0 {
            return Placed::Tie;
        }
        Placed::At(scored[0].1)
    }

    /// A terminal resize: the rows rewrap, the sheet of the new width takes over. The ids of the
    /// old sheet stay in it, they come back only when the width does.
    pub(super) fn resize(&mut self, width: usize) {
        if width == self.width {
            return;
        }
        self.width = width;
        self.live_at = None;
    }

    /// A page the ledger placed, with the window block id per row.
    pub(super) fn live(
        &mut self,
        rows: &[Row],
        ids: &[Option<u64>],
        running: &[bool],
        wild: &dyn Fn(&Row) -> bool,
    ) {
        let page = keys(rows, wild);
        if page.is_empty() {
            return;
        }
        let id = |i: usize| ids.get(i).copied().flatten();
        let done = |i: usize| !running.get(i).copied().unwrap_or(false);
        let sheet = self.sheets.entry(self.width).or_default();
        if sheet.rows.is_empty() {
            for (i, k) in page.iter().enumerate() {
                sheet.push(Slot {
                    key: k.clone().flatten(),
                    block: id(i),
                    done: done(i),
                });
            }
            self.live_at = Some(0);
            return;
        }
        let h = rows.len() as i64;
        let near = self.live_at.map(|at| (at - h, at + h));
        let o = match Self::place(sheet, &page, near) {
            Placed::At(o) => o,
            Placed::Tie => return,
            Placed::NoAnchor => {
                // A jump: the page starts a new segment after the sheet, nothing is cut.
                let n = sheet.rows.len();
                for (i, k) in page.iter().enumerate() {
                    sheet.push(Slot {
                        key: k.clone().flatten(),
                        block: id(i),
                        done: done(i),
                    });
                }
                self.live_at = Some(n as i64);
                return;
            }
        };
        let old_len = sheet.rows.len() as i64;
        let mut new_rows: Vec<Slot> = Vec::new();
        for (i, k) in page.iter().enumerate() {
            let at = o + i as i64;
            let key = k.clone().flatten();
            if at < 0 {
                new_rows.push(Slot {
                    key,
                    block: id(i),
                    done: done(i),
                });
            } else if at >= old_len {
                sheet.push(Slot {
                    key,
                    block: id(i),
                    done: done(i),
                });
            } else if matches!(k, Some(None)) {
                // A hidden row says nothing, the canvas keeps its row.
            } else if sheet.rows[at as usize].key != key {
                sheet.set(
                    at as usize,
                    Slot {
                        key,
                        block: id(i),
                        done: done(i),
                    },
                );
            } else {
                let s = &mut sheet.rows[at as usize];
                s.block = id(i);
                s.done = done(i);
            }
        }
        if !new_rows.is_empty() {
            new_rows.append(&mut sheet.rows);
            sheet.rows = new_rows;
            sheet.reindex();
        }
        self.live_at = Some(o.max(0));
        if old_len > o + page.len() as i64 {
            // The page ends above the sheet end: in follow mode it ends the conversation, the rows
            // under it are cut.
            let from = (o.max(0) + page.len() as i64) as usize;
            let cut: Vec<Slot> = sheet.rows.drain(from.min(sheet.rows.len())..).collect();
            for (i, s) in cut.iter().enumerate() {
                if let Some(k) = &s.key {
                    if let Some(set) = sheet.index.get_mut(k) {
                        set.remove(&(from + i));
                    }
                }
            }
        }
    }

    pub(super) fn rc_ids(
        &mut self,
        rows: &[Row],
        block_of: &[Option<usize>],
        try_block: &[bool],
        wild: &dyn Fn(&Row) -> bool,
    ) -> Vec<Option<u64>> {
        let mut out = vec![None; try_block.len()];
        let mut has_text = vec![false; try_block.len()];
        for (i, b) in block_of.iter().enumerate() {
            if let Some(b) = *b {
                if b < has_text.len() && !rows[i].text.trim().is_empty() {
                    has_text[b] = true;
                }
            }
        }
        let tried: Vec<bool> = (0..try_block.len())
            .map(|j| try_block[j] && has_text[j])
            .collect();
        let n = tried.iter().filter(|t| **t).count() as u64;
        if n == 0 {
            return out;
        }
        let page: Vec<Key> = rows
            .iter()
            .map(|r| {
                if r.text.trim().is_empty() {
                    None
                } else if wild(r) {
                    Some(None)
                } else {
                    Some(Some(screen_row_identity(&r.text)))
                }
            })
            .collect();
        let Some(sheet) = self.sheets.get(&self.width) else {
            self.bump("rc_no_anchor", n);
            return out;
        };
        let o = match Self::place(sheet, &page, None) {
            Placed::At(o) => o,
            Placed::Tie => {
                self.bump("rc_tie", n);
                return out;
            }
            Placed::NoAnchor => {
                self.bump("rc_no_anchor", n);
                return out;
            }
        };
        // ADR 69.5: a text row drawn over a placed row of a finished block with other text means
        // no real scroll drew this strip at that place, so no block of it is known
        // (`rc_strip_conflict`), not even one whose rows stand there. A row over nothing placed, a
        // blank slot, a row of no block or of a running or chrome block is no conflict, its own
        // block is refused below (`rc_row_off_slot`).
        let conflict = page.iter().enumerate().any(|(i, k)| {
            let at = o + i as i64;
            let held = (at >= 0)
                .then(|| sheet.rows.get(at as usize))
                .flatten()
                .filter(|s| s.block.is_some() && s.done)
                .and_then(|s| s.key.as_deref());
            matches!((k, held), (Some(Some(a)), Some(b)) if a != b)
        });
        if conflict {
            self.bump("rc_strip_conflict", n);
            return out;
        }
        let mut verdict: Vec<&'static str> = Vec::new();
        for (j, slot_out) in out.iter_mut().enumerate() {
            if !tried[j] {
                continue;
            }
            let mut ids: Vec<Option<u64>> = Vec::new();
            let mut off = false;
            for (i, k) in page.iter().enumerate() {
                if block_of[i] != Some(j) {
                    continue;
                }
                let at = o + i as i64;
                let slot = (at >= 0).then(|| sheet.rows.get(at as usize)).flatten();
                match (k, slot) {
                    (None, _) => {}
                    (Some(Some(a)), Some(s)) if s.key.as_deref() == Some(a.as_str()) => {
                        ids.push(s.block)
                    }
                    // A hidden or drawn-over row says nothing, it cannot prove its slot.
                    _ => off = true,
                }
            }
            if off {
                verdict.push("rc_row_off_slot");
                continue;
            }
            ids.dedup();
            match ids.as_slice() {
                [Some(id)] => *slot_out = Some(*id),
                _ => verdict.push("rc_two_ids"),
            }
        }
        for v in verdict {
            self.bump(v, 1);
        }
        out
    }
}
