//! What happens to window blocks a page no longer shows, and the checks for old content.

use super::matching::{
    cut_to_base, cut_with_ellipsis, equal, same_block, shrink_base, stitch, Cand,
};
use super::{Body, Gap, Ghost, Item, Ledger, Live, View};
use crate::transcript::{Block, BlockKind, PlainGap, ToolState};

impl Ledger {
    /// A prompt, an answer or a thinking text that takes a new version must keep its text: the new
    /// text is the old one grown or cut shorter. Another text would drop the old one without a
    /// trace, that is a silent loss (listed, a debug build stops). A running tool whose rows under
    /// the head turn into other rows or vanish (the next call under the same label, a finished
    /// form that does not show them) is listed as dropped, its fate is settled at the end.
    pub(super) fn check_version(&mut self, old: &Live, new: &Block) {
        let running = |b: &Block| b.kind == BlockKind::Tool(ToolState::Running);
        if running(&old.block) && matches!(new.kind, BlockKind::Tool(_)) {
            let (was, now) = (rows_under(&old.block.text), rows_under(&new.text));
            // Rows that vanish may never come back, so the last drawn ones are noted too. When they
            // come back, the kept block holds them and the fate at the end is superseded.
            if !was.is_empty() && (now.is_empty() || !same_rows(&was, &now)) {
                self.drop_rows("replaced-animation", &old.block);
                // The same rows noted before for this block (they vanished and came back, grown) are
                // one version: the note takes the later drawing. A cut of the noted rows keeps the
                // note's text, the note already holds every character the cut shows.
                let same = self.dropped_list.iter_mut().find(|l| {
                    l.owner == Some(old.id) && {
                        let noted = rows_under(&l.text);
                        same_rows(&noted, &was) || cut_with_ellipsis(&was, &noted)
                    }
                });
                match same {
                    Some(listed) if same_rows(&rows_under(&listed.text), &was) => {
                        listed.text = old.block.text.clone();
                        listed.drawings += 1;
                    }
                    // A cut drawing is a drawing too, the label count may need it.
                    Some(listed) => listed.drawings += 1,
                    None => self.note_dropped(old, Some(old.id)),
                }
            }
            return;
        }
        let turn = matches!(
            old.block.kind,
            BlockKind::User | BlockKind::Assistant | BlockKind::Thinking
        );
        if turn && !kept_text(&old.key.norm, &super::collapse(&new.text)) {
            debug_assert!(false, "a block lost its text: {}", old.block.text);
            self.silent.push(old.block.text.clone());
        }
    }
}

/// The rows under the head row, collapsed and without the timer.
fn rows_under(text: &str) -> String {
    let under = text.split_once('\n').map_or("", |(_, rows)| rows);
    without_timer(&super::collapse(under))
}

/// The rows of a running call are drawn again as the same call only when they grow: equal, longer,
/// or the old rows were the ellipsis cut of the new ones. A shorter text, cut or not, may be
/// another call and must not take the place of the longer one (decision 48).
fn same_rows(old: &str, new: &str) -> bool {
    new.starts_with(old) || cut_with_ellipsis(old, new)
}

/// The rows without a trailing bracket of counters like `(3s)` or `(1m 5s · 4 lines)`, which
/// tick while a call runs: every part starts with a digit.
fn without_timer(rows: &str) -> String {
    let counter = |p: &str| p.starts_with(|c: char| c.is_ascii_digit());
    match rows.strip_suffix(')').and_then(|r| r.rsplit_once('(')) {
        Some((head, inner)) if inner.split(" · ").all(counter) => head.trim_end().to_string(),
        _ => rows.to_string(),
    }
}

/// `new` keeps the text `old`: equal, grown, cut shorter or cut with the ellipsis.
fn kept_text(old: &str, new: &str) -> bool {
    old.starts_with(new)
        || new.starts_with(old)
        || cut_with_ellipsis(new, old)
        || cut_with_ellipsis(old, new)
}

