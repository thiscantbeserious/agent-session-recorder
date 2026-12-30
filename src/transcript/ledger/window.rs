//! Full-screen pages: the live window and its alignment with the previous page (ADR 6.4.1).

use super::matching::{
    cut_to_base, equal, running_rows, same_block, same_identity, shrink_base, Cand,
};
use super::retire::{see_view, Slot};
use super::{Body, Gap, Item, Ledger, Live};
use crate::transcript::{Block, BlockKind, PlainGap, ToolState};

/// `len` page blocks from `pi` that are the window blocks from `wi`, possibly changed.
#[derive(Clone, Copy)]
struct Run {
    wi: usize,
    pi: usize,
    len: usize,
    /// Pairs that are the identical block, then pairs where one text holds the other (a block
    /// whose top rows scrolled off), before pairs that only share the call.
    exact: usize,
    related: usize,
}

enum Pick {
    Run(Run),
    /// A run that won a tie by its offset (`by_offset`): it places the page, it anchors nothing.
    Tied(Run),
    /// Two best runs or more, with the offset (window index - page index) of each.
    Ambiguous(Vec<i64>),
    None,
}

/// A turn that is final, not an unknown row and not a tool that is still running.
fn settled(block: &Block) -> bool {
    !matches!(
        block.kind,
        BlockKind::Unknown | BlockKind::Cut | BlockKind::Tool(ToolState::Running)
    )
}

impl Ledger {
    /// Blocks of a page. The window is the previous page: the page is aligned with it, blocks
    /// that left above the top are committed, the page becomes the window. False when the page
    /// was not placed because it tied or was scrolled up: the caller hands its rows to the scroll
    /// strip (ADR 6.3), the ledger keeps nothing of it.
    pub fn align(&mut self, page: &[Block], time_ms: u64) -> Result<bool, String> {
        self.align_with(page, time_ms, None)
    }

    /// The same, a running tool is also known by the call keys the agent gives.
    pub fn align_keyed(
        &mut self,
        page: &[Block],
        time_ms: u64,
        calls: super::CallKey,
    ) -> Result<bool, String> {
        self.align_with(page, time_ms, Some(calls))
    }

    /// The same with the rule of the chrome table per block of the page, `None` for a block that
    /// is not made of table rows only. The rule goes with the block's key to the output.
    pub fn align_drawn(
        &mut self,
        page: &[Block],
        drawn: &[Option<&'static str>],
        time_ms: u64,
        calls: super::CallKey,
    ) -> Result<bool, String> {
        self.drawn = drawn.to_vec();
        let placed = self.align_with(page, time_ms, Some(calls));
        self.drawn.clear();
        placed
    }

    /// The replay's scroll strip took the last unplaced page: its blocks are resolved there, the
    /// ledger leaves no gaps of its own for them at the end.
    pub fn strip_took_last(&mut self) {
        // `covered` is set for an unplaced page only, a skipped dialog or history page keeps its
        // gaps.
        if !self.covered.is_empty() {
            self.skipped_last = None;
        }
    }

    /// Per block of the last page, when `align` did not place it: the ledger holds the block
    /// wherever the page lies, the strip needs no copy of it. Empty for a placed page.
    pub fn held_anyway(&self) -> &[bool] {
        &self.covered
    }

    fn align_with(
        &mut self,
        page: &[Block],
        time_ms: u64,
        calls: Option<super::CallKey>,
    ) -> Result<bool, String> {
        self.now_ms = self.now_ms.max(time_ms);
        self.settle_gaps();
        self.pages += 1;
        if page.is_empty() {
            return Ok(true);
        }
        let redrawn = self.page_in_burst(time_ms);
        let before = self.counts;
        self.skipped_last = None;
        self.scrolled_page = false;
        self.covered.clear();
        self.keyed = calls.is_some();
        self.counts.blocks_in += page.len() as u64;
        let (cut, rest) = match page.first() {
            Some(top) if top.kind == BlockKind::Cut => (Some(top), &page[1..]),
            _ => (None, page),
        };
        let mut cands: Vec<Cand> = match calls {
            Some(calls) => rest.iter().map(|b| Cand::keyed(b, calls)).collect(),
            None => rest.iter().map(Cand::new).collect(),
        };
        let skip = page.len() - rest.len();
        for (i, c) in cands.iter_mut().enumerate() {
            if c.block.kind == BlockKind::Unknown {
                c.key.drawn = self.drawn.get(skip + i).copied().flatten();
            }
        }
        let labels: Vec<(String, String)> = cands
            .windows(2)
            .filter_map(|w| {
                let (a, t) = (&w[0], &w[1]);
                (a.block.kind == BlockKind::Assistant && matches!(t.block.kind, BlockKind::Tool(_)))
                    .then(|| (a.key.norm.clone(), t.key.head.clone()))
            })
            .collect();
        let in_window: Vec<(u64, bool)> = self.window.iter().map(|l| (l.id, l.committed)).collect();
        let placed = self.place(cut, &cands, time_ms, redrawn);
        self.audit_exits(&in_window);
        // Only a placed page proves the label: its tool block is in the window then. A skipped
        // page holds it nowhere, a cut by it would lose the label.
        if placed && self.skipped_last.is_none() && !self.scrolled_page {
            self.labels.extend(labels);
            self.placed_pages += 1;
        }
        self.check_closed(before, page.len())?;
        self.check_window()?;
        Ok(placed)
    }

    /// A block that was in the window and is not now must have been committed, retired as a gap or
    /// replaced by a named rule. Any other exit is a silent loss: it is listed, and a debug build
    /// stops.
    fn audit_exits(&mut self, before: &[(u64, bool)]) {
        let now: std::collections::HashSet<u64> = self.window.iter().map(|l| l.id).collect();
        let gone: Vec<u64> = before
            .iter()
            .filter(|(id, committed)| !committed && !now.contains(id) && !self.exited.contains(id))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            let text = self.seen.remove(&id).unwrap_or_default();
            debug_assert!(false, "a block left the window silently: {text}");
            self.silent.push(text);
        }
    }

