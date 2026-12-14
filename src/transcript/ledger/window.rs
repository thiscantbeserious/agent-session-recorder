//! Full-screen pages: the live window and its alignment with the previous page (ADR 6.4.1).

use super::matching::{
    cut_to_base, equal, running_rows, same_block, same_identity, shrink_base, without_counter, Cand,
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
    Ambiguous,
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
    /// that left above the top are committed, the page becomes the window.
    pub fn align(&mut self, page: &[Block], time_ms: u64) -> Result<(), String> {
        self.align_with(page, time_ms, None)
    }

    /// The same, a running tool is also known by the call keys the agent gives.
    pub fn align_keyed(
        &mut self,
        page: &[Block],
        time_ms: u64,
        calls: super::CallKey,
    ) -> Result<(), String> {
        self.align_with(page, time_ms, Some(calls))
    }

    fn align_with(
        &mut self,
        page: &[Block],
        time_ms: u64,
        calls: Option<super::CallKey>,
    ) -> Result<(), String> {
        self.settle_gaps();
        self.pages += 1;
        if page.is_empty() {
            return Ok(());
        }
        let redrawn = self.page_in_burst(time_ms);
        let before = self.counts;
        self.skipped_last = None;
        self.counts.blocks_in += page.len() as u64;
        let (cut, rest) = match page.first() {
            Some(top) if top.kind == BlockKind::Cut => (Some(top), &page[1..]),
            _ => (None, page),
        };
        let cands: Vec<Cand> = match calls {
            Some(calls) => rest.iter().map(|b| Cand::keyed(b, calls)).collect(),
            None => rest.iter().map(Cand::new).collect(),
        };
        let labels: Vec<(String, String)> = cands
            .windows(2)
            .filter_map(|w| {
                let (a, t) = (&w[0], &w[1]);
                (a.block.kind == BlockKind::Assistant && matches!(t.block.kind, BlockKind::Tool(_)))
                    .then(|| (a.key.norm.clone(), t.key.head.clone()))
            })
            .collect();
        let in_window: Vec<(u64, bool)> = self.window.iter().map(|l| (l.id, l.committed)).collect();
        self.place(cut, &cands, time_ms, redrawn);
        self.audit_exits(&in_window);
        // Only a placed page proves the label: its tool block is in the window then. A skipped
        // page holds it nowhere, a cut by it would lose the label.
        if self.skipped_last.is_none() {
            self.labels.extend(labels);
            self.placed_pages += 1;
        }
        self.check_closed(before, page.len())?;
        self.check_window()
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

    fn place(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, redrawn: bool) {
        if self.window.is_empty() {
            return self.first_page(cut, cands, time_ms, redrawn);
        }
        if cands.is_empty() {
            return self.cut_only(cut, time_ms);
        }
        match self.pick(cands) {
            Pick::Ambiguous => {
                self.note_skipped_news(cut, cands, time_ms);
                self.skip_page(cut, cands, time_ms, "skipped-ambiguous")
            }
            Pick::Run(run) => self.slide(run, cut, cands, time_ms, redrawn),
            Pick::None => self.without_run(cut, cands, time_ms, redrawn),
        }
    }

    /// A skipped page (tied, or judged scrolled up) still brings prompts and answers that no
    /// block holds: they are kept as candidates, one per text, and settled when the conversion
    /// ends (ADR 8, decision 47). The last one of the page may still be streaming.
    fn note_skipped_news(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64) {
        // The tail of a block that began above the page: a kept block that holds its text is
        // the block it belongs to (decision 38).
        if let Some(top) = cut {
            let norm = super::matching::collapse(&top.text);
            let known = self.held.contains(&norm)
                || self
                    .window
                    .iter()
                    .filter(|l| {
                        super::matching::stitch(&l.block.text, &top.text).is_some_and(|t| {
                            super::matching::collapse(&t)
                                == super::matching::collapse(&l.block.text)
                        })
                    })
                    .count()
                    == 1;
            let same = self.tied_seen.get(&norm).is_some_and(|(page, starts)| {
                self.pages - page <= 1 && *starts == self.turn_starts
            });
            self.tied_seen
                .insert(norm.clone(), (self.pages, self.turn_starts));
            if !norm.is_empty() && !known && !same && !ticking(top) {
                self.tied_news.push((top.clone(), time_ms, false, true));
            }
        }
        let last = cands
            .iter()
            .rposition(|c| matches!(c.block.kind, BlockKind::User | BlockKind::Assistant));
        for (i, c) in cands.iter().enumerate() {
            let news = matches!(c.block.kind, BlockKind::User | BlockKind::Assistant)
                && !ticking(c.block)
                && !self.held.contains(&c.key.norm)
                && !self.window.iter().any(|l| l.key.norm == c.key.norm);
            if !news {
                continue;
            }
            // The same text on the next page with no new turn between is the same block.
            let same = self
                .tied_seen
                .get(&c.key.norm)
                .is_some_and(|(page, starts)| {
                    self.pages - page <= 1 && *starts == self.turn_starts
                });
            self.tied_seen
                .insert(c.key.norm.clone(), (self.pages, self.turn_starts));
            if same {
                if last == Some(i) {
                    if let Some(bottom) = self.tied_bottom.as_mut() {
                        bottom.0 = self.pages;
                    }
                }
                continue;
            }
            self.tied_news
                .push((c.block.clone(), time_ms, false, false));
            // A block at the page bottom that grows into this text on the next page was
            // streaming: its earlier state is superseded, proven by the screen.
            if last == Some(i) {
                let now = self.tied_news.len() - 1;
                if let Some((page, at, before)) = self.tied_bottom.take() {
                    if self.pages - page <= 1
                        && c.key.norm.len() > before.len()
                        && c.key.norm.starts_with(&before)
                        // It grew in place: the earlier state is gone from the page.
                        && !cands.iter().any(|x| x.key.norm == before)
                    {
                        self.tied_news[at].2 = true;
                    }
                }
                self.tied_bottom = Some((self.pages, now, c.key.norm.clone()));
            }
        }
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
                (Some(a), Some(b)) if a == b => count(a, &w_rows) == 1 && count(a, &p_rows) == 1,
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
            _ => Pick::Ambiguous,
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

    fn commit(&mut self, live: Live) {
        if live.committed {
            return;
        }
        self.counts.committed += 1;
        self.exited.insert(live.id);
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
        });
        // The call is certain, but its end was never seen: a cut gap follows the turn (decision
        // 43). A tool still running on the last screen has nothing cut, the recording ended.
        if running && !self.ending {
            self.counts.gaps_added += 1;
            self.push_gap(Gap::Plain(PlainGap::Cut), time_ms);
        }
    }

    /// The whole window left the screen, or the recording ended.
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

    /// A page that changes nothing, ambiguous, scrolled up, or only unknown rows.
    fn skip_page(&mut self, cut: Option<&Block>, cands: &[Cand], time_ms: u64, rule: &'static str) {
        let blocks: Vec<Block> = cut
            .into_iter()
            .chain(cands.iter().map(|c| c.block))
            .cloned()
            .collect();
        self.counts.skipped += blocks.len() as u64;
        blocks.iter().for_each(|b| self.drop_rows(rule, b));
        self.skipped_last = Some((blocks, time_ms));
    }

    fn slide(
        &mut self,
        run: Run,
        cut: Option<&Block>,
        cands: &[Cand],
        time_ms: u64,
        redrawn: bool,
    ) {
        self.slides += 1;
        let end_w = run.wi + run.len;
        let end_p = run.pi + run.len;
        let dropped_turn =
            end_p == cands.len() && self.window[end_w..].iter().any(|l| settled(&l.block));
        // Rows of a block whose start scrolled off look unknown, only known blocks above the
        // run are old content.
        let above_known = cands[..run.pi]
            .iter()
            .any(|c| c.block.kind != BlockKind::Unknown);
        if above_known || dropped_turn {
            // Old content above, or only the top of the window: the user scrolled up, unless
            // a /resume redraws history.
            if redrawn {
                return self.jump(cut, cands, time_ms, redrawn, false);
            }
            self.note_skipped_news(cut, cands, time_ms);
            return self.skip_page(cut, cands, time_ms, "skipped-scrolled-up");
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
            if self.covered(c, &previous) {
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

/// The last row of the block carries a running counter (` · 4s`): a running label glued to it,
/// the block changes every second and is no settled news.
fn ticking(block: &Block) -> bool {
    let last = block.text.lines().last().unwrap_or("");
    without_counter(last) != last
}
