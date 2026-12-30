//! A page scrolled up by a unique run (ADR 6.3): the run is the window's top, the blocks above it
//! stand at exact places before the window. A block covers only on equal text at its own place,
//! every other block is a gap at that place. No search: equal text elsewhere is no evidence.

use super::matching::{collapse, identity, stitch, Cand};
use super::{Body, Gap, Item, Ledger};
use crate::transcript::{Block, BlockKind};

impl Ledger {
    /// `above` are the page blocks above the run, `cut` the block cut at the page top above them.
    /// The block k places above the run faces the item k places before the window.
    pub(super) fn scrolled_above(&mut self, cut: Option<&Block>, above: &[Cand], time_ms: u64) {
        let key: Vec<String> = cut
            .into_iter()
            .chain(above.iter().map(|c| c.block))
            .map(|b| collapse(&b.text))
            .collect();
        // The same page as the last scrolled-up page, nothing in between: its blocks, the window top and the item
        // count equal what the last call left, so its gaps are already in and nothing came between.
        let top = self.window.first().map(|l| collapse(&l.block.text));
        if self
            .last_scrolled
            .as_ref()
            .is_some_and(|(k, len, t)| *k == key && *len == self.items.len() && *t == top)
        {
            return;
        }
        let facing = self.facing(cut, above);
        let blocks = cut.into_iter().chain(above.iter().map(|c| c.block));
        let mut gaps: Vec<(usize, Item)> = Vec::new();
        for (block, facing) in blocks.zip(facing) {
            let covered = facing.is_some_and(|at| covers(&self.items[at].body, block));
            if covered {
                continue;
            }
            let item = Item {
                time_ms,
                redrawn: false,
                body: Body::Gap(Gap::Unclassified(block.text.clone())),
                frames: u32::MAX,
                versions: 1,
                id: None,
                redraws: Vec::new(),
                origin: None,
                strips: Vec::new(),
            };
            // At its place: after the item it faces, before all items when it lies beyond them.
            gaps.push((facing.map_or(0, |at| at + 1), item));
        }
        self.counts.gaps_added += gaps.len() as u64;
        for (at, item) in gaps.into_iter().rev() {
            self.items.insert(at, item);
        }
        self.last_scrolled = Some((key, self.items.len(), top));
    }
    /// The blocks above a run that starts at the window's top are the items directly before the
    /// window, each at its own place: the page shows what the window let go, no scroll.
    pub(super) fn above_is_history(&self, cut: Option<&Block>, above: &[Cand]) -> bool {
        let blocks = cut.into_iter().chain(above.iter().map(|c| c.block));
        let facing = self.facing(cut, above);
        !facing.is_empty()
            && blocks
                .zip(facing)
                .all(|(b, at)| at.is_some_and(|at| covers(&self.items[at].body, b)))
    }

    /// Per block above the run (the cut first): the item at its place, k places before the window
    /// for the block k places above the run. None beyond the first item.
    fn facing(&self, cut: Option<&Block>, above: &[Cand]) -> Vec<Option<usize>> {
        let n = above.len() + usize::from(cut.is_some());
        // The last `n` items a page can show as blocks, from the end: no scan of the whole
        // history per page. An item that is still a window block is no history, the count stops.
        let mut shown: Vec<usize> = (0..self.items.len())
            .rev()
            .take_while(|&at| !self.in_window(&self.items[at]))
            .filter(|&at| {
                matches!(
                    self.items[at].body,
                    Body::Block { .. } | Body::Gap(Gap::Unclassified(_))
                )
            })
            .take(n)
            .collect();
        shown.reverse();
        (0..n)
            .map(|i| shown.len().checked_sub(n - i).map(|k| shown[k]))
            .collect()
    }
}

/// The item at a page block's place holds that block: equal text, or for a cut block the item's
/// own tail with nothing beyond its end (ADR 6.4).
fn covers(body: &Body, block: &Block) -> bool {
    let item = match body {
        Body::Block { block, .. } => block.clone(),
        Body::Gap(Gap::Unclassified(text)) => Block {
            kind: BlockKind::Unknown,
            text: text.clone(),
            collapsed: false,
            repeat: None,
        },
        _ => return false,
    };
    match block.kind {
        BlockKind::Cut => {
            stitch(&item.text, &block.text).is_some_and(|t| collapse(&t) == collapse(&item.text))
        }
        _ => identity(&item) == identity(block),
    }
}