    fn check_window(&self) -> Result<(), String> {
        let c = &self.counts;
        let out = c.committed + c.replaced + self.window_len() as u64;
        if self.window_in == out {
            return Ok(());
        }
        Err(format!(
            "window counts do not close: {} entered, {out} accounted",
            self.window_in
        ))
    }

    /// False when the page tied or was scrolled up, see `align`.
    fn place(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, redrawn: bool) -> bool {
        if self.window.is_empty() {
            self.first_page(cut, cands, time_ms, redrawn);
        } else if cands.is_empty() {
            self.cut_only(cut, time_ms);
        } else {
            return match self.pick(cands) {
                Pick::Ambiguous(offsets) => {
                    self.unplaced(cut, cands, &offsets, "skipped-ambiguous", time_ms);
                    false
                }
                Pick::Run(run) => self.slide(run, true, cut, cands, time_ms, redrawn),
                Pick::Tied(run) => self.slide(run, false, cut, cands, time_ms, redrawn),
                Pick::None => {
                    self.without_run(cut, cands, time_ms, redrawn);
                    true
                }
            };
        }
        true
    }

    /// The longest run of page blocks that are the window blocks in order. Two longest runs
    /// are a tie, the page is ambiguous.
    fn pick(&self, cands: &[Cand]) -> Pick {
        // A running tool that got another label is the same call by its command row, but only
        // when exactly one running block of the window and one of the page have that command:
        // two real calls with one command at once must not merge.
        // The command rows of each block, collapsed once per page.
        let w_rows: Vec<Option<String>> =
            self.window.iter().map(|l| running_rows(&l.block)).collect();
        let p_rows: Vec<Option<String>> = cands.iter().map(|c| running_rows(c.block)).collect();
        let count = |rows: &str, all: &[Option<String>]| {
            all.iter().filter(|r| r.as_deref() == Some(rows)).count()
        };
        let same = |w: usize, p: usize| {
            let live = &self.window[w];
            if same_block((&live.block, &live.key), (cands[p].block, &cands[p].key)) {
                return true;
            }
            // `Calling toolhub…` and `Called toolhub` differ in the label: one block only when
            // exactly one running block of the window names the call and one finished block
            // of the page holds it.
            let names = |l: &Live, q: usize| {
                matches!(
                    cands[q].block.kind,
                    BlockKind::Tool(ToolState::Done | ToolState::Failed)
                ) && l
                    .key
                    .calls
                    .iter()
                    .any(|k| cands[q].key.norm.contains(k.as_str()))
            };
            if names(live, p)
                && self.window.iter().filter(|l| names(l, p)).count() == 1
                && (0..cands.len()).filter(|&q| names(live, q)).count() == 1
            {
                return true;
            }
            match (&w_rows[w], &p_rows[p]) {
                // With the agent's call keys, the rows under the label are the call only when
                // they carry a key (a command): `Running…` under two heads is no call.
                (Some(a), Some(b)) if a == b && (!self.keyed || !cands[p].key.calls.is_empty()) => {
                    count(a, &w_rows) == 1 && count(a, &p_rows) == 1
                }
                _ => false,
            }
        };
        let is_exact = |w: usize, p: usize| {
            let live = &self.window[w];
            equal((&live.block, &live.key), (cands[p].block, &cands[p].key))
        };
        let is_related = |w: usize, p: usize| {
            let (a, b) = (&self.window[w].key.norm, &cands[p].key.norm);
            a.contains(b.as_str()) || b.contains(a.as_str())
        };
        let mut runs = Vec::new();
        for pi in 0..cands.len() {
            for wi in (0..self.window.len()).filter(|&wi| same(wi, pi)) {
                if pi > 0 && wi > 0 && same(wi - 1, pi - 1) {
                    continue;
                }
                let len = (1..)
                    .take_while(|&k| {
                        wi + k < self.window.len() && pi + k < cands.len() && same(wi + k, pi + k)
                    })
                    .count()
                    + 1;
                let exact = (0..len).filter(|&k| is_exact(wi + k, pi + k)).count();
                let related = (0..len).filter(|&k| is_related(wi + k, pi + k)).count();
                runs.push(Run {
                    wi,
                    pi,
                    len,
                    exact,
                    related,
                });
            }
        }
        // The identical blocks decide, then the related ones, then the length. Two best runs
        // are ambiguous.
        let rank = |r: &Run| (r.exact, r.related, r.len);
        let best = runs.iter().map(rank).max().unwrap_or((0, 0, 0));
        let top: Vec<&Run> = runs.iter().filter(|r| rank(r) == best).collect();
        match top[..] {
            [] => Pick::None,
            [run] => Pick::Run(*run),
            _ => {
                // Identical blocks say nothing of place: an offset counts only with a run that
                // holds a block standing once in the window and once on the page.
                let once = |n: &str| {
                    self.window.iter().filter(|l| l.key.norm == n).count() == 1
                        && cands.iter().filter(|c| c.key.norm == n).count() == 1
                };
                let evident = |r: &Run| (0..r.len).any(|k| once(&cands[r.pi + k].key.norm));
                let offsets = top.iter().map(|r| r.wi as i64 - r.pi as i64).collect();
                by_offset(&top, evident).map_or(Pick::Ambiguous(offsets), Pick::Tied)
            }
        }
    }

