//! Overlay pages (ADR 6.3, decision 40): pages the user scrolled up, which are not placed.
//!
//! Frames the user scrolled through chain by their shared rows into a strip (replay/scroll.rs).
//! A strip block that lies on the placed page's own rows is the ledger's block. The other blocks
//! of a strip are compared with the ledger blocks at their place, found by the known blocks: a
//! block equal to one of them, whose neighbours are that block's neighbours, is covered, anything
//! else is a gap with its text, after the nearest block above that stands in the ledger. A strip with no unique place, a dialog and a pager page have no
//! screen evidence for where they lie: every block is a gap, once per key (the block above, the
//! block, the block below, as the page shows them) with the most copies one page showed. Equal
//! text never covers, text and neighbours cannot say which occurrence a page shows. A top cut
//! that continues exactly one ledger block is stitched into it.

use super::matching::{collapse, identity, stitch};
use super::{Body, Gap, Item, Ledger};
use crate::transcript::{Block, BlockKind};
use std::collections::{HashMap, HashSet};

/// The block above, the block and the block below on one page, collapsed texts.
type Neighbours = (Option<String>, String, Option<String>);

/// A key of the store: the neighbours, and for a dialog page its episode, the number of pages the
/// window placed before it. A dialog drawn again after a placed page is another dialog (ADR 58.9).
pub(super) type StoreKey = (Neighbours, Option<u64>);

/// The blocks of a strip of overlay frames and which of them are the placed page's own.
#[derive(Clone)]
pub(super) struct Strip {
    blocks: Vec<Block>,
    known: Vec<bool>,
    time_ms: u64,
    /// Every frame was drawn under the new-messages pill: a scroll-back view (decision 63).
    scrollback: bool,
}

/// A block seen on overlay pages.
#[derive(Clone)]
pub(super) struct Seen {
    block: Block,
    time_ms: u64,
    /// The most copies of this key one page showed.
    count: usize,
    /// The blocks above it on its page, nearest first, to find a neighbour the ledger knows.
    up: Vec<String>,
    /// Every page that showed this key was a scroll-back view (decision 63): the numbers of
    /// those strips, `None` when a page of another kind showed it too.
    scrollback: Option<Vec<usize>>,
}

/// A scroll-back block that is a redraw needs at least this many non-blank rows (decision 63).
const REDRAW_MIN_ROWS: usize = 2;

impl Ledger {
    /// A page the ledger does not place (an overlay, a tied or scrolled-up page): all its blocks,
    /// top to bottom, go to the store (see the module doc). Texts are compared by `identity`, the
    /// counter of a running tool row left out, so a ticking neighbour is the same key.
    pub fn skipped_page(&mut self, blocks: &[Block], time_ms: u64) {
        self.stored_page(blocks, &vec![false; blocks.len()], time_ms, None);
    }

    /// A page the ledger does not place, as it shows its blocks: `skip[i]` blocks are neighbours
    /// of their page and only not stored (the strip's rows on the placed page). The keys of the
    /// stored blocks are built from the page as shown, so a skipped block never shifts them.
    fn stored_page(
        &mut self,
        blocks: &[Block],
        skip: &[bool],
        time_ms: u64,
        scrollback: Option<Vec<usize>>,
    ) {
        self.now_ms = self.now_ms.max(time_ms);
        self.store(blocks, skip, time_ms, None, scrollback);
    }

    /// A dialog page over the conversation (only unknown blocks): stored like `skipped_page`,
    /// keyed by its episode too.
    pub(super) fn skipped_dialog(&mut self, blocks: &[Block], time_ms: u64) {
        self.store(
            blocks,
            &vec![false; blocks.len()],
            time_ms,
            Some(self.placed_pages),
            None,
        );
    }

