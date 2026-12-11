//! The history of blocks and the live window of the latest full-screen page (ADR 6.4, 6.4.1).
//! It knows blocks, not markers.
//!
//! Inline rows scroll off the screen, so they are final and appended (`follow`). A full-screen
//! page is aligned with the previous page only (`align`), a block is committed when it leaves
//! the top of the screen. Every input block ends in exactly one outcome and each call checks the
//! counts close in every build (ADR 7.3), a count that does not close is a hard error.

mod matching;
mod retire;
mod window;

use super::{Block, BlockKind, Entry, PlainGap, Repeat, ToolState, TurnRole};
use matching::{collapse, equal, Cand, Key};
use std::collections::{BTreeMap, HashMap, HashSet};

enum Gap {
    Plain(PlainGap),
    Unclassified(String),
    /// A prompt that looks queued by its position alone: never a turn, never dropped, `--check`
    /// reports it apart when a later kept prompt equals it (decision 54).
    Preview(String),
    /// The rows of a cut block (ADR 8, decision 38): no entry when a turn holds them, an
    /// unclassified gap with them otherwise, a plain `cut` gap when none were seen.
    Cut(String),
}

enum Body {
    Block { block: Block, key: Key },
    Gap(Gap),
}

/// A committed entry.
struct Item {
    time_ms: u64,
    redrawn: bool,
    body: Body,
    /// Complete frames its text stood unchanged when it left the window, `u32::MAX` for an entry
    /// that never lived in the window.
    frames: u32,
    /// How many different texts it had in the window.
    versions: u32,
}

/// A block of the latest page, not committed yet. It keeps the time it was first seen.
struct Live {
    block: Block,
    key: Key,
    time_ms: u64,
    redrawn: bool,
    /// Already in the history, committed early so that a gap behind it keeps the order. It
    /// stays in the window for matching and is not committed again.
    committed: bool,
    /// Complete frames the current text has stood unchanged, a running counter does not change it.
    frames: u32,
    /// The number of different texts the block has had.
    versions: u32,
}

/// A redraw burst (ADR 6.7) opens at a resume trigger and closes at the first frame with an idle
/// input box. Blocks first seen up to that time are history.
enum Burst {
    Idle,
    /// Blocks first seen from `from` on are history.
    Open {
        from: u64,
    },
    Until {
        from: u64,
        to: u64,
    },
}

/// The kind of a block by name, without the state of a tool.
fn kind_name(kind: BlockKind) -> String {
    let named = format!("{kind:?}");
    named.split('(').next().unwrap_or_default().to_string()
}

/// One distinct dropped text: its rows, how often it was dropped, the kind and rows of the first
/// dropped block.
struct Dropped {
    rows: u64,
    times: u64,
    kind: String,
    raw: String,
}

/// A dropped text that the output shows nowhere: its rows and how often a page dropped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unshown {
    pub text: String,
    pub rows: u64,
    pub times: u64,
    /// The kind of the first block that was dropped: `User`, `Assistant`, `Tool`, `Unknown`.
    pub kind: String,
    /// The rows of the first dropped block as they were, one per line.
    pub raw: String,
}

/// Where every input block went. `blocks_in` equals `new + matched + gapped + skipped`.
/// Blocks that entered the window end as `committed` or `replaced` or are still in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub blocks_in: u64,
    /// Appended to the history, or entered the live window.
    pub new: u64,
    /// The same block as one already known (reprint, previous page).
    pub matched: u64,
    pub gapped: u64,
    /// Blocks of a page that changed nothing: ambiguous, scrolled up, or only unknown rows.
    pub skipped: u64,
    /// Window blocks that left the top of the screen and were committed.
    pub committed: u64,
    /// Window blocks the next page replaced, they were animation.
    pub replaced: u64,
    /// Gaps the ledger adds on its own (unseen), not tied to an input block.
    pub gaps_added: u64,
    /// Prompts held until the end (`Ledger::hold`), each ends as new, matched or gapped.
    pub held: u64,
}