/// The page shows a block again. A prompt that is drawn with another text (cut, glued, in part)
/// keeps every text it was drawn with and the frames each one stood.
pub(super) fn see_view(live: &mut Live, new_norm: &str, new: &Cand) {
    if live.block.kind != BlockKind::User {
        return;
    }
    if live.views.is_empty() {
        if live.key.norm == new_norm {
            return;
        }
        live.views.push(View {
            block: live.block.clone(),
            key: live.key.clone(),
            frames: live.frames,
        });
    }
    match live.views.iter_mut().find(|v| v.key.norm == new_norm) {
        Some(view) => view.frames += 1,
        None => live.views.push(View {
            block: new.block.clone(),
            key: new.key.clone(),
            frames: 1,
        }),
    }
}

/// The text that stood longest is the turn, a tie goes to the longer text. The other texts that
/// are not the start of one another are returned, the gaps that stand before the turn.
fn settle_views(live: &mut Live) -> Vec<String> {
    if live.views.len() < 2 {
        return Vec::new();
    }
    let views = std::mem::take(&mut live.views);
    // Claude Code cuts a long prompt with a trailing ellipsis: that view is the start of a longer
    // view of the same prompt, never the turn, and it adds nothing.
    let cut_of = |v: &View, o: &View| cut_with_ellipsis(&v.key.norm, &o.key.norm);
    let whole: Vec<&View> = views
        .iter()
        .filter(|v| !views.iter().any(|o| cut_of(v, o)))
        .collect();
    // A cut view always has a longer view that holds its text, so `whole` is never empty. The
    // longest view is the fallback all the same, a panic here would lose the recording.
    let pool: Vec<&View> = if whole.is_empty() {
        views.iter().collect()
    } else {
        whole
    };
    let best = (*pool
        .iter()
        .max_by_key(|v| (v.frames, v.key.norm.len()))
        .expect("a recording block has a view"))
    .clone();
    // Only a view cut with the ellipsis (dropped above) adds nothing. Every other text may be a
    // real prompt of its own, prefix or not, it stays an unclassified gap before the turn.
    let gaps = pool
        .iter()
        .filter(|v| v.key.norm != best.key.norm)
        .map(|v| v.block.text.clone())
        .collect();
    live.block = best.block;
    live.key = best.key;
    live.frames = best.frames;
    live.views = vec![View {
        block: live.block.clone(),
        key: live.key.clone(),
        frames: best.frames,
    }];
    gaps
}

/// A block the page replaces without a gap: unknown rows and running tools.
fn is_animation(live: &Live) -> bool {
    matches!(
        live.block.kind,
        BlockKind::Unknown | BlockKind::Tool(ToolState::Running)
    )
}

/// A block of the page tail: the old window block it is (pushed down), or a new one.
pub(super) enum Slot<'a> {
    Old(Live),
    New(&'a Cand<'a>),
}