    fn store(
        &mut self,
        blocks: &[Block],
        skip: &[bool],
        time_ms: u64,
        episode: Option<u64>,
        scrollback: Option<Vec<usize>>,
    ) {
        let norms: Vec<String> = blocks.iter().map(identity).collect();
        // The rows of a dialog or a pager are no conversation blocks, their neighbours say
        // nothing: such a page is keyed by its texts alone.
        // A dialog sits on the conversation: the window's blocks, nearest first, are above it.
        let above: Vec<String> = self
            .window
            .iter()
            .rev()
            .map(|l| identity(&l.block))
            .collect();
        // A block skipped as a neighbour is not stored, the page is still the page as shown.
        let alone = blocks.iter().all(|b| b.kind == BlockKind::Unknown);
        let keys: Vec<Option<StoreKey>> = (0..norms.len())
            .map(|i| {
                if skip.get(i).copied().unwrap_or(false) {
                    return None;
                }
                if alone {
                    return Some(((None, norms[i].clone(), None), episode));
                }
                let around = (
                    i.checked_sub(1).map(|a| norms[a].clone()),
                    norms[i].clone(),
                    norms.get(i + 1).cloned(),
                );
                Some((around, episode))
            })
            .collect();
        let mut copies: HashMap<&StoreKey, usize> = HashMap::new();
        for key in keys.iter().flatten() {
            *copies.entry(key).or_default() += 1;
        }
        for (i, key) in keys.iter().enumerate() {
            let Some(key) = key else { continue };
            let count = copies[key];
            match self.overlay_keys.get(key) {
                Some(&at) => {
                    let seen = &mut self.overlay[at];
                    seen.count = seen.count.max(count);
                    seen.scrollback = match (seen.scrollback.take(), &scrollback) {
                        (Some(mut was), Some(now)) => {
                            was.extend(now);
                            Some(was)
                        }
                        _ => None,
                    };
                }
                None => {
                    self.overlay_keys.insert(key.clone(), self.overlay.len());
                    self.overlay.push(Seen {
                        block: blocks[i].clone(),
                        time_ms,
                        count,
                        up: norms[..i]
                            .iter()
                            .rev()
                            .cloned()
                            .chain(if alone { above.clone() } else { Vec::new() })
                            .collect(),
                        scrollback: scrollback.clone(),
                    });
                }
            }
        }
    }

    /// A strip of overlay frames, its blocks top to bottom and which of them lie on the placed
    /// page's own rows. Resolved at the end (see the module doc).
    pub fn scrolled(&mut self, blocks: &[Block], known: &[bool], time_ms: u64) {
        self.push_strip(blocks, known, time_ms, false);
    }

    /// A strip drawn under the new-messages pill on every frame: a scroll-back view (decision 63).
    pub fn scrolled_back(&mut self, blocks: &[Block], known: &[bool], time_ms: u64) {
        self.push_strip(blocks, known, time_ms, true);
    }

    fn push_strip(&mut self, blocks: &[Block], known: &[bool], time_ms: u64, scrollback: bool) {
        self.now_ms = self.now_ms.max(time_ms);
        self.strips.push(Strip {
            blocks: blocks.to_vec(),
            known: known.to_vec(),
            time_ms,
            scrollback,
        });
    }