/// The result of a classifying finish. Every window block that a page replaced is chrome by a
/// named rule (`chrome:<rule>`), `superseded` or `collapsed-detail` by a kept block that holds its
/// text, or `uncategorised`: that one comes out as an unclassified gap with its text.
/// A kept block: its collapsed text, whether it is collapsed, its first row and the time it was
/// first seen.
type Kept = (String, bool, String, u64);

/// Names the chrome rule a text of a replaced block belongs to.
pub type ChromeRule<'a> = &'a dyn Fn(&str) -> Option<&'static str>;

/// The text that identifies the call a progress row belongs to, when it names one.
pub type CallKey<'a> = &'a dyn Fn(&str) -> Vec<String>;

pub struct Finished {
    pub entries: Vec<Entry>,
    pub versions: Vec<(String, u32)>,
    pub dropped: BTreeMap<String, u64>,
}

pub struct Ledger {
    items: Vec<Item>,
    window: Vec<Live>,
    cursor: usize,
    burst: Burst,
    settle: u32,
    /// When the input box was idle, a trigger found late (a `/resume` block seen only when it
    /// scrolled off) ends at the first of these after it.
    idle: Vec<u64>,
    counts: Counts,
    /// Rows with text that a page or a window block did not keep, per rule (ADR 7.3).
    lossy: BTreeMap<&'static str, HashMap<String, Dropped>>,
    /// The collapsed texts of replaced blocks that have an item already.
    dropped_seen: HashSet<String>,
    /// Those replaced blocks with the time they were first seen, in the order they were replaced.
    dropped_list: Vec<(u64, String)>,
    /// Prompts that may repeat another prompt, decided when the conversion ends.
    maybe: Vec<(Block, u64, u64)>,
    /// Calls of `align` and `follow` so far, prompt blocks that entered so far, and per
    /// held text the call, turn count and occurrence of its last sight: a held block on the next
    /// page with no new turn started in between is the same block, else it is another one (a
    /// submit shows as a new prompt block; answers and calls of one turn are no sign).
    pages: u64,
    turn_starts: u64,
    held_last: HashMap<(Repeat, String), (u64, u64, u64)>,
    occurrences: u64,
    /// News of tied pages with the time first seen, settled when the conversion ends.
    /// The third value says a later state of the same streaming block was seen.
    /// The fourth says the block is the cut top of a page: a kept block that holds its text
    /// is enough.
    tied_news: Vec<(Block, u64, bool, bool)>,
    tied_seen: HashMap<String, (u64, u64)>,
    tied_bottom: Option<(u64, usize, String)>,
    /// Blocks that entered the window, to check they all end committed, replaced or live.
    window_in: u64,
    /// The last page was a cut block that continues nothing, a gap was already added.
    cut_pending: bool,
    /// Collapsed text of every block in the history, to tell a scrolled-up page from news.
    held: HashSet<String>,
    /// The blocks of the last page when it was skipped, they become gaps if it stays the last.
    skipped_last: Option<(Vec<Block>, u64)>,
    /// Unknown rows of skipped dialog pages, they become gaps when a page moves on.
    dialog: Vec<(Block, u64)>,
    /// Blocks that are new since the last `take_new_blocks`.
    fresh: Vec<(Block, u64)>,
    /// The recording ended, the window is committed as it stands.
    ending: bool,
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}

impl Ledger {
    pub fn new() -> Self {
        Self::settling(1)
    }

    /// A full-screen turn is only a turn when its text stood unchanged on at least `frames`
    /// complete frames when it left the window (ADR 6.4.1, decision 26), else it is a gap.
    pub fn settling(frames: u32) -> Self {
        Self {
            settle: frames,
            items: Vec::new(),
            window: Vec::new(),
            cursor: 0,
            burst: Burst::Idle,
            idle: Vec::new(),
            counts: Counts::default(),
            lossy: BTreeMap::new(),
            dropped_seen: HashSet::new(),
            dropped_list: Vec::new(),
            window_in: 0,
            maybe: Vec::new(),
            pages: 0,
            turn_starts: 0,
            held_last: HashMap::new(),
            occurrences: 0,
            tied_news: Vec::new(),
            tied_seen: HashMap::new(),
            tied_bottom: None,
            cut_pending: false,
            held: HashSet::new(),
            skipped_last: None,
            dialog: Vec::new(),
            fresh: Vec::new(),
            ending: false,
        }
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    /// Rows with text that were not kept, per named rule, every time a page dropped them.
    pub fn lossy_rows(&self) -> BTreeMap<&'static str, u64> {
        self.lossy
            .iter()
            .map(|(rule, texts)| (*rule, texts.values().map(|d| d.rows * d.times).sum()))
            .collect()
    }