impl Ledger {
    /// The old window tail after the run meets the page tail. A block of the same kind at the
    /// same position is the new version of it (a rewritten answer, a tool grey to green). A block
    /// that the page shows again further down, unchanged and alone of its text on both sides, was
    /// pushed down by a new block above it (parallel calls) and is the same block. What is left
    /// of the old tail is retired, the rest of the page tail is new.
    pub(super) fn replace_tail<'a>(
        &mut self,
        window: &mut Vec<Live>,
        tail: Vec<Live>,
        page: &'a [Cand<'a>],
    ) -> Vec<Slot<'a>> {
        // A tool takes a new state or version of its own call. A running label may become any
        // tool. A finished tool is never the new version of another call.
        let same_kind = |old: &Live, new: &Cand| match (old.block.kind, new.block.kind) {
            // A prompt, an answer or a thinking text is the new version when the text is equal, grew
            // or was cut shorter, a different text is another block. A prompt's other text is kept.
            (BlockKind::User, BlockKind::User)
            | (BlockKind::Assistant, BlockKind::Assistant)
            | (BlockKind::Thinking, BlockKind::Thinking) => {
                same_block((&old.block, &old.key), (new.block, &new.key))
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
            self.check_version(&old, new.block);
            self.counts.matched += 1;
            let mut old = old;
            see_view(&mut old, &new.key.norm, new);
            let base = shrink_base(&old.key, &new.key, old.base.clone());
            let (block, key) = cut_to_base(new.block, &new.key, &base, &self.labels);
            window.push(Live {
                block,
                key,
                base,
                ..old
            });
            taken += 1;
        }
        let rest = &page[taken..];
        let old: Vec<Live> = tail.collect();
        let count = |norm: &str| rest.iter().filter(|c| c.key.norm == norm).count();
        let mut slots: Vec<Option<Live>> = rest.iter().map(|_| None).collect();
        let mut from = 0;
        for (i, live) in old.iter().cloned().enumerate() {
            let bottom = i + 1 == old.len();
            let shown = (!matches!(live.block.kind, BlockKind::Unknown | BlockKind::Cut))
                .then(|| {
                    let alone = old.iter().filter(|o| o.key.norm == live.key.norm).count() == 1;
                    let at = (from..rest.len())
                        .find(|&j| equal((&live.block, &live.key), (rest[j].block, &rest[j].key)));
                    at.filter(|&j| alone && count(&rest[j].key.norm) == 1)
                })
                .flatten();
            if let Some(j) = shown {
                self.counts.matched += 1;
                slots[j] = Some(Live {
                    block: rest[j].block.clone(),
                    key: rest[j].key.clone(),
                    ..live
                });
                from = j + 1;
                continue;
            }
            // A settled turn that is dropped becomes a gap, the blocks before it in the old tail
            // that the page still shows reach the history first to keep the order.
            if !live.committed && !bottom && !is_animation(&live) {
                slots.iter_mut().flatten().for_each(|l| self.commit_now(l));
            }
            self.retire(window, live, bottom);
        }
        rest.iter()
            .zip(slots)
            .map(|(c, slot)| slot.map_or(Slot::New(c), Slot::Old))
            .collect()
    }

    /// A window block the page no longer shows. Unknown rows, running tools and the bottom
    /// block were animation and are replaced. A settled turn must not vanish: what stands
    /// before it is committed to keep the order, then it becomes an unclassified gap.
    pub(super) fn retire(&mut self, window: &mut [Live], live: Live, bottom: bool) {
        self.exited.insert(live.id);
        if live.committed {
            return;
        }
        if is_animation(&live) || bottom {
            self.counts.replaced += 1;
            self.drop_rows("replaced-animation", &live.block);
            self.note_dropped(&live, None);
            return;
        }
        self.commit_before(window);
        self.counts.committed += 1;
        self.push_gap(Gap::Unclassified(live.block.text.clone()), live.time_ms);
        let (index, slide) = (self.items.len() - 1, self.slides);
        if !self
            .ghosts
            .last()
            .is_some_and(|g| g.slide == slide && g.index + 1 == index)
        {
            self.ghosts.clear();
        }
        let prev = window.last().map(|l| l.key.norm.clone());
        self.ghosts.push(Ghost {
            index,
            live,
            prev,
            slide,
        });
    }

    /// The page shows again, right after the same window block (unknown rows may stand between),
    /// the settled turns that the page before gapped, and nothing was committed since: the turns
    /// were one block that a redraw or a half drawn frame hid for a page. Their gaps go, they are
    /// live again with their first time. One that is shown only in part, or after another block,
    /// stays a gap.
    pub(super) fn restore_ghosts<'a>(
        &mut self,
        window: &[Live],
        mut fresh: Vec<Slot<'a>>,
        in_burst: bool,
    ) -> Vec<Slot<'a>> {
        // Outside a redraw burst nothing proves the page shows the same turn again and not a
        // second one with the same text, the gap stays.
        if !in_burst {
            return fresh;
        }
        let n = self.ghosts.len();
        let tail = n > 0
            && self.ghosts[n - 1].index + 1 == self.items.len()
            && self.ghosts[n - 1].slide < self.slides;
        let in_place = tail && self.ghosts[0].prev == window.last().map(|l| l.key.norm.clone());
        let turns: Vec<usize> = (0..fresh.len())
            .filter(|&i| match &fresh[i] {
                Slot::New(c) => c.block.kind != BlockKind::Unknown,
                Slot::Old(l) => l.block.kind != BlockKind::Unknown,
            })
            .take(n)
            .collect();
        let shown = in_place
            && turns.len() == n
            && self
                .ghosts
                .iter()
                .zip(&turns)
                .all(|(g, &i)| match &fresh[i] {
                    Slot::New(c) => equal((&g.live.block, &g.live.key), (c.block, &c.key)),
                    Slot::Old(_) => false,
                });
        if !shown {
            return fresh;
        }
        let ghosts = std::mem::take(&mut self.ghosts);
        self.items.truncate(self.items.len() - n);
        self.counts.committed -= n as u64;
        self.counts.matched += n as u64;
        for (g, i) in ghosts.into_iter().zip(turns) {
            // It is in the window again: leaving it again must be through a named path too.
            self.exited.remove(&g.live.id);
            fresh[i] = Slot::Old(g.live);
        }
        fresh
    }

    /// What stands before a block that goes into the history is committed first, to keep the order.
    fn commit_before(&mut self, window: &mut [Live]) {
        for before in window.iter_mut() {
            self.commit_now(before);
        }
    }

    /// The texts a prompt was drawn with besides the turn go into the history as gaps before it,
    /// the turn takes the text that stood longest.
    pub(super) fn settle_prompt(&mut self, live: &mut Live) {
        for text in settle_views(live) {
            self.counts.gaps_added += 1;
            self.push_gap(Gap::Unclassified(text), live.time_ms);
        }
    }

    /// A window block goes into the history now and stays in the window for matching.
    fn commit_now(&mut self, before: &mut Live) {
        if before.committed {
            return;
        }
        before.committed = true;
        self.counts.committed += 1;
        self.exited.insert(before.id);
        self.settle_prompt(before);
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
            id: Some(before.id),
        });
        // Its end was never seen (decision 43).
        if running {
            self.counts.gaps_added += 1;
            self.push_gap(Gap::Plain(PlainGap::Cut), time_ms);
        }
    }

    /// The first time a replaced block has this text it is listed, its fate is settled at the end
    /// and it goes in the output where its time puts it, or right before the item of `owner`, the
    /// window block it is an earlier version of.
    fn note_dropped(&mut self, live: &Live, owner: Option<u64>) {
        let text = super::collapse(&live.block.text);
        // Equal texts of two window blocks are two calls, each keeps its note.
        if !text.is_empty() && self.dropped_seen.insert((owner, text)) {
            self.dropped_list.push(super::Listed {
                time_ms: live.time_ms,
                text: live.block.text.clone(),
                running: live.block.kind == BlockKind::Tool(ToolState::Running),
                owner,
                drawings: 1,
            });
        }
    }

    /// An unknown fragment above the run is the tail of a block of the previous window: one that
    /// matched or that this same slide committed. Older history is not searched, it can hold
    /// the same short text by chance (ADR 6.4.1, covered fragment).
    pub(super) fn covered(&self, cand: &Cand, previous: &[String]) -> bool {
        // The fragment is the end of a block of the previous window: its rows are the last rows of
        // that block, row by row. A short row that only sits somewhere inside a block proves
        // nothing and stays a gap.
        let rows = |text: &str| -> Vec<String> {
            text.lines()
                .map(super::collapse)
                .filter(|r| !r.is_empty())
                .collect()
        };
        let frag = rows(&cand.block.text);
        cand.block.kind == BlockKind::Unknown
            && !frag.is_empty()
            && previous.iter().any(|text| {
                let all = rows(text);
                all.len() >= frag.len() && all[all.len() - frag.len()..] == frag[..]
            })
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