    /// At the end: strips are covered by the ledger or gaps at their place, the rest of the
    /// store is a gap per key.
    pub(super) fn resolve_overlay(&mut self) {
        let strips = std::mem::take(&mut self.strips);
        if strips.is_empty() && self.overlay.is_empty() {
            return;
        }
        // The ledger blocks in order, with their place in `items`.
        let (places, norms, gap): (Vec<usize>, Vec<String>, Vec<bool>) = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, i)| match &i.body {
                Body::Block { block, .. } => Some((at, identity(block), false)),
                // A text the ledger holds as a gap is held, a copy of it at its place is covered.
                Body::Gap(Gap::Unclassified(text)) => {
                    Some((at, identity(&unknown_block(text)), true))
                }
                _ => None,
            })
            .fold(
                Default::default(),
                |(mut p, mut n, mut g), (at, norm, is_gap)| {
                    p.push(at);
                    n.push(norm);
                    g.push(is_gap);
                    (p, n, g)
                },
            );
        let mut index: HashMap<&str, Vec<usize>> = HashMap::new();
        for (j, norm) in norms.iter().enumerate() {
            index.entry(norm).or_default().push(j);
        }
        let known = Known {
            norms: &norms,
            gap: &gap,
            places: &places,
            index: &index,
        };
        let mut gaps = Gaps::default();
        let mut done: HashSet<Neighbours> = HashSet::new();
        for (k, strip) in strips.into_iter().enumerate() {
            self.resolve_strip(k, strip, &known, &mut gaps, &mut done);
        }
        let seen = std::mem::take(&mut self.overlay);
        self.overlay_keys.clear();
        // The items are final here (the window is committed, later steps only add items): every
        // whole row of what becomes output, collapsed, with the items that hold it.
        let rows_of = |text: &str| -> Vec<String> {
            text.lines()
                .map(collapse)
                .filter(|r| !r.is_empty())
                .collect()
        };
        // Per item its rows in order, empty for an item that is no output.
        let mut item_rows: Vec<Vec<String>> = vec![Vec::new(); self.items.len()];
        // The items each row stands in, to find the candidates of a block by its first row.
        let mut row_at: HashMap<String, Vec<usize>> = HashMap::new();
        // (holder item, strip) pairs a redraw took.
        let mut used: HashSet<(usize, usize)> = HashSet::new();
        for (n, i) in self.items.iter().enumerate() {
            let text = match &i.body {
                Body::Block { block, .. } if block.kind != BlockKind::Cut => &block.text,
                Body::Gap(Gap::Unclassified(t)) => t,
                _ => continue,
            };
            item_rows[n] = rows_of(text);
            for r in &item_rows[n] {
                row_at.entry(r.clone()).or_default().push(n);
            }
        }
        for s in seen {
            if s.block.kind == BlockKind::Cut && self.stitch_overlay(&s.block) {
                continue;
            }
            // A copy of a scroll-back block that an earlier item holds row for row is a redraw of
            // it (decision 63): no gap, a record on that item. The item left the window at or
            // before the block was seen, and covers one copy per strip, the other copies stay
            // gaps. An item without a window block never left the window: it holds nothing.
            let mut copies = s.count;
            if let Some(strips) = &s.scrollback {
                let rows = rows_of(&s.block.text);
                let text = collapse(&s.block.text);
                while copies > 0 {
                    let free = |n: usize| {
                        self.items[n].id.is_some_and(|id| {
                            self.left_ms.get(&id).is_some_and(|&t| t <= s.time_ms)
                        }) && strips.iter().all(|k| !used.contains(&(n, *k)))
                    };
                    let Some(holder) =
                        redraw_holder(&rows, s.time_ms, (&row_at, &item_rows), &self.items, free)
                    else {
                        break;
                    };
                    used.extend(strips.iter().map(|k| (holder, *k)));
                    self.items[holder].redraws.push((text.clone(), s.time_ms));
                    copies -= 1;
                }
            }
            // The nearest neighbour above that stands once in the ledger gives the place.
            let anchor = s.up.iter().find_map(|up| {
                let mut at = index.get(up.as_str()).into_iter().flatten();
                at.next().filter(|_| at.next().is_none())
            });
            // One gap per key across pages, as many as one page showed copies of it.
            for _ in 0..copies {
                let item = gap_item(&s.block, s.time_ms);
                match anchor {
                    Some(&j) => gaps.put(Some(places[j]), item),
                    None => gaps.put_by_time(&self.items, s.time_ms, item),
                }
            }
        }
        self.counts.gaps_added += gaps.count as u64;
        self.items = gaps.insert_into(std::mem::take(&mut self.items));
    }

    /// One strip: its blocks on the placed page's rows are the ledger's, the others are compared
    /// with the ledger block at their place. Without a unique place they go to the store.
    fn resolve_strip(
        &mut self,
        k: usize,
        strip: Strip,
        known: &Known,
        gaps: &mut Gaps,
        done: &mut HashSet<Neighbours>,
    ) {
        let sn: Vec<String> = strip.blocks.iter().map(identity).collect();
        let placed = place_of(&sn, &strip.known, known.index);
        let Some(d) = placed else {
            let view = strip.scrollback.then(|| vec![k]);
            self.stored_page(&strip.blocks, &strip.known, strip.time_ms, view);
            return;
        };
        // The ledger blocks around the place, in order, against the strip's blocks: the blocks of
        // the strip and the ledger that stand in the same order are the same blocks. Blocks the
        // two split differently shift each other's index, the order does not change.
        let width = sn.len();
        let lo = usize::try_from(d - width as i64)
            .unwrap_or(0)
            .min(known.norms.len());
        let hi = usize::try_from(d + 2 * width as i64)
            .unwrap_or(0)
            .clamp(lo, known.norms.len());
        let pos: Vec<Option<usize>> = in_order(&sn, &known.norms[lo..hi])
            .into_iter()
            .map(|p| p.map(|p| p + lo))
            .collect();
        // A block is covered when it is exactly one ledger block and the strip blocks above and
        // below it are exactly the ledger blocks above and below that one, with only gaps of the
        // ledger between them. A block of the placed page is covered by its rows. The strip's
        // top edge, or a block cut by it, has nothing to line up with.
        let next_to = |q: usize, p: usize| q < p && (q + 1..p).all(|r| known.gap[r]);
        let lined_up = |j: usize| {
            let Some(p) = pos[j] else { return false };
            let edge = j == 0 || (j == 1 && strip.blocks[0].kind == BlockKind::Cut);
            let above = edge || pos[j - 1].is_some_and(|q| next_to(q, p));
            let below = j + 1 == sn.len() || pos[j + 1].is_some_and(|q| next_to(p, q));
            above && below
        };
        // A run of strip blocks that line up one after the other must reach a placed-page block
        // that stands at its ledger place: equal text and neighbours alone prove no place.
        let mut anchored = vec![false; sn.len()];
        let mut start = 0;
        for j in 0..=sn.len() {
            let joined = j < sn.len()
                && j > 0
                && matches!((pos[j - 1], pos[j]), (Some(q), Some(p)) if next_to(q, p));
            if joined {
                continue;
            }
            if j > start {
                let at_place = |k: usize| pos[k].is_some_and(|p| p as i64 == d + k as i64);
                let ok = (start..j).any(|k| strip.known[k] && at_place(k));
                anchored[start..j].iter_mut().for_each(|a| *a = ok);
            }
            start = j;
        }
        let covered: Vec<bool> = (0..sn.len())
            .map(|j| strip.known[j] || (lined_up(j) && anchored[j]))
            .collect();
        for j in (0..sn.len()).filter(|&j| !covered[j]) {
            let block = &strip.blocks[j];
            if block.kind == BlockKind::Cut && self.stitch_overlay(block) {
                continue;
            }
            let key = (
                j.checked_sub(1).map(|a| sn[a].clone()),
                sn[j].clone(),
                sn.get(j + 1).cloned(),
            );
            if !done.insert(key) {
                continue;
            }
            // After the nearest block above that stands in the ledger, else before the nearest
            // one below.
            let above = (0..j).rev().find_map(|k| pos[k]);
            let below = (j + 1..sn.len()).find_map(|k| pos[k]);
            let item = gap_item(block, strip.time_ms);
            match (above, below) {
                (Some(p), _) => gaps.put(Some(known.places[p]), item),
                (None, Some(p)) => gaps.put(known.places[p].checked_sub(1), item),
                (None, None) => gaps.put_by_time(&self.items, strip.time_ms, item),
            }
        }
    }

    /// A top cut that continues exactly one ledger block, 2 rows of overlap or more, is that
    /// block's own end: the text is stitched into it (ADR 6.4).
    fn stitch_overlay(&mut self, cut: &Block) -> bool {
        let mut found = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, i)| match &i.body {
                Body::Block { block, .. }
                    if !matches!(block.kind, BlockKind::Unknown | BlockKind::Cut) =>
                {
                    stitch(&block.text, &cut.text).map(|text| (at, text))
                }
                _ => None,
            });
        let Some((at, text)) = found.next() else {
            return false;
        };
        if found.next().is_some() {
            return false;
        }
        if let Body::Block { block, key } = &mut self.items[at].body {
            block.text = text;
            *key = super::matching::Key::of(block);
        }
        true
    }
}