    /// Per rule: the rows of the distinct dropped texts that no block of the ledger or the live
    /// window holds, so the output shows them nowhere.
    pub fn lossy_unshown(&self) -> BTreeMap<&'static str, u64> {
        self.lossy_texts()
            .into_iter()
            .map(|(rule, texts)| (rule, texts.iter().map(|t| t.rows).sum()))
            .collect()
    }

    /// Per rule: the distinct dropped texts that no block of the ledger or the live window holds,
    /// in text order, for the debug listing.
    pub fn lossy_texts(&self) -> BTreeMap<&'static str, Vec<Unshown>> {
        let held: Vec<String> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. } => Some(collapse(&block.text)),
                Body::Gap(Gap::Unclassified(t) | Gap::Preview(t) | Gap::Cut(t)) => {
                    Some(collapse(t))
                }
                Body::Gap(Gap::Plain(_)) => None,
            })
            .chain(self.window.iter().map(|l| collapse(&l.block.text)))
            .collect();
        self.lossy
            .iter()
            .map(|(rule, texts)| {
                let mut listed: Vec<Unshown> = texts
                    .iter()
                    .filter(|(text, _)| !held.iter().any(|h| h.contains(text.as_str())))
                    .map(|(text, d)| Unshown {
                        text: text.clone(),
                        rows: d.rows,
                        times: d.times,
                        kind: d.kind.clone(),
                        raw: d.raw.clone(),
                    })
                    .collect();
                listed.sort_by(|a, b| a.text.cmp(&b.text));
                (*rule, listed)
            })
            .collect()
    }

    /// The rows of `block` were not kept under `rule`.
    pub(super) fn drop_rows(&mut self, rule: &'static str, block: &Block) {
        let rows = block.text.lines().count() as u64;
        let entry = self
            .lossy
            .entry(rule)
            .or_default()
            .entry(collapse(&block.text))
            .or_insert_with(|| Dropped {
                rows,
                times: 0,
                kind: kind_name(block.kind),
                raw: block.text.clone(),
            });
        entry.times += 1;
    }

    /// A prompt that may repeat another one (`Block::repeat`), not part of any page alignment.
    /// It is dropped at the end only when a kept prompt is its copy, else it is a user turn.
    pub fn hold(&mut self, block: &Block, time_ms: u64) {
        self.counts.blocks_in += 1;
        self.counts.held += 1;
        let kind = block.repeat.unwrap_or(Repeat::Sticky);
        let own = collapse(&block.text)
            .trim_end_matches('…')
            .trim_end()
            .to_string();
        let now = self.pages;
        let occ = match self.held_last.get(&(kind, own.clone())) {
            Some((page, starts, occ)) if now - page <= 1 && *starts == self.turn_starts => *occ,
            _ => {
                self.occurrences += 1;
                self.occurrences
            }
        };
        self.held_last
            .insert((kind, own), (now, self.turn_starts, occ));
        self.maybe.push((block.clone(), time_ms, occ));
    }

    /// The replay saw a submit (the input box held text and cleared): held rows with the same
    /// text before and after it are different prompts.
    pub fn note_submit(&mut self) {
        self.turn_starts += 1;
    }

    /// Blocks of the live window that are not committed yet.
    pub fn window_len(&self) -> usize {
        self.window.iter().filter(|l| !l.committed).count()
    }

    /// The blocks that are new since the last call, for the caller to look for triggers in.
    pub fn take_new_blocks(&mut self) -> Vec<Block> {
        self.take_new_timed().into_iter().map(|(b, _)| b).collect()
    }

    /// The same with the time each block was first seen.
    pub fn take_new_timed(&mut self) -> Vec<(Block, u64)> {
        std::mem::take(&mut self.fresh)
    }

    /// The next page starts a redraw burst (resume trigger, ADR 6.7).
    pub fn trigger_redraw(&mut self) {
        self.trigger_redraw_at(0);
    }

    /// A trigger at `at_ms`: what was first seen before it is not history. A trigger that is
    /// seen again while the burst is open changes nothing.
    pub fn trigger_redraw_at(&mut self, at_ms: u64) {
        if !matches!(self.burst, Burst::Open { .. }) {
            self.burst = Burst::Open { from: at_ms };
            if let Some(&to) = self.idle.iter().find(|&&t| t > at_ms) {
                self.burst = Burst::Until { from: at_ms, to };
            }
        }
    }

    /// A redraw burst is open, so an idle input box matters.
    pub fn burst_open(&self) -> bool {
        matches!(self.burst, Burst::Open { .. })
    }

    /// The input box is idle at `at_ms`: the redraw that is open ends there.
    pub fn end_burst(&mut self, at_ms: u64) {
        if self.idle.last() != Some(&at_ms) {
            self.idle.push(at_ms);
        }
        if let Burst::Open { from } = self.burst {
            self.burst = Burst::Until { from, to: at_ms };
        }
    }

    /// The scrollback was cleared, the history is reprinted from its first entry next.
    pub fn scrollback_cleared(&mut self) {
        self.cursor = 0;
    }

    /// Blocks of inline rows. At the end of the history they are appended, after a clear they
    /// are matched against the reprint.
    pub fn follow(&mut self, blocks: &[Block], time_ms: u64) -> Result<(), String> {
        // Rows that are no turn, like a session picker, neither start nor extend a burst.
        let turns = blocks
            .iter()
            .any(|b| !matches!(b.kind, BlockKind::Unknown | BlockKind::Cut));
        let redrawn = turns && self.page_in_burst(time_ms);
        self.pages += 1;
        let before = self.counts;
        self.skipped_last = None;
        self.counts.blocks_in += blocks.len() as u64;
        for block in blocks {
            self.follow_one(Cand::new(block), time_ms, redrawn);
        }
        self.check_closed(before, blocks.len())
    }

    fn follow_one(&mut self, cand: Cand, time_ms: u64, redrawn: bool) {
        let at = self.cursor.min(self.items.len());
        self.cursor = at;
        if at == self.items.len() {
            self.push_block(&cand, time_ms, redrawn);
            self.cursor = self.items.len();
            return;
        }
        match &self.items[at].body {
            Body::Block { block, key } if equal((block, key), (cand.block, &cand.key)) => {
                self.counts.matched += 1;
                self.cursor = at + 1;
            }
            // The gap goes in before the item at the cursor and the cursor moves past it.
            _ => {
                self.counts.gapped += 1;
                let gap = Gap::Unclassified(cand.block.text.clone());
                self.items.insert(
                    at,
                    Item {
                        time_ms,
                        redrawn: false,
                        body: Body::Gap(gap),
                        frames: u32::MAX,
                        versions: 1,
                    },
                );
                self.cursor = at + 1;
            }
        }
    }

    fn page_in_burst(&mut self, time_ms: u64) -> bool {
        match self.burst {
            Burst::Idle => false,
            Burst::Open { from } => time_ms >= from,
            Burst::Until { from, to } if time_ms <= to => time_ms >= from,
            Burst::Until { .. } => {
                self.burst = Burst::Idle;
                false
            }
        }
    }

    fn check_closed(&self, before: Counts, input: usize) -> Result<(), String> {
        let c = self.counts;
        let total = |c: Counts| c.new + c.matched + c.gapped + c.skipped;
        let outcomes = total(c) - total(before);
        if outcomes == input as u64 && c.blocks_in == before.blocks_in + input as u64 {
            return Ok(());
        }
        Err(format!(
            "ledger counts do not close: {input} blocks in, {outcomes} outcomes"
        ))
    }

    fn push_block(&mut self, cand: &Cand, time_ms: u64, redrawn: bool) {
        let turn = !matches!(cand.block.kind, BlockKind::Unknown | BlockKind::Cut);
        self.turn_starts += u64::from(turn && cand.block.kind == BlockKind::User);
        let body = Body::Block {
            block: cand.block.clone(),
            key: cand.key.clone(),
        };
        self.held.insert(cand.key.norm.clone());
        self.items.push(Item {
            time_ms,
            redrawn: redrawn && turn,
            body,
            frames: u32::MAX,
            versions: 1,
        });
        self.fresh.push((cand.block.clone(), time_ms));
        self.counts.new += 1;
    }

    /// The same with the classification of dropped rows (decision 40): see `Finished`. `chrome`
    /// names the rule when a text is chrome.
    pub fn finish_with(self, chrome: ChromeRule, key: CallKey) -> Finished {
        self.finish_all(Some((chrome, key)))
    }

    /// One entry per item, a collapsed tool is followed by its `collapsed` gap. The live
    /// window is committed first, the recording ended.
    pub fn finish(self) -> Vec<Entry> {
        self.finish_versions().0
    }

    /// The same, and the blocks that had three or more different texts, with their last text.
    pub fn finish_versions(self) -> (Vec<Entry>, Vec<(String, u32)>) {
        let done = self.finish_all(None);
        (done.entries, done.versions)
    }

    /// Without `chrome` the replaced blocks are dropped silently, the way they were before the
    /// classification.
    fn finish_all(mut self, rules: Option<(ChromeRule, CallKey)>) -> Finished {
        let _ = self.close();
        let mut out = Vec::new();
        let mut versions = Vec::new();
        let mut dropped: BTreeMap<String, u64> = BTreeMap::new();
        let kept: Vec<Kept> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. } if block.kind != BlockKind::Cut => Some((
                    collapse(&block.text),
                    block.collapsed,
                    first_row(&block.text),
                    i.time_ms,
                )),
                _ => None,
            })
            .collect();
        let held: Vec<String> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. } if block.kind != BlockKind::Cut => {
                    Some(collapse(&block.text))
                }
                _ => None,
            })
            .collect();
        let mut listed = std::mem::take(&mut self.dropped_list);
        listed.sort_by_key(|(time, _)| *time);
        let mut listed = listed.into_iter().peekable();
        let mut settle = |out: &mut Vec<Entry>, until: Option<u64>| {
            while let Some((time, text)) = listed.next_if(|(t, _)| until.is_none_or(|u| *t < u)) {
                let Some((chrome, key)) = rules else { continue };
                let fate = fate_of(&text, time, chrome, key, &kept);
                *dropped.entry(fate.clone()).or_default() += 1;
                if fate == "uncategorised" {
                    let seq = out.len() as u64;
                    out.push(Entry::unclassified(seq, time, &text));
                }
            }
        };
        for item in &self.items {
            settle(&mut out, Some(item.time_ms));
            let seq = out.len() as u64;
            if let Body::Block { block, .. } = &item.body {
                let turn = !matches!(block.kind, BlockKind::Unknown | BlockKind::Cut);
                if item.versions >= 3 {
                    versions.push((collapse(&block.text), item.versions));
                }
                if turn && item.frames < self.settle {
                    out.push(Entry::unclassified(seq, item.time_ms, &block.text));
                    continue;
                }
            }
            let cut_text = match &item.body {
                Body::Block { block, .. } if block.kind == BlockKind::Cut => Some(&block.text),
                Body::Gap(Gap::Cut(text)) => Some(text),
                _ => None,
            };
            if let Some(text) = cut_text {
                out.extend(cut_entry(seq, item.time_ms, text, &held));
                continue;
            }
            match &item.body {
                Body::Gap(Gap::Plain(reason)) => out.push(Entry::gap(seq, item.time_ms, *reason)),
                Body::Gap(Gap::Cut(_)) => {}
                Body::Gap(Gap::Preview(text)) => {
                    out.push(Entry::unclassified(seq, item.time_ms, text).queue_preview())
                }
                Body::Gap(Gap::Unclassified(text)) => {
                    out.push(Entry::unclassified(seq, item.time_ms, text))
                }
                Body::Block { block, .. } => push_block_entries(&mut out, item, block),
            }
        }
        settle(&mut out, None);
        Finished {
            entries: out,
            versions,
            dropped,
        }
    }

    /// A candidate of a tied page goes when a kept block holds its text, else it is an
    /// unclassified gap after the last item that is not newer.
    fn settle_tied_news(&mut self) {
        let raw: Vec<String> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. } => Some(block.text.clone()),
                _ => None,
            })
            .collect();
        let mut kept: Vec<(String, bool)> = raw.iter().map(|t| (collapse(t), false)).collect();
        for (block, time_ms, superseded, tail) in std::mem::take(&mut self.tied_news) {
            if superseded {
                continue;
            }
            let text = collapse(&block.text);
            // The tail of a block that began above the page is covered when it continues exactly
            // one kept block (the rows at the end of that block start the tail, the stitch rule).
            // A short text inside an unrelated kept answer is no cover.
            if tail
                && raw
                    .iter()
                    .filter(|k| {
                        // Rows beyond the end of the block are new text, not covered.
                        matching::stitch(k, &block.text)
                            .is_some_and(|t| collapse(&t) == collapse(k))
                    })
                    .count()
                    == 1
            {
                continue;
            }
            // Equal text only, and one kept block covers one candidate: a short text inside a
            // longer kept turn would vanish (48), a second real identical answer too.
            if let Some(k) = kept.iter_mut().find(|(k, used)| !*used && *k == text) {
                k.1 = true;
                continue;
            }
            self.held.insert(text);
            let at = self
                .items
                .iter()
                .rposition(|i| i.time_ms <= time_ms)
                .map_or(0, |p| p + 1);
            let gap = Body::Gap(Gap::Unclassified(block.text.clone()));
            let item = Item {
                time_ms,
                redrawn: false,
                body: gap,
                frames: u32::MAX,
                versions: 1,
            };
            self.items.insert(at, item);
        }
    }

    /// The recording ended: the live window is committed, the held prompts are settled and the
    /// counts are checked. Calling it again changes nothing.
    pub fn close(&mut self) -> Result<(), String> {
        // What stands on the last screen stayed until the recording ended.
        self.window.iter_mut().for_each(|l| l.frames = u32::MAX);
        self.ending = true;
        self.commit_all();
        self.settle_tied_news();
        self.gaps_of_skipped_last_page();
        self.settle()
    }

    /// Every held block ends as one outcome and the counts are checked: matched when a kept
    /// prompt is its copy (or an earlier held block is the same), new when it stays a user turn
    /// after the last item that is not newer, gapped when it is a row cut with `…`.
    fn settle(&mut self) -> Result<(), String> {
        self.settle_maybe();
        let c = &self.counts;
        let outcomes = c.new + c.matched + c.gapped + c.skipped;
        if outcomes == c.blocks_in {
            return Ok(());
        }
        Err(format!(
            "ledger counts do not close at the end: {} blocks in, {outcomes} outcomes",
            c.blocks_in
        ))
    }

    /// Held prompts leave when a kept prompt is their copy (decisions 40, 44, 46). Consecutive
    /// queued previews form a run of n: their copies are the next n kept prompts after the run,
    /// taken in order, each used once. A sticky row pins the latest kept prompt before it. A text
    /// cut with `…` counts only when its prefix names exactly one kept prompt.
    fn settle_maybe(&mut self) {
        let mut kept: Vec<(u64, String)> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. }
                    if block.kind == BlockKind::User && block.repeat.is_none() =>
                {
                    Some((i.time_ms, collapse(&block.text)))
                }
                _ => None,
            })
            .collect();
        kept.sort_by_key(|(t, _)| *t);
        let held = std::mem::take(&mut self.maybe);
        self.counts.held -= held.len() as u64;
        let mut seen: HashSet<(Repeat, String, u64)> = HashSet::new();
        let mut firsts: Vec<(Block, u64, String)> = Vec::new();
        for (block, time_ms, occ) in held {
            let kind = block.repeat.unwrap_or(Repeat::Sticky);
            let own = collapse(&block.text)
                .trim_end_matches('…')
                .trim_end()
                .to_string();
            if seen.insert((kind, own.clone(), occ)) {
                firsts.push((block, time_ms, own));
            } else {
                self.counts.matched += 1;
            }
        }
        // A copy is equal, or for a text cut with `…` the one kept prompt that starts with it.
        let is_copy = |k: &str, own: &str, cut: bool| k == own || (cut && k.starts_with(own));
        let unique = |own: &str| kept.iter().filter(|(_, k)| k.starts_with(own)).count() == 1;
        let mut copies = vec![false; firsts.len()];
        // One kept prompt covers at most one held copy.
        let mut used = vec![false; kept.len()];
        let mut run: Vec<usize> = Vec::new();
        let run_end = |run: &mut Vec<usize>,
                       copies: &mut Vec<bool>,
                       used: &mut Vec<bool>,
                       firsts: &[(Block, u64, String)]| {
            let Some(&last) = run.last() else { return };
            let after = firsts[last].1;
            let nexts: Vec<usize> = (0..kept.len())
                .filter(|&k| kept[k].0 > after)
                .take(run.len())
                .collect();
            let mut at = 0;
            for &i in run.iter() {
                let own = &firsts[i].2;
                let cut = firsts[i].0.text.trim_end().ends_with('…');
                let found = nexts[at..]
                    .iter()
                    .position(|&k| is_copy(&kept[k].1, own, cut));
                if let Some(f) = found {
                    let k = nexts[at + f];
                    if (!cut || unique(own)) && !used[k] {
                        copies[i] = true;
                        used[k] = true;
                    }
                    at += f + 1;
                }
            }
            run.clear();
        };
        let mut previous: Option<u64> = None;
        for (i, (block, time_ms, own)) in firsts.iter().enumerate() {
            match block.repeat {
                Some(Repeat::Queued | Repeat::Inferred) => {
                    let split = previous
                        .is_some_and(|p| kept.iter().any(|(t, _)| *t > p && *t <= *time_ms));
                    if split {
                        run_end(&mut run, &mut copies, &mut used, &firsts);
                    }
                    run.push(i);
                    previous = Some(*time_ms);
                }
                _ => {
                    let cut = block.text.trim_end().ends_with('…');
                    let pinned = kept.iter().rposition(|(t, _)| *t <= *time_ms);
                    if let Some(k) = pinned.filter(|&k| !used[k]) {
                        if is_copy(&kept[k].1, own, cut) && (!cut || unique(own)) {
                            copies[i] = true;
                            used[k] = true;
                        }
                    }
                }
            }
        }
        run_end(&mut run, &mut copies, &mut used, &firsts);
        for (i, (block, _, _)) in firsts.iter().enumerate() {
            // Only the send hint shows for queued messages alone, position proves nothing.
            if block.repeat == Some(Repeat::Inferred) {
                copies[i] = false;
            }
        }
        for (i, (block, time_ms, _)) in firsts.into_iter().enumerate() {
            if copies[i] {
                self.counts.matched += 1;
                continue;
            }
            let at = self
                .items
                .iter()
                .rposition(|i| i.time_ms <= time_ms)
                .map_or(0, |p| p + 1);
            // A header cut with `…` is not the whole prompt, so it is no turn, and a prompt known
            // as queued by its position alone is a gap too (decision 54).
            let body = if matches!(block.repeat, Some(Repeat::Inferred | Repeat::Queued)) {
                self.counts.gapped += 1;
                Body::Gap(Gap::Preview(block.text.clone()))
            } else if block.text.trim_end().ends_with('…') {
                self.counts.gapped += 1;
                Body::Gap(Gap::Unclassified(block.text.clone()))
            } else {
                self.counts.new += 1;
                Body::Block {
                    key: Key::of(&block),
                    block: Block {
                        repeat: None,
                        ..block
                    },
                }
            };
            self.items.insert(
                at,
                Item {
                    time_ms,
                    redrawn: false,
                    body,
                    frames: u32::MAX,
                    versions: 1,
                },
            );
        }
    }

    /// The page is the one before: every block of the window stood one more frame.
    pub fn repeat_frame(&mut self) {
        self.window.iter_mut().for_each(|l| l.frames += 1);
    }

    /// The recording ended on a skipped page: its blocks equal to no known block are
    /// unclassified gaps at the end, the others are already in the ledger.
    fn gaps_of_skipped_last_page(&mut self) {
        let Some((blocks, time_ms)) = self.skipped_last.take() else {
            return;
        };
        for block in &blocks {
            if !self.held.contains(&collapse(&block.text)) {
                let gap = Gap::Unclassified(block.text.clone());
                self.items.push(Item {
                    time_ms,
                    redrawn: false,
                    body: Body::Gap(gap),
                    frames: u32::MAX,
                    versions: 1,
                });
            }
        }
    }
}