    fn next_id_of(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn new_live(&mut self, cand: &Cand, time_ms: u64, redrawn: bool) -> Live {
        let id = self.next_id_of();
        self.seen.insert(id, cand.block.text.clone());
        let turn = !matches!(cand.block.kind, BlockKind::Unknown | BlockKind::Cut);
        self.turn_starts += u64::from(turn && cand.block.kind == BlockKind::User);
        self.counts.new += 1;
        self.window_in += 1;
        self.fresh.push((cand.block.clone(), time_ms));
        Live {
            block: cand.block.clone(),
            key: cand.key.clone(),
            time_ms,
            redrawn: redrawn && turn,
            committed: false,
            frames: 1,
            versions: 1,
            base: None,
            views: Vec::new(),
            id,
        }
    }

    /// The block leaves the window into the history (or was committed early and leaves now).
    fn commit(&mut self, live: Live) {
        self.left(live.id);
        if live.committed {
            return;
        }
        self.counts.committed += 1;
        let mut live = live;
        self.settle_prompt(&mut live);
        self.held.insert(live.key.norm.clone());
        let running = live.block.kind == BlockKind::Tool(ToolState::Running);
        let body = Body::Block {
            block: live.block,
            key: live.key,
        };
        let time_ms = live.time_ms;
        self.items.push(Item {
            time_ms,
            redrawn: live.redrawn,
            body,
            frames: live.frames,
            versions: live.versions,
            id: Some(live.id),
            redraws: Vec::new(),
            origin: None,
            strips: Vec::new(),
        });
        // The call is certain, but its end was never seen: a cut gap follows the turn (decision
        // 43). A tool still running on the last screen has nothing cut, the recording ended.
        if running && !self.ending {
            self.counts.gaps_added += 1;
            self.push_gap(Gap::Plain(PlainGap::Cut), time_ms);
        }
    }

    /// The whole window left the screen, or the recording ended.
    /// The block was taken out of the window by a named path, at this page unless the recording
    /// ended (`left_ms`, decision 63).
    pub(super) fn left(&mut self, id: u64) {
        self.exited.insert(id);
        if !self.ending {
            self.left_ms.entry(id).or_insert(self.now_ms);
        }
    }

    pub(super) fn commit_all(&mut self) {
        for live in std::mem::take(&mut self.window) {
            self.commit(live);
        }
    }

    pub(super) fn push_gap(&mut self, gap: Gap, time_ms: u64) {
        self.items.push(Item {
            time_ms,
            redrawn: false,
            body: Body::Gap(gap),
            frames: u32::MAX,
            versions: 1,
            id: None,
            redraws: Vec::new(),
            origin: None,
            strips: Vec::new(),
        });
    }

    fn first_page(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, redrawn: bool) {
        if let Some(top) = cut {
            if cands.is_empty() && self.cut_pending {
                self.counts.skipped += 1;
                self.extend_cut_gap(top);
                return;
            }
            self.counts.gapped += 1;
            self.push_gap(Gap::Cut(cut_rows(cut)), time_ms);
            self.cut_pending = cands.is_empty();
        }
        self.window = cands
            .iter()
            .map(|c| self.new_live(c, time_ms, redrawn))
            .collect();
        if cut.is_some() {
            self.tag_cut();
        }
    }

    /// A page of a cut block alone: a long block is still scrolling.
    fn cut_only(&mut self, cut: Option<&Block>, time_ms: u64) {
        let Some(cut) = cut else { return };
        if let Some((k, text)) = self.stitch_target(cut) {
            self.apply_stitch(k, text, cut);
            self.counts.matched += 1;
            return;
        }
        if self.cut_pending {
            // The gap is already there, it takes the rows it does not hold yet.
            self.counts.skipped += 1;
            self.extend_cut_gap(cut);
            return;
        }
        self.commit_all();
        self.counts.gapped += 1;
        self.push_gap(Gap::Cut(cut_rows(Some(cut))), time_ms);
        self.tag_cut();
        self.cut_pending = true;
    }

    /// The rows of a cut block that the last cut gap does not hold yet are added to it.
    fn extend_cut_gap(&mut self, cut: &Block) {
        let last = self.items.iter_mut().rev().find_map(|i| match &mut i.body {
            Body::Gap(Gap::Cut(text)) => Some(text),
            _ => None,
        });
        if let Some(text) = last {
            let new: Vec<&str> = cut.text.lines().filter(|r| !text.contains(*r)).collect();
            for row in new {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(row);
            }
        }
    }

    /// The last item is a cut gap: it remembers the block that stands under it now.
    fn tag_cut(&mut self) {
        let at = self.items.len().saturating_sub(1);
        if let (Some(Body::Gap(Gap::Cut(_))), Some(top)) =
            (self.items.get(at).map(|i| &i.body), self.window.first())
        {
            self.cut_gaps.push((at, top.id));
        }
    }

    /// A cut that stays above a placed page. It joins the last cut gap of the same window block
    /// (the new rows go in by position). Any other fragment is the end of a block already in an
    /// entry: only when a row of it stands in no entry it becomes a gap of its own. No gap takes
    /// rows by equal text from another block (decision 48).
    fn scrolled_cut(&mut self, cut: &Block, time_ms: u64) {
        let Some(top) = self.window.first().map(|l| l.id) else {
            return;
        };
        if let Some(&(at, _)) = self.cut_gaps.iter().rev().find(|(_, id)| *id == top) {
            self.grow_cut_gap(at, cut);
            return;
        }
        let held = |row: &str| {
            self.window
                .iter()
                .any(|l| l.block.text.lines().any(|r| r == row))
                || self.items.iter().rev().any(|i| match &i.body {
                    Body::Block { block, .. } => block.text.lines().any(|r| r == row),
                    Body::Gap(Gap::Cut(text)) => text.lines().any(|r| r == row),
                    _ => false,
                })
        };
        if cut.text.lines().any(|r| !r.trim().is_empty() && !held(r)) {
            self.push_gap(Gap::Cut(cut_rows(Some(cut))), time_ms);
            self.tag_cut();
        } else {
            // Every row stands in an entry by text. That is no proof the fragment is their block:
            // it is recorded as a drop under a name, never skipped silently.
            self.drop_rows("cut-tail-rows-held-by-text", cut, None, None);
        }
    }

    /// The rows of a cut that the cut gap `at` does not hold yet are added by their place next to
    /// the run of rows both share.
    fn grow_cut_gap(&mut self, at: usize, cut: &Block) {
        let Some(Body::Gap(Gap::Cut(text))) = self.items.get_mut(at).map(|i| &mut i.body) else {
            return;
        };
        let held: Vec<&str> = text.lines().collect();
        let rows: Vec<&str> = cut.text.lines().collect();
        // The anchor is the longest run of equal rows the cut and the gap share, with a row of
        // text in it. Rows are placed by their position next to it, never dropped for having the
        // same text as a row elsewhere (a second `}` is a row of its own).
        let mut anchor: Option<(usize, usize, usize)> = None;
        for i in 0..rows.len() {
            for j in 0..held.len() {
                let len = rows[i..]
                    .iter()
                    .zip(&held[j..])
                    .take_while(|(a, b)| a == b)
                    .count();
                let text_in = rows[i..i + len].iter().any(|r| !r.trim().is_empty());
                if text_in && anchor.is_none_or(|(_, _, l)| len > l) {
                    anchor = Some((i, j, len));
                }
            }
        }
        let Some((i, j, len)) = anchor else {
            return;
        };
        let above = if j == 0 { &rows[..i] } else { &[][..] };
        let below = if j + len == held.len() {
            &rows[i + len..]
        } else {
            &[][..]
        };
        if above.is_empty() && below.is_empty() {
            return;
        }
        let all: Vec<&str> = above.iter().chain(&held).chain(below).copied().collect();
        *text = all.join("\n");
    }

    /// A page that changes nothing, ambiguous, scrolled up, or only unknown rows.
    fn skip_page(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, rule: &'static str) {
        let blocks: Vec<Block> = cut
            .into_iter()
            .chain(cands.iter().map(|c| c.block))
            .cloned()
            .collect();
        self.counts.skipped += blocks.len() as u64;
        blocks
            .iter()
            .for_each(|b| self.drop_rows(rule, b, None, None));
        self.skipped_last = Some((blocks, time_ms));
    }

    /// The block a page block lies on at window place `at`, when the two are equal there: a
    /// window block, or above the window top (`at` < 0) the committed item `-at` places before
    /// the window. Every item on the way must be a kept block, a gap or a cut breaks the count, and
    /// so does an item that is still a window block (`in_window`): it is no history.
    /// Never a text match elsewhere (decision 48).
    fn owner_at(&self, cand: &Cand, at: i64) -> Option<u64> {
        let same = |block: &Block, key| equal((block, key), (cand.block, &cand.key));
        if let Ok(w) = usize::try_from(at) {
            return self
                .window
                .get(w)
                .filter(|l| same(&l.block, &l.key))
                .map(|l| l.id);
        }
        let back = usize::try_from(at.unsigned_abs()).ok()?;
        let mut on_the_way = self.items.iter().rev().take(back);
        let kept = |item: &&Item| {
            matches!(&item.body, Body::Block { block, .. } if block.kind != BlockKind::Cut)
                && !self.in_window(item)
        };
        if on_the_way.len() < back || !on_the_way.all(|item| kept(&item)) {
            return None;
        }
        match &self.items[self.items.len() - back].body {
            Body::Block { block, key } if same(block, key) => {
                self.items[self.items.len() - back].id
            }
            _ => None,
        }
    }

    /// The item is a committed block that still stands in the live window (after
    /// `restore_ghosts` the history can end with such blocks).
    pub(super) fn in_window(&self, item: &Item) -> bool {
        item.id
            .is_some_and(|id| self.window.iter().any(|l| l.id == id))
    }

    /// A page the ledger cannot place: its rows go to the scroll strip, its blocks are counted
    /// as skipped by `rule`.
    /// `offsets` are the places the page may have (window index - page index): a page block
    /// that every one of them puts on an equal window block is the ledger's whichever is true
    /// (`covered`), the others go to the strip.
    fn unplaced(
        &mut self,
        cut: Option<&Block>,
        cands: &[Cand],
        offsets: &[i64],
        rule: &'static str,
        time_ms: u64,
    ) {
        let blocks: Vec<Block> = cut
            .into_iter()
            .chain(cands.iter().map(|c| c.block))
            .cloned()
            .collect();
        // Only one proven place (a unique run) gives owners. The cut top block has none.
        let owner = |p: usize| match offsets {
            [d] => self.owner_at(&cands[p], p as i64 + d),
            _ => None,
        };
        let top = usize::from(cut.is_some());
        let owners: Vec<Option<u64>> = (0..blocks.len())
            .map(|i| i.checked_sub(top).and_then(owner))
            .collect();
        for (b, owner) in blocks.iter().zip(owners) {
            self.counts.skipped += 1;
            self.drop_rows(rule, b, owner, None);
        }
        // Without a scroll strip (a ledger alone) the last such page still leaves its gaps, the
        // replay clears this when its strip takes the page (`strip_took_last`).
        self.skipped_last = Some((blocks, time_ms));
        let held = |p: usize| {
            !offsets.is_empty()
                && offsets.iter().all(|d| {
                    usize::try_from(p as i64 + d)
                        .ok()
                        .and_then(|w| self.window.get(w))
                        .is_some_and(|l| equal((&l.block, &l.key), (cands[p].block, &cands[p].key)))
                })
        };
        self.covered = cut
            .map(|_| false)
            .into_iter()
            .chain((0..cands.len()).map(held))
            .collect();
    }

    /// The page shows the window top at its own top, and each block above the run is its window
    /// block at the same place: equal, or an unknown block whose rows the page block starts with
    /// and adds rows to (a notice that grew a row). Rows compare as exact text, never collapsed.
    fn grown_above(&self, run: &Run, cands: &[Cand]) -> bool {
        let grew = |old: &Block, new: &Block| {
            let (old_rows, new_rows): (Vec<&str>, Vec<&str>) =
                (old.text.lines().collect(), new.text.lines().collect());
            old.kind == BlockKind::Unknown
                && new.kind == BlockKind::Unknown
                && !old.collapsed
                && !new.collapsed
                && !old_rows.is_empty()
                && new_rows.len() > old_rows.len()
                && new_rows.starts_with(&old_rows)
        };
        let mut grown = false;
        let all = run.wi == run.pi
            && (0..run.pi).all(|k| {
                let (live, c) = (&self.window[k], &cands[k]);
                if equal((&live.block, &live.key), (c.block, &c.key)) {
                    return true;
                }
                grown = grew(&live.block, c.block);
                grown
            });
        all && grown
    }

    /// `unique`: the run is the only best one, its place is screen evidence.
    fn slide(
        &mut self,
        run: Run,
        unique: bool,
        cut: Option<&Block>,
        cands: &[Cand],
        time_ms: u64,
        redrawn: bool,
    ) -> bool {
        self.slides += 1;
        // A notice above the run that only grew rows is the window moved on: the run starts at
        // the window top.
        let run = match unique && self.grown_above(&run, cands) {
            true => Run {
                wi: 0,
                pi: 0,
                len: run.wi + run.len,
                ..run
            },
            false => run,
        };
        let end_w = run.wi + run.len;
        let end_p = run.pi + run.len;
        let dropped_turn =
            end_p == cands.len() && self.window[end_w..].iter().any(|l| settled(&l.block));
        // Rows of a block whose start scrolled off look unknown, only known blocks above the
        // run are old content.
        // Blocks above a run at the window's top that are the items just before the window, each
        // at its place, are what the window let go and the page still shows: no scroll.
        // Only when the page shows the window's bottom with its blocks whole: a real scroll-up
        // cuts the window's bottom off.
        // Whole: the page shows at least as many rows of each run block as the window, a cut
        // bottom shows fewer (a timer that left a row does not count).
        let rows = |b: &Block| b.text.lines().count();
        let whole = (0..run.len)
            .all(|k| rows(cands[run.pi + k].block) >= rows(&self.window[run.wi + k].block));
        let history = run.wi == 0
            // The run reaches the window end, or the page goes on below it with its own blocks
            // (the window's tail is replaced there, as on any placed page): a scroll-up shows
            // nothing below the run.
            && (end_w == self.window.len() || end_p < cands.len())
            && whole
            && self.above_is_history(cut, &cands[..run.pi]);
        let above_known = !history
            && cands[..run.pi]
                .iter()
                .any(|c| c.block.kind != BlockKind::Unknown);
        if above_known || dropped_turn {
            // Old content above, or only the top of the window: the user scrolled up, unless
            // a /resume redraws history.
            if redrawn {
                self.jump(cut, cands, time_ms, redrawn, false);
                return true;
            }
            let offsets: &[i64] = match unique {
                true => &[run.wi as i64 - run.pi as i64],
                false => &[],
            };
            self.unplaced(cut, cands, offsets, "skipped-scrolled-up", time_ms);
            // The page shows the window's top and what lies above it: the run places it.
            // Only a run of identical blocks: a block of the run in another version is news the
            // window does not hold, the page goes to the strip.
            if unique && run.exact == run.len && run.wi == 0 && end_p == cands.len() {
                self.scrolled_page = true;
                self.skipped_last = None;
                self.scrolled_above(cut, &cands[..run.pi], time_ms);
                return true;
            }
            return false;
        }
        let mut old: Vec<Live> = std::mem::take(&mut self.window);
        let tail = old.split_off(end_w);
        let matched = old.split_off(run.wi);
        let gone: Vec<String> = old.iter().map(|l| l.block.text.clone()).collect();
        old.into_iter().for_each(|live| self.commit(live));
        self.counts.matched += matched.len() as u64 + u64::from(cut.is_some());
        self.cut_pending = false;
        let mut front: Vec<Live> = Vec::new();
        // The blocks that scrolled off the top by the last slide that moved something still cover
        // the fragment of their tail that stands alone at the top of the pages after it.
        let scrolled = self.scrolled.clone();
        let previous: Vec<String> = gone
            .iter()
            .cloned()
            .chain(matched.iter().map(|l| l.block.text.clone()))
            .chain(scrolled)
            .collect();
        for c in &cands[..run.pi] {
            if history || self.covered(c, &previous) {
                self.counts.matched += 1;
            } else {
                front.push(self.new_live(c, time_ms, redrawn));
            }
        }
        if !gone.is_empty() {
            self.scrolled = gone;
        } else if run.pi == 0 {
            self.scrolled.clear();
        }
        let mut window: Vec<Live> = front;
        let updated = matched
            .into_iter()
            .zip(&cands[run.pi..end_p])
            .map(|(live, c)| {
                self.check_version(&live, c.block);
                let mut live = live;
                see_view(&mut live, &c.key.norm, c);
                // A page that shows less than before proves the rest was never the block's.
                let base = shrink_base(&live.key, &c.key, live.base.clone());
                let (block, key) = cut_to_base(c.block, &c.key, &base, &self.labels);
                let same = same_identity((&live.block, &live.key), (&block, &key));
                Live {
                    block,
                    key,
                    frames: if same { live.frames + 1 } else { 1 },
                    versions: live.versions + u32::from(!same),
                    base,
                    ..live
                }
            });
        window.extend(updated);
        let fresh = self.replace_tail(&mut window, tail, &cands[end_p..]);
        let fresh = self.restore_ghosts(&window, fresh, redrawn);
        for slot in fresh {
            let live = match slot {
                Slot::Old(live) => live,
                Slot::New(c) => self.new_live(c, time_ms, redrawn),
            };
            window.push(live);
        }
        self.window = window;
        if let Some(cut) = cut {
            self.scrolled_cut(cut, time_ms);
        }
        true
    }

    /// No block of the page is a window block.
    fn without_run(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, redrawn: bool) {
        if let Some((k, text)) = cut.and_then(|c| self.stitch_target(c)) {
            return self.slide_after_stitch(k, text, cut, cands, time_ms, redrawn);
        }
        let only_unknown = cands.iter().all(|c| c.block.kind == BlockKind::Unknown);
        // Right after a /resume trigger old content is the redraw, the new window (6.7).
        if only_unknown || (!redrawn && self.shows_history(cands)) {
            // A dialog over the conversation, or old content: nothing to commit or add.
            if only_unknown {
                let blocks: Vec<Block> = cands.iter().map(|c| c.block.clone()).collect();
                self.skipped_dialog(&blocks, time_ms);
            }
            let rule = if only_unknown {
                "skipped-dialog"
            } else {
                "skipped-history"
            };
            self.skip_page(cut, cands, time_ms, rule);
            if only_unknown {
                // The store owns the dialog's blocks, the last skipped page keeps only the cut top
                // the store does not see: one path, one gap each.
                if let Some((blocks, _)) = &mut self.skipped_last {
                    blocks.truncate(usize::from(cut.is_some()));
                }
            }
            return;
        }
        self.jump(cut, cands, time_ms, redrawn, !redrawn);
    }

    /// The page replaces the window: the old window is committed, `unseen` marks the jump.
    fn jump(
        &mut self,
        cut: Option<&Block>,
        cands: &[Cand],
        time_ms: u64,
        redrawn: bool,
        unseen: bool,
    ) {
        self.commit_all();
        if unseen {
            self.counts.gaps_added += 1;
            self.push_gap(Gap::Plain(PlainGap::Unseen), time_ms);
        }
        if cut.is_some() {
            self.counts.gapped += 1;
            self.push_gap(Gap::Cut(cut_rows(cut)), time_ms);
        }
        self.cut_pending = false;
        self.window = cands
            .iter()
            .map(|c| self.new_live(c, time_ms, redrawn))
            .collect();
        if cut.is_some() {
            self.tag_cut();
        }
    }

    /// The cut block continues window block `k`: the blocks before it left the screen, the
    /// blocks after it are replaced by the page.
    fn slide_after_stitch(
        &mut self,
        k: usize,
        text: String,
        cut: Option<&Block>,
        cands: &[Cand],
        time_ms: u64,
        redrawn: bool,
    ) {
        let mut old = std::mem::take(&mut self.window);
        let tail = old.split_off(k + 1);
        self.counts.matched += 1;
        let target = old.split_off(k);
        old.into_iter().for_each(|live| self.commit(live));
        self.window = target;
        if let Some(cut) = cut {
            self.apply_stitch(0, text, cut);
        }
        let last = tail.len().saturating_sub(1);
        let mut window = std::mem::take(&mut self.window);
        for (i, live) in tail.into_iter().enumerate() {
            self.retire(&mut window, live, i == last);
        }
        let more: Vec<Live> = cands
            .iter()
            .map(|c| self.new_live(c, time_ms, redrawn))
            .collect();
        window.extend(more);
        self.window = window;
    }
}

/// The rows of the cut block of a page, empty when the page has none.
fn cut_rows(cut: Option<&Block>) -> String {
    cut.map(|b| b.text.clone()).unwrap_or_default()
}

/// Tied runs that keep the page at one offset to the window, more blocks than at any other
/// offset, place the page there when one of them is `evident`: two blocks at the same place are
/// screen evidence, the blocks between them changed (a running label that became its group row).
/// The topmost run anchors the page, the blocks below it are the window's tail.
fn by_offset(top: &[&Run], evident: impl Fn(&Run) -> bool) -> Option<Run> {
    let offset = |r: &Run| r.wi as i64 - r.pi as i64;
    let mut at: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
    for r in top {
        *at.entry(offset(r)).or_default() += r.len;
    }
    let best = *at.values().max()?;
    let mut winners = at.iter().filter(|&(_, &n)| n == best);
    let (&won, _) = winners.next()?;
    let runs = || top.iter().filter(|r| offset(r) == won);
    if winners.next().is_some() || best < 2 || !runs().any(|r| evident(r)) {
        return None;
    }
    runs().min_by_key(|r| r.pi).map(|r| **r)
}