/// Where the ledger block of a strip's known blocks lies: `ledger index - strip index`, when
/// one offset fits more known blocks than any other.
fn place_of(strip: &[String], known: &[bool], index: &HashMap<&str, Vec<usize>>) -> Option<i64> {
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for (j, norm) in strip.iter().enumerate().filter(|&(j, _)| known[j]) {
        for &p in index.get(norm.as_str()).into_iter().flatten() {
            *votes.entry(p as i64 - j as i64).or_default() += 1;
        }
    }
    let best = votes.values().copied().max()?;
    let mut top = votes.iter().filter(|&(_, &n)| n == best);
    let (&d, _) = top.next()?;
    top.next().is_none().then_some(d)
}

/// The longest run of strip blocks that stand in the same order among the ledger blocks, equal
/// by identity: the ledger index of each strip block that is in it. Of equally long runs, each
/// block takes its latest ledger block, the one nearest the place the strip was found at.
fn in_order(strip: &[String], ledger: &[String]) -> Vec<Option<usize>> {
    let same = |s: &str, l: &str| s == l;
    let (m, n) = (strip.len(), ledger.len());
    let mut best = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            best[i][j] = if same(&strip[i], &ledger[j]) {
                best[i + 1][j + 1] + 1
            } else {
                best[i + 1][j].max(best[i][j + 1])
            };
        }
    }
    let mut out = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if best[i][j + 1] == best[i][j] {
            j += 1;
        } else if same(&strip[i], &ledger[j]) && best[i][j] == best[i + 1][j + 1] + 1 {
            out[i] = Some(j);
            i += 1;
            j += 1;
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// The ledger blocks in order, the item each one is and where each text stands.
struct Known<'a> {
    norms: &'a [String],
    /// Per ledger block: it is a gap, the ledger's own doubt and no block.
    gap: &'a [bool],
    places: &'a [usize],
    index: &'a HashMap<&'a str, Vec<usize>>,
}

