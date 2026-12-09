//! What happens to window blocks a page no longer shows, and the checks for old content.

use super::matching::{stitch, Cand};
use super::{Body, Gap, Item, Ledger, Live};
use crate::transcript::{Block, BlockKind, PlainGap, ToolState};

impl Ledger {
    /// The old window tail after the run meets the page tail. A block of the same kind at the
    /// same position is the new version of it (a rewritten answer, a tool grey to green). What
    /// is left of the old tail is retired, the rest of the page tail is new.
    pub(super) fn replace_tail<'a>(
        &mut self,
        window: &mut Vec<Live>,
        tail: Vec<Live>,
        page: &'a [Cand<'a>],
    ) -> &'a [Cand<'a>] {
        // A tool takes a new state or version of its own call. A running label may become any
        // tool. A finished tool is never the new version of another call.
        let same_kind = |old: &Live, new: &Cand| match (old.block.kind, new.block.kind) {
            (BlockKind::User, BlockKind::User) | (BlockKind::Assistant, BlockKind::Assistant) => {
                true
            }
            (BlockKind::Tool(state), BlockKind::Tool(_)) => {
                state == ToolState::Running
                    || old.key.head == new.key.head
                    // A finished call that a later group row folds is one version of that call.
                    || (new.block.collapsed && !old.block.collapsed)
            }
            _ => false,
        };
        let mut tail = tail.into_iter().peekable();
        let mut taken = 0;
        while let (Some(old), Some(new)) = (tail.peek(), page.get(taken)) {
            if !same_kind(old, new) {
                break;
            }
            let old = tail.next().expect("peeked");
            self.counts.matched += 1;
            window.push(Live {
                block: new.block.clone(),
                key: new.key.clone(),
                ..old
            });
            taken += 1;
        }
        let dropped: Vec<Live> = tail.collect();
        let last = dropped.len().saturating_sub(1);
        for (i, live) in dropped.into_iter().enumerate() {
            self.retire(window, live, i == last);
        }
        &page[taken..]
    }

    /// A window block the page no longer shows. Unknown rows, running tools and the bottom
    /// block were animation and are replaced. A settled turn must not vanish: what stands
    /// before it is committed to keep the order, then it becomes an unclassified gap.
    pub(super) fn retire(&mut self, window: &mut [Live], live: Live, bottom: bool) {
        if live.committed {
            return;
        }
        let animation = matches!(
            live.block.kind,
            BlockKind::Unknown | BlockKind::Tool(ToolState::Running)
        );
        if animation || bottom {
            self.counts.replaced += 1;
            self.drop_rows("replaced-animation", &live.block);
            self.note_dropped(&live);
            return;
        }
        self.commit_before(window);
        self.counts.committed += 1;
        self.push_gap(Gap::Unclassified(live.block.text.clone()), live.time_ms);
    }

    /// What stands before a block that goes into the history is committed first, to keep the order.
    fn commit_before(&mut self, window: &mut [Live]) {
        for before in window.iter_mut().filter(|l| !l.committed) {
            before.committed = true;
            self.counts.committed += 1;
            let body = Body::Block {
                block: before.block.clone(),
                key: before.key.clone(),
            };
            let (time_ms, running) = (
                before.time_ms,
                before.block.kind == BlockKind::Tool(ToolState::Running),
            );
            self.items.push(Item {
                time_ms,
                redrawn: before.redrawn,
                body,
                frames: before.frames,
                versions: before.versions,
            });
            // Its end was never seen (decision 43).
            if running {
                self.counts.gaps_added += 1;
                self.push_gap(Gap::Plain(PlainGap::Cut), time_ms);
            }
        }
    }

    /// The first time a replaced block has this text it is listed, its fate is settled at the end
    /// and it goes in the output where its time puts it.
    fn note_dropped(&mut self, live: &Live) {
        let text = super::collapse(&live.block.text);
        if !text.is_empty() && self.dropped_seen.insert(text) {
            self.dropped_list
                .push((live.time_ms, live.block.text.clone()));
        }
    }

    /// Remember the rows of a dialog page that was skipped.
    pub(super) fn note_dialog(&mut self, cands: &[Cand], time_ms: u64) {
        for c in cands {
            if !self
                .dialog
                .iter()
                .any(|(b, _)| super::collapse(&b.text) == c.key.norm)
            {
                self.dialog.push((c.block.clone(), time_ms));
            }
        }
    }

    /// The page moves on: dialog rows that no history or window block holds are gaps. What
    /// stands in the window is committed first to keep the order.
    pub(super) fn flush_dialog(&mut self) {
        let rows = std::mem::take(&mut self.dialog);
        let lost: Vec<(Block, u64)> = rows
            .into_iter()
            .filter(|(b, _)| {
                let norm = super::collapse(&b.text);
                !self.held.contains(&norm)
                    && !self.window.iter().any(|l| l.key.norm.contains(&norm))
            })
            .collect();
        if lost.is_empty() {
            return;
        }
        self.commit_prefix();
        for (block, time_ms) in lost {
            self.push_gap(Gap::Unclassified(block.text), time_ms);
        }
    }

    /// Commit every window block now, they stay in the window for matching.
    fn commit_prefix(&mut self) {
        for live in self.window.iter_mut().filter(|l| !l.committed) {
            live.committed = true;
            self.counts.committed += 1;
            let body = Body::Block {
                block: live.block.clone(),
                key: live.key.clone(),
            };
            self.items.push(Item {
                time_ms: live.time_ms,
                redrawn: live.redrawn,
                body,
                frames: live.frames,
                versions: live.versions,
            });
        }
    }

    /// An unknown fragment above the run is the tail of a block of the previous window: one that
    /// matched or that this same slide committed. Older history is not searched, it can hold
    /// the same short text by chance (ADR 6.4.1, covered fragment).
    pub(super) fn covered(&self, cand: &Cand, previous: &[&str]) -> bool {
        cand.block.kind == BlockKind::Unknown
            && !cand.key.norm.is_empty()
            && previous
                .iter()
                .any(|norm| norm.contains(cand.key.norm.as_str()))
    }

    /// Every known block of the page (the cut top left out) is in the committed history: the
    /// user scrolled to old content. New content next to a repeated block is a jump (6.4.1).
    pub(super) fn shows_history(&self, cands: &[Cand]) -> bool {
        let mut known = cands
            .iter()
            .filter(|c| c.block.kind != BlockKind::Unknown)
            .peekable();
        known.peek().is_some() && known.all(|c| self.held.contains(&c.key.norm))
    }

    /// The window block the cut top block continues: the only one whose end overlaps it.
    pub(super) fn stitch_target(&self, cut: &Block) -> Option<(usize, String)> {
        let mut found = self
            .window
            .iter()
            .enumerate()
            .filter(|(_, l)| !matches!(l.block.kind, BlockKind::Unknown | BlockKind::Cut))
            .filter_map(|(k, l)| stitch(&l.block.text, &cut.text).map(|text| (k, text)));
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    pub(super) fn apply_stitch(&mut self, k: usize, text: String, cut: &Block) {
        let live = &mut self.window[k];
        let collapsed = live.block.collapsed
            || (matches!(live.block.kind, BlockKind::Tool(_)) && cut.collapsed);
        live.block = Block {
            text,
            collapsed,
            ..live.block.clone()
        };
        live.key = super::matching::Key::of(&live.block);
        self.cut_pending = false;
    }
}