/// What became of a replaced block: chrome by a named rule, held by a kept block that is
/// collapsed or not (the block is the text or a later version that starts with it), or nothing
/// of the kind.
fn fate_of(text: &str, time: u64, chrome: ChromeRule, key: CallKey, kept: &[Kept]) -> String {
    if let Some(rule) = chrome(text) {
        return format!("chrome:{rule}");
    }
    let rows = collapse(text);
    // A running call replaced by its finished form starts with the same call row.
    let head = first_row(text);
    let keys = key(text);
    let found = kept
        .iter()
        .find(|(held, _, _, _)| held.starts_with(&rows))
        // The finished form comes after the progress row.
        .or_else(|| {
            kept.iter().find(|(held, _, _, at)| {
                *at >= time && keys.iter().any(|k| held.contains(k.as_str()))
            })
        })
        .or_else(|| {
            kept.iter()
                .find(|(_, _, row, _)| head.ends_with(')') && *row == head)
        });
    match found {
        Some((_, true, _, _)) => "collapsed-detail".to_string(),
        Some((_, false, _, _)) => "superseded".to_string(),
        None => "uncategorised".to_string(),
    }
}

fn first_row(text: &str) -> String {
    text.lines().next().map(collapse).unwrap_or_default()
}

/// What a cut block leaves: nothing when a block of the ledger holds its rows (it is the tail of
/// that block), an unclassified gap with its rows otherwise, a plain `cut` gap without rows.
fn cut_entry(seq: u64, time_ms: u64, text: &str, held: &[String]) -> Option<Entry> {
    let rows = collapse(text);
    if rows.is_empty() {
        return Some(Entry::gap(seq, time_ms, PlainGap::Cut));
    }
    if held.iter().any(|h| h.contains(&rows)) {
        return None;
    }
    Some(Entry::unclassified(seq, time_ms, text))
}

fn push_block_entries(out: &mut Vec<Entry>, item: &Item, block: &Block) {
    let seq = out.len() as u64;
    let role = match block.kind {
        BlockKind::User => TurnRole::User,
        BlockKind::Assistant => TurnRole::Assistant,
        BlockKind::Tool(_) => TurnRole::Tool,
        BlockKind::Unknown => return out.push(Entry::unclassified(seq, item.time_ms, &block.text)),
        // A cut block is settled before the entries are made, see `cut_entry`.
        BlockKind::Cut => return,
    };
    let turn = if item.redrawn {
        Entry::redrawn_turn
    } else {
        Entry::turn
    };
    let entry = turn(seq, item.time_ms, role, &block.text);
    out.push(if block.kind == BlockKind::Tool(ToolState::Running) {
        entry.running()
    } else {
        entry
    });
    if block.collapsed {
        out.push(Entry::gap(seq + 1, item.time_ms, PlainGap::Collapsed));
    }
}