/// The gaps to insert, by the item they follow.
#[derive(Default)]
struct Gaps {
    front: Vec<Item>,
    after: HashMap<usize, Vec<Item>>,
    count: usize,
}

impl Gaps {
    /// After the item `at`, before all items when `None`.
    fn put(&mut self, at: Option<usize>, item: Item) {
        self.count += 1;
        match at {
            Some(at) => self.after.entry(at).or_default().push(item),
            None => self.front.push(item),
        }
    }

    /// A gap no neighbour places: after the last item that is not later than its page, before
    /// all items when every item is. The page time is all the evidence there is.
    fn put_by_time(&mut self, items: &[Item], time_ms: u64, item: Item) {
        self.put(items.iter().rposition(|i| i.time_ms <= time_ms), item);
    }

    fn insert_into(mut self, items: Vec<Item>) -> Vec<Item> {
        let mut out = Vec::with_capacity(items.len() + self.count);
        out.append(&mut self.front);
        for (at, item) in items.into_iter().enumerate() {
            out.push(item);
            out.extend(self.after.remove(&at).into_iter().flatten());
        }
        out
    }
}

/// The item that holds the rows of a scroll-back block as one run of whole rows in the same order,
/// first seen at or before it and `free`: the latest such item, the later one on equal time.
/// `None` below `REDRAW_MIN_ROWS` rows or when no one item holds that run. Rows are the non-blank
/// rows on both sides, so a blank row inside the holder does not break a run.
fn redraw_holder(
    rows: &[String],
    time_ms: u64,
    (row_at, item_rows): (&HashMap<String, Vec<usize>>, &[Vec<String>]),
    items: &[Item],
    free: impl Fn(usize) -> bool,
) -> Option<usize> {
    if rows.len() < REDRAW_MIN_ROWS {
        return None;
    }
    row_at
        .get(&rows[0])?
        .iter()
        .copied()
        // First seen at or before the block. Equivalent today: `free` needs a window block that
        // left at or before it, and an item is first seen before it leaves (time_ms <= left_ms
        // <= time). Kept to guard a later change to `free` or to the times.
        .filter(|&n| items[n].time_ms <= time_ms && free(n))
        .filter(|&n| item_rows[n].windows(rows.len()).any(|w| w == rows))
        .max_by_key(|&n| (items[n].time_ms, n))
}

fn unknown_block(text: &str) -> Block {
    Block {
        kind: BlockKind::Unknown,
        text: text.to_string(),
        collapsed: false,
        repeat: None,
    }
}

fn gap_item(block: &Block, time_ms: u64) -> Item {
    Item {
        time_ms,
        redrawn: false,
        body: Body::Gap(Gap::Unclassified(block.text.clone())),
        frames: u32::MAX,
        versions: 1,
        id: None,
        redraws: Vec::new(),
        origin: None,
    }
}
