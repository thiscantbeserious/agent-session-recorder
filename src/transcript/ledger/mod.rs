//! The history of blocks and the live window of the latest full-screen page (ADR 6.4, 6.4.1).
//! It knows blocks, not markers.
//!
//! Inline rows scroll off the screen, so they are final and appended (`follow`). A full-screen
//! page is aligned with the previous page only (`align`), a block is committed when it leaves
//! the top of the screen. Every input block ends in exactly one outcome and each call checks the
//! counts close in every build (ADR 7.3), a count that does not close is a hard error.

mod matching;
mod overlay;
mod retire;
mod scrolled;
mod window;

use super::{same_row, Block, BlockKind, Entry, PlainGap, Repeat, RowAt, ToolState, TurnRole};
pub(crate) use matching::screen_row_identity;
use matching::{collapse, equal, without_counter, Cand, Key};
pub use overlay::RcLog;
pub(crate) use overlay::{holds_run, text_rows};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone)]
enum Gap {
    Plain(PlainGap),
    Unclassified(String),
    /// A prompt that looks queued by its position alone: never a turn, never dropped, `--check`
    /// reports it apart when a later kept prompt equals it (decision 54). The flag is true when
    /// the position alone made it a preview, with no hint row and no grey text.
    Preview(String, bool),
    /// The rows of a cut block (ADR 8, decision 38): no entry when a turn holds them, an
    /// unclassified gap with them otherwise, a plain `cut` gap when none were seen.
    Cut(String),
}

#[derive(Clone)]
enum Body {
    Block { block: Block, key: Key },
    Gap(Gap),
}

/// A committed entry.
#[derive(Clone)]
struct Item {
    time_ms: u64,
    redrawn: bool,
    body: Body,
    /// Complete frames its text stood unchanged when it left the window, `u32::MAX` for an entry
    /// that never lived in the window.
    frames: u32,
    /// How many different texts it had in the window.
    versions: u32,
    /// The window block it was (`Live.id`), also for the gap a retired settled block became,
    /// `None` for any other gap.
    id: Option<u64>,
    /// The scroll-back redraws this item holds, one per copy: collapsed text and strip time
    /// (decision 63).
    redraws: Vec<(String, u64)>,
    /// The window block that made a gap that is no turn of it (the extra views of a prompt). Read
    /// only where the entries get their block, never by `holder_of`: the turn of the same
    /// `Live.id` stays the holder by identity, not by push order.
    origin: Option<u64>,
    /// The strip blocks a gap of the overlay stands for, each as the strip's cast event index and
    /// the block's first row in the strip. Listed for the gate measure, never written to the turns.
    strips: Vec<(u64, u64)>,
}

/// A replaced block whose fate is settled at the end.
#[derive(Clone)]
struct Listed {
    /// When it was first seen.
    time_ms: u64,
    text: String,
    /// It was a running tool.
    running: bool,
    /// The window block it was an earlier version of.
    owner: Option<u64>,
    /// How often these rows were drawn, vanished in between.
    drawings: u32,
    /// An earlier label over the same rows (stage 8.14), no drawing of the call.
    label: bool,
    /// Which note it is, given once and never rewritten: the drops of these rows name it
    /// (`DropEvent::note`) and it is the identity of a holder.
    note: u64,
    /// The place of its note in the order the notes were made (times of one block tie).
    order: usize,
    /// The window block of a running tool that was replaced with no owner named, only the id of
    /// the entry the note settles as. `owner` (placement, note key) is not changed by it. A note
    /// that more than one block hit (equal text, no owner) names no block: a wrong block is worse
    /// than none.
    block: Option<u64>,
}

/// A settled turn that a page did not show and that went into the history as a gap. It is the
/// last item (or one of the last), so a later page that shows it again at the same place takes it
/// back as one block (`restore_ghosts`).
#[derive(Clone)]
struct Ghost {
    /// Where its gap sits in `items`.
    index: usize,
    live: Live,
    /// The window block that stood before it, its collapsed text.
    prev: Option<String>,
    /// The slide that retired it, ghosts of one slide are kept together.
    slide: u64,
}

/// One text a prompt was drawn with and the frames it stood.
#[derive(Clone)]
struct View {
    block: Block,
    key: Key,
    frames: u32,
}

/// A block of the latest page, not committed yet. It keeps the time it was first seen.
#[derive(Clone)]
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
    /// The shortest text of this block that a page showed after a longer one: the text un-grew,
    /// so what came after it was never part of the block (a dotless label glued to an answer).
    base: Option<String>,
    /// A prompt drawn in other views of its text (cut, glued, drawn in part): every distinct text
    /// with the frames it stood. The text that stood longest is the turn, the others are gaps.
    views: Vec<View>,
    /// Which block it is, kept by every new version, so an exit from the window can be checked.
    id: u64,
}

/// A redraw burst (ADR 6.7) opens at a resume trigger and closes at the first frame with an idle
/// input box. Blocks first seen up to that time are history.
#[derive(Clone)]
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
#[derive(Clone)]
struct Dropped {
    rows: u64,
    times: u64,
    /// The page time (ms) of every drop, in order, for the gate listing (report only).
    drops_at: Vec<u64>,
    kind: String,
    /// Every drop of the text in order, with the block it came from (report only).
    events: Vec<DropEvent>,
}

/// One drop of a text: when, which window block it came from (`None` when no alignment names
/// one), the note of the replaced block that settles it at the end, and its place among all drops.
#[derive(Clone)]
struct DropEvent {
    at: u64,
    owner: Option<u64>,
    note: Option<u64>,
    seq: u64,
    raw: String,
}

/// Whether the entry that stands for a drop's block holds the dropped rows: all of them as one
/// unbroken run, some of them, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Whole,
    Partly,
    None,
}

impl Held {
    pub fn name(self) -> &'static str {
        match self {
            Held::Whole => "whole",
            Held::Partly => "partly",
            Held::None => "none",
        }
    }
}

/// A dropped text that the output shows nowhere: its rows and how often a page dropped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unshown {
    pub text: String,
    pub rows: u64,
    pub times: u64,
    /// The page time (ms) of every drop, in order. Not the item count: later gap inserts shift it.
    pub drops_at: Vec<u64>,
    /// The kind of the first block that was dropped: `User`, `Assistant`, `Tool`, `Unknown`.
    pub kind: String,
    /// The rows of the first dropped block as they were, one per line.
    pub raw: String,
    /// The output seq of the entry that stands for the block the text came from, if any.
    pub owner_seq: Option<u64>,
    pub held: Held,
    /// The window block the text came from, `None` when no alignment names one (each drop is its
    /// own entry then).
    pub owner: Option<u64>,
    /// The fate of the replaced block the drop settles with (`chrome:<rule>`, `superseded`, ...),
    /// `None` for a drop without a note.
    pub fate: Option<String>,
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
/// A kept block: its collapsed text, whether it is collapsed, its first row, the time it was
/// first seen, whether it is a tool, the window block id it came from and its collapsed rows.
type Kept = (String, bool, String, u64, bool, Option<u64>, Vec<String>);

/// Names the chrome rule a text of a replaced block belongs to.
pub type ChromeRule<'a> = &'a dyn Fn(&str) -> Option<&'static str>;

/// The text that identifies the call a progress row belongs to, when it names one.
pub type CallKey<'a> = &'a dyn Fn(&str) -> Vec<String>;

/// How many calls the first row of a tool block says ran, when it counts them.
pub type CallCount<'a> = &'a dyn Fn(&str) -> Option<u32>;

pub struct Finished {
    pub entries: Vec<Entry>,
    pub versions: Vec<(String, u32)>,
    pub dropped: BTreeMap<String, u64>,
    /// Per rule the drops no entry holds whole, one per run of drops of one text by one block, in
    /// text order.
    pub unshown: BTreeMap<&'static str, Vec<Unshown>>,
    pub drop_log: Vec<DropLog>,
    /// One entry per count of `dropped`: the fate, when the block was first seen (ms) and its text,
    /// for the gate listing (report only).
    pub fated: Vec<(String, u64, String)>,
    /// Per `fated` row the seq of the first entry of the kept item that holds it (superseded and
    /// collapsed-detail rows), `None` otherwise (report only).
    pub fate_holders: Vec<Option<u64>>,
    /// Per `fated` row, the sibling gap that holds it: its note and the seq of its output entry.
    pub fate_siblings: Vec<Option<(u64, u64)>>,
    /// Per `fated` row of a chrome form, the window block id and the row position in the block,
    /// `None` for every other fate (report only).
    pub fate_places: Vec<Option<(String, usize)>>,
    /// Rows with text that were not kept, per named rule, every time they were dropped, with the
    /// covered cut blocks (`cut-entry-cover`).
    pub lossy_rows: BTreeMap<&'static str, u64>,
    /// Every copy the scroll-back rule dropped, in item order (`ScrollbackDrop`).
    pub scrollback_redraw: Vec<ScrollbackDrop>,
}

/// One copy of a block the user scrolled back to under the pill that left the output as a redraw
/// of earlier output (`scrollback-redraw`, decision 63): its collapsed text, when the strip showed
/// it, the first entry at or after that time, and the entry that holds all its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollbackDrop {
    pub text: String,
    pub time_ms: u64,
    pub seq: u64,
    pub holder_seq: u64,
}

/// One distinct dropped text with every drop of it, shown or not (report only, gate listing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropLog {
    pub rule: &'static str,
    pub text: String,
    pub rows: u64,
    pub drops_at: Vec<u64>,
    /// Some drop of the text is held whole by no entry (`Finished::unshown`).
    pub unshown: bool,
    /// Per drop, in `drops_at` order: the holder entry's seq, how much it holds, and whether it
    /// is the first drop of its run, the one the unshown listing counts.
    pub holds: Vec<(Option<u64>, Held, bool)>,
    /// Per drop, in `drops_at` order: the rows as drawn, for the gauge's row-run recheck.
    pub raws: Vec<String>,
}

#[derive(Clone)]
pub struct Ledger {
    /// The latest page time any entry point saw, the time of a drop (report only).
    now_ms: u64,
    items: Vec<Item>,
    /// (answer text, first row of the tool block drawn right after it on the same page): the proof
    /// that a trailing paragraph of that answer is the tool's label.
    labels: HashSet<(String, String)>,
    window: Vec<Live>,
    cursor: usize,
    /// Gaps of a reprint not yet in `items`, each with the index of the item it goes before,
    /// indexes never decrease. `cursor` counts only `items` while this is not empty. Every entry
    /// that reads `items` calls `settle_gaps` first.
    staged: Vec<(usize, Item)>,
    burst: Burst,
    settle: u32,
    /// When the input box was idle, a trigger found late (a `/resume` block seen only when it
    /// scrolled off) ends at the first of these after it.
    idle: Vec<u64>,
    counts: Counts,
    /// Rows with text that a page or a window block did not keep, per rule (ADR 7.3).
    lossy: BTreeMap<&'static str, HashMap<String, Dropped>>,
    /// The collapsed texts of replaced blocks that have an item already, per window block when the
    /// replaced block is a version of one.
    dropped_seen: HashMap<(Option<u64>, String), u64>,
    /// Drops so far and notes so far, to order and name them.
    drop_seq: u64,
    next_note: u64,
    /// Those replaced blocks with the time they were first seen, in the order they were replaced.
    dropped_list: Vec<Listed>,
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
    /// Blocks that entered the window, to check they all end committed, replaced or live.
    window_in: u64,
    /// The last page was a cut block that continues nothing, a gap was already added.
    cut_pending: bool,
    /// The cut gaps (item index) and the window block that stood right under each when it was
    /// pushed: a scrolled-back fragment joins a cut gap only through the same block id.
    cut_gaps: Vec<(usize, u64)>,
    /// Collapsed text of every block in the history, to tell a scrolled-up page from news.
    held: HashSet<String>,
    /// The last page was scrolled up and placed by its run above the window: it proves no label.
    scrolled_page: bool,
    /// The chrome rule per block of the page being aligned, see `align_drawn`.
    drawn: Vec<Option<&'static str>>,
    /// The last scrolled-up page: collapsed texts of its blocks, the item count and the window top's
    /// collapsed text after its gaps went in. Proof the next equal page is the same frame chain.
    last_scrolled: Option<(Vec<String>, usize, Option<String>)>,
    /// The last page came with the agent's call keys (`align_keyed`).
    keyed: bool,
    /// Per block of the last page when it was not placed: held by the ledger at every place it
    /// may have (`Ledger::held_anyway`).
    covered: Vec<bool>,
    /// The blocks of the last page when it was skipped, they become gaps if it stays the last.
    skipped_last: Option<(Vec<Block>, u64)>,
    /// Blocks of overlay pages, once per key (ledger/overlay.rs).
    overlay: Vec<overlay::Seen>,
    /// Chains of overlay frames, resolved at the end.
    strips: Vec<overlay::Strip>,
    /// Id-known counts and records (ADR 69).
    rc: overlay::RcLog,
    overlay_keys: HashMap<overlay::StoreKey, usize>,
    /// Pages the window placed so far: the episode of a dialog page, a dialog seen again after a
    /// placed page is another dialog (ADR 58.9).
    placed_pages: u64,
    /// Blocks that are new since the last `take_new_blocks`.
    fresh: Vec<(Block, u64)>,
    /// The recording ended, the window is committed as it stands.
    ending: bool,
    /// Settled turns gapped by the last slide that retired some, see `Ghost`.
    ghosts: Vec<Ghost>,
    /// Slides so far.
    slides: u64,
    /// The next `Live.id`.
    next_id: u64,
    /// Text of the blocks the last slide that moved something committed above the run.
    scrolled: Vec<String>,
    /// Blocks that left the window by a named path: committed, retired as a gap or replaced.
    exited: HashSet<u64>,
    /// When each block left the window before the recording ended, by `Live.id` (decision 63).
    left_ms: HashMap<u64, u64>,
    /// The text of every block when it entered the window, to name one that left silently.
    seen: HashMap<u64, String>,
    /// Blocks that left the window by no named path: their text, a loss that nobody sees.
    silent: Vec<String>,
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
            now_ms: 0,
            settle: frames,
            items: Vec::new(),
            labels: HashSet::new(),
            window: Vec::new(),
            cursor: 0,
            staged: Vec::new(),
            burst: Burst::Idle,
            idle: Vec::new(),
            counts: Counts::default(),
            lossy: BTreeMap::new(),
            dropped_seen: HashMap::new(),
            drop_seq: 0,
            next_note: 0,
            dropped_list: Vec::new(),
            window_in: 0,
            maybe: Vec::new(),
            pages: 0,
            turn_starts: 0,
            held_last: HashMap::new(),
            occurrences: 0,
            cut_pending: false,
            cut_gaps: Vec::new(),
            held: HashSet::new(),
            skipped_last: None,
            scrolled_page: false,
            drawn: Vec::new(),
            last_scrolled: None,
            keyed: false,
            covered: Vec::new(),
            overlay: Vec::new(),
            strips: Vec::new(),
            rc: overlay::RcLog::default(),
            overlay_keys: HashMap::new(),
            placed_pages: 0,
            fresh: Vec::new(),
            ending: false,
            ghosts: Vec::new(),
            slides: 0,
            next_id: 0,
            scrolled: Vec::new(),
            exited: HashSet::new(),
            left_ms: HashMap::new(),
            seen: HashMap::new(),
            silent: Vec::new(),
        }
    }

    /// The text of every block that left the live window without a commit, a gap or a replaced
    /// rule (ADR 6.4.1). It must stay empty: nothing a page showed may vanish.
    pub fn silent_exits(&self) -> &[String] {
        &self.silent
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    /// The collapsed text of every block a rule dropped, once each: what the recording drew that
    /// the output may not hold.
    pub fn dropped_texts(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .lossy
            .values()
            .flat_map(|m| m.keys().cloned())
            .collect();
        all.sort();
        all.dedup();
        all
    }

    /// Rows with text that were not kept, per named rule, every time a page dropped them, as the
    /// finished conversion counts them (`Finished::lossy_rows`). Works on a copy.
    pub fn lossy_rows(&self) -> BTreeMap<&'static str, u64> {
        self.finished_copy().lossy_rows
    }

    fn lossy_rows_now(&self) -> BTreeMap<&'static str, u64> {
        self.lossy
            .iter()
            .map(|(rule, texts)| (*rule, texts.values().map(|d| d.rows * d.times).sum()))
            .collect()
    }

    /// Per rule: the rows of the distinct dropped texts that no block of the ledger or the live
    /// window holds, so the output shows them nowhere. `texts` is `lossy_texts`, computed once.
    pub fn lossy_unshown(
        texts: &BTreeMap<&'static str, Vec<Unshown>>,
    ) -> BTreeMap<&'static str, u64> {
        texts
            .iter()
            .map(|(rule, texts)| (*rule, texts.iter().map(|t| t.rows).sum()))
            .collect()
    }

    /// The drops no entry holds whole, per rule, as the finished conversion lists them. Works on a
    /// copy, the ledger is closed and finished the way `finish_with` does.
    pub fn lossy_texts(&self) -> BTreeMap<&'static str, Vec<Unshown>> {
        self.finished_copy().unshown
    }

    /// Every drop of every distinct dropped text, for the gate listing (`Finished::drop_log`).
    pub fn drop_log(&self) -> Vec<DropLog> {
        self.finished_copy().drop_log
    }

    fn finished_copy(&self) -> Finished {
        self.clone().finish_with(&|_| None, &|_| Vec::new())
    }

    /// A row the scroll strip did not keep, under its named rule (replay/scroll.rs).
    pub fn drop_strip_row(&mut self, rule: &'static str, text: &str) {
        let block = Block {
            kind: BlockKind::Unknown,
            text: text.to_string(),
            collapsed: false,
            repeat: None,
        };
        self.drop_rows(rule, &block, None, None);
    }

    /// The rows of `block` were not kept under `rule`. `owner` is the window block they came from,
    /// `note` the replaced-block note that settles them at the end, `None` when no alignment names
    /// one.
    pub(super) fn drop_rows(
        &mut self,
        rule: &'static str,
        block: &Block,
        owner: Option<u64>,
        note: Option<u64>,
    ) {
        self.drop_at(rule, block, owner, note, self.now_ms);
    }

    /// The same at a given page time.
    fn drop_at(
        &mut self,
        rule: &'static str,
        block: &Block,
        owner: Option<u64>,
        note: Option<u64>,
        at: u64,
    ) {
        let rows = block.text.lines().count() as u64;
        let entry = self
            .lossy
            .entry(rule)
            .or_default()
            .entry(collapse(&block.text))
            .or_insert_with(|| Dropped {
                rows,
                times: 0,
                drops_at: Vec::new(),
                kind: kind_name(block.kind),
                events: Vec::new(),
            });
        entry.times += 1;
        entry.drops_at.push(at);
        self.drop_seq += 1;
        entry.events.push(DropEvent {
            at,
            owner,
            note,
            seq: self.drop_seq,
            raw: block.text.clone(),
        });
    }

    /// A prompt that may repeat another one (`Block::repeat`), not part of any page alignment.
    /// It is dropped at the end only when a kept prompt is its copy, else it is a user turn.
    pub fn hold(&mut self, block: &Block, time_ms: u64) {
        self.now_ms = self.now_ms.max(time_ms);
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

    /// An idle input box was seen at `at_ms`, a trigger found later ends at the first one after it.
    pub fn note_idle(&mut self, at_ms: u64) {
        if self.idle.last() != Some(&at_ms) {
            self.idle.push(at_ms);
        }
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
        self.settle_gaps();
        self.cursor = 0;
    }

    /// Blocks of inline rows. At the end of the history they are appended, after a clear they
    /// are matched against the reprint.
    pub fn follow(&mut self, blocks: &[Block], time_ms: u64) -> Result<(), String> {
        self.now_ms = self.now_ms.max(time_ms);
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
            self.settle_gaps();
            self.push_block(&cand, time_ms, redrawn);
            self.cursor = self.items.len();
            return;
        }
        match &self.items[at].body {
            Body::Block { block, key } if equal((block, key), (cand.block, &cand.key)) => {
                self.counts.matched += 1;
                self.cursor = at + 1;
            }
            // The gap goes in before the item at the cursor and the cursor moves past it: the
            // gap is staged before the item, which stays under the cursor (see `staged`).
            _ => {
                self.counts.gapped += 1;
                let gap = Gap::Unclassified(cand.block.text.clone());
                self.staged.push((
                    at,
                    Item {
                        time_ms,
                        redrawn: false,
                        body: Body::Gap(gap),
                        frames: u32::MAX,
                        versions: 1,
                        id: None,
                        redraws: Vec::new(),
                        origin: None,
                        strips: Vec::new(),
                    },
                ));
            }
        }
    }

    /// The staged gaps go into `items` in one pass, in the order one insert each would give, and
    /// the cursor moves past them.
    pub(super) fn settle_gaps(&mut self) {
        if self.staged.is_empty() {
            return;
        }
        let staged = std::mem::take(&mut self.staged);
        self.cursor += staged.len();
        // Only the tail from the first gap on is moved.
        let first = staged[0].0.min(self.items.len());
        let tail = self.items.split_off(first);
        self.items.reserve(tail.len() + staged.len());
        let mut gaps = staged.into_iter().peekable();
        for (i, item) in tail.into_iter().enumerate() {
            while gaps.peek().is_some_and(|(at, _)| *at == first + i) {
                self.items.extend(gaps.next().map(|(_, gap)| gap));
            }
            self.items.push(item);
        }
        self.items.extend(gaps.map(|(_, gap)| gap));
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
            id: None,
            redraws: Vec::new(),
            origin: None,
            strips: Vec::new(),
        });
        self.fresh.push((cand.block.clone(), time_ms));
        self.counts.new += 1;
    }

    /// The same with the classification of dropped rows (decision 40): see `Finished`. `chrome`
    /// names the rule when a text is chrome.
    pub fn finish_with(self, chrome: ChromeRule, key: CallKey) -> Finished {
        self.finish_counted(chrome, key, &|_| None)
    }

    /// The same, and a tool block whose first row counts more calls than versions were noted for
    /// it gets the repeated drawings of its rows as versions too (`count_repeats`).
    pub fn finish_counted(self, chrome: ChromeRule, key: CallKey, count: CallCount) -> Finished {
        self.finish_all(Some((chrome, key, count)))
    }

    /// Equal rows drawn again under one label after they vanished are one version, unless the
    /// label counts more calls than versions were noted: then each repeated drawing, up to the
    /// missing count, is a version of its own (screen evidence, never text alone).
    fn count_repeats(
        &self,
        listed: &mut Vec<Listed>,
        count: CallCount,
        index_of: &HashMap<u64, usize>,
    ) {
        let head = |text: &str| text.lines().next().unwrap_or_default().to_string();
        let mut owners: Vec<u64> = listed.iter().filter_map(|l| l.owner).collect();
        owners.sort_unstable();
        owners.dedup();
        for id in owners {
            let of: Vec<&Listed> = listed
                .iter()
                .filter(|l| l.owner == Some(id) && !l.label)
                .collect();
            let finished = index_of.get(&id).and_then(|&i| match &self.items[i].body {
                Body::Block { block, .. } => count(&head(&block.text)),
                _ => None,
            });
            let said = of
                .iter()
                .filter_map(|l| count(&head(&l.text)))
                .chain(finished)
                .max()
                .unwrap_or(0);
            let missing = (said as usize).saturating_sub(of.len());
            let repeats: Vec<Listed> = of
                .iter()
                .flat_map(|l| std::iter::repeat_n((*l).clone(), l.drawings as usize - 1))
                .take(missing)
                .collect();
            listed.extend(repeats);
        }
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
    fn finish_all(mut self, rules: Option<(ChromeRule, CallKey, CallCount)>) -> Finished {
        self.settle_gaps();
        let _ = self.close();
        let mut out = Vec::new();
        let mut versions = Vec::new();
        let mut dropped: BTreeMap<String, u64> = BTreeMap::new();
        let mut fated: Vec<(String, u64, String)> = Vec::new();
        // The rules of the blocks the output leaves out.
        let mut chrome_items: Vec<&'static str> = Vec::new();
        let mut chrome_rows: Vec<(String, u64, String, String, usize)> = Vec::new();
        // Per fated row the `kept` index of its holder, resolved to an entry seq at the end.
        let mut fate_kept: Vec<Option<usize>> = Vec::new();
        let mut fate_siblings: Vec<Option<u64>> = Vec::new();
        let kept: Vec<Kept> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. } if block.kind != BlockKind::Cut => Some((
                    collapse(&block.text),
                    block.collapsed,
                    first_row(&block.text),
                    i.time_ms,
                    matches!(block.kind, BlockKind::Tool(_)),
                    i.id,
                    block_rows(&block.text),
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
        // The item each window block became, by `Live.id`: items go in above others and a
        // restored block leaves the history, an index taken at commit time would drift.
        // The gap a retired block became keeps its id for the holder of its drops only, its
        // versions keep their place by time (PLAN 0b-1 2.2: no output change).
        let holder_of: HashMap<u64, usize> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| item.id.map(|id| (id, i)))
            .collect();
        let index_of: HashMap<u64, usize> = holder_of
            .iter()
            .filter(|(_, &i)| matches!(self.items[i].body, Body::Block { .. }))
            .map(|(&id, &i)| (id, i))
            .collect();
        let mut listed = std::mem::take(&mut self.dropped_list);
        if let Some((_, _, count)) = rules {
            self.count_repeats(&mut listed, count, &index_of);
        }
        // A version of a window block goes right before the item the block became, the others by
        // time.
        let owner = |l: &Listed| l.owner.and_then(|id| index_of.get(&id).copied());
        listed.sort_by_key(|l| (l.time_ms, owner(l).is_none()));
        let listed: Vec<(Listed, Option<usize>)> = listed
            .into_iter()
            .map(|l| {
                let at = owner(&l);
                (l, at)
            })
            .collect();
        // The other versions of each window block, a label noted alone is held by the head row of
        // one that ends as a gap (decision 61).
        let siblings: Vec<(Option<u64>, String, u64, usize, u64)> = listed
            .iter()
            .filter(|(l, _)| !l.label)
            .map(|(l, _)| (l.owner, l.text.clone(), l.time_ms, l.order, l.note))
            .collect();
        let mut listed = listed.into_iter().peekable();
        let mut holders: HashMap<(u64, String), HashSet<usize>> = HashMap::new();
        // The unclassified gap each note was settled as, by note.
        let mut note_gap: HashMap<u64, u64> = HashMap::new();
        // The fate each note got, for the listing (a `chrome:<rule>` drop is chrome by the converter).
        let mut note_fate: HashMap<u64, String> = HashMap::new();
        let mut settle = |out: &mut Vec<Entry>, until: Option<(u64, usize)>| {
            while let Some((
                Listed {
                    time_ms: time,
                    text,
                    running,
                    owner: owner_id,
                    label,
                    order: note_order,
                    note: note_id,
                    block,
                    ..
                },
                _,
            )) = listed.next_if(|(l, at)| {
                until.is_none_or(|(u, index)| l.time_ms < u || *at == Some(index))
            }) {
                let Some((chrome, key, _)) = rules else {
                    continue;
                };
                // Equal copies of one window block's rows: a kept block holds one of them only.
                let copy = owner_id.map(|id| (id, collapse(&text)));
                let none = HashSet::new();
                let taken = copy.as_ref().and_then(|c| holders.get(c)).unwrap_or(&none);
                let note = Note {
                    text: &text,
                    time,
                    label,
                    owner: owner_id,
                };
                let gapped = |f: &str| f == "uncategorised" || f == "running-label";
                let (mut fate, mut holder) = fate_of(&note, (chrome, key), &kept, taken);
                let mut sibling_note = None;
                if label && gapped(&fate) && owner_id.is_some() {
                    let head = first_row(&text);
                    let by_sibling = siblings.iter().find(|(o, t, tm, at, _)| {
                        let sibling = Note {
                            text: t,
                            time: *tm,
                            label: false,
                            owner: *o,
                        };
                        // A version noted before the label was a screen before it, the label
                        // is not its head row and would drop without a gap.
                        *o == owner_id
                            && *at > note_order
                            && t.contains('\n')
                            && first_row(t) == head
                            && gapped(&fate_of(&sibling, (chrome, key), &kept, &HashSet::new()).0)
                    });
                    if let Some((.., sibling)) = by_sibling {
                        (fate, holder) = ("superseded".to_string(), None);
                        sibling_note = Some(*sibling);
                    }
                }
                if let (Some(c), Some(i)) = (copy, holder) {
                    holders.entry(c).or_default().insert(i);
                }
                *dropped.entry(fate.clone()).or_default() += 1;
                fated.push((fate.clone(), time, text.clone()));
                fate_kept.push(holder);
                fate_siblings.push(sibling_note);
                note_fate.insert(note_id, fate.clone());
                if fate == "uncategorised" || fate == "running-label" {
                    let seq = out.len() as u64;
                    let mut gap = Entry::unclassified(seq, time, &text);
                    gap.set_block(owner_id.or(block));
                    note_gap.insert(note_id, seq);
                    out.push(if running { gap.running_version() } else { gap });
                }
            }
        };
        // Cut blocks a held text covers: no entry, listed as `cut-entry-cover` (text, time, id).
        let mut covered: Vec<(String, u64, Option<u64>)> = Vec::new();
        // Per item, where its entries start and where the entries before them end.
        let mut bounds: Vec<(usize, usize)> = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let before = out.len();
            settle(&mut out, Some((item.time_ms, index)));
            bounds.push((before, out.len()));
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
            // A block whose every row was drawn as a table form (by row, `Key::drawn`) was aligned on
            // like any other, it leaves the output, each row counted by its rule.
            if let Body::Block { block, key } = &item.body {
                if let (BlockKind::Unknown, Some(rule)) = (block.kind, key.drawn) {
                    let id = item.id.map_or(String::from("-"), |i| i.to_string());
                    let rows = block.text.lines().filter(|l| !l.trim().is_empty());
                    for (pos, row) in rows.enumerate() {
                        chrome_items.push(rule);
                        // The listing names the form, the window block and the row position.
                        chrome_rows.push((
                            format!("chrome:{rule}"),
                            item.time_ms,
                            row.to_string(),
                            id.clone(),
                            pos,
                        ));
                    }
                    continue;
                }
            }
            let cut_text = match &item.body {
                Body::Block { block, .. } if block.kind == BlockKind::Cut => Some(&block.text),
                Body::Gap(Gap::Cut(text)) => Some(text),
                _ => None,
            };
            if let Some(text) = cut_text {
                let entry = cut_entry(seq, item.time_ms, text, &held);
                if entry.is_none() {
                    covered.push((text.clone(), item.time_ms, item.id));
                }
                out.extend(entry);
                continue;
            }
            match &item.body {
                Body::Gap(Gap::Plain(reason)) => out.push(Entry::gap(seq, item.time_ms, *reason)),
                Body::Gap(Gap::Cut(_)) => {}
                Body::Gap(Gap::Preview(text, position_only)) => {
                    let entry = Entry::unclassified(seq, item.time_ms, text).queue_preview();
                    out.push(if *position_only {
                        entry.position_only()
                    } else {
                        entry
                    })
                }
                Body::Gap(Gap::Unclassified(text)) => {
                    out.push(Entry::unclassified(seq, item.time_ms, text))
                }
                Body::Block { block, .. } => push_block_entries(&mut out, item, block),
            }
        }
        let items_end = out.len();
        // Every entry an item made names its window block (R.10.1).
        for (index, item) in self.items.iter().enumerate() {
            let end = bounds.get(index + 1).map_or(items_end, |b| b.0);
            out[bounds[index].1..end].iter_mut().for_each(|e| {
                e.set_block(item.id.or(item.origin));
                e.set_strips(&item.strips);
            });
        }
        settle(&mut out, None);
        let mut fate_places: Vec<Option<(String, usize)>> = vec![None; fated.len()];
        for (fate, time, text, id, pos) in chrome_rows {
            fated.push((fate, time, text));
            fate_places.push(Some((id, pos)));
            fate_kept.push(None);
            fate_siblings.push(None);
        }
        for rule in chrome_items {
            *dropped.entry(format!("chrome:{rule}")).or_default() += 1;
        }
        // `kept` runs over the block items that are not cut, in item order.
        let kept_item: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| matches!(&i.body, Body::Block { block, .. } if block.kind != BlockKind::Cut))
            .map(|(n, _)| n)
            .collect();
        let fate_holders: Vec<Option<u64>> = fate_kept
            .iter()
            .map(|k| k.map(|k| bounds[kept_item[k]].1 as u64))
            .collect();
        // The entries of the item at `index`.
        let item_entries = |index: usize| {
            let end = bounds.get(index + 1).map_or(items_end, |b| b.0);
            bounds[index].1..end
        };
        let entries_of = |owner: Option<u64>, note: Option<u64>| -> Vec<usize> {
            let mut at: Vec<usize> = Vec::new();
            at.extend(
                owner
                    .and_then(|id| holder_of.get(&id))
                    .into_iter()
                    .flat_map(|&i| item_entries(i)),
            );
            at.extend(note.and_then(|n| note_gap.get(&n)).map(|&seq| seq as usize));
            at
        };
        // ponytail: the cover stays a substring test, the owner rule replaces it in 0b-2 (R.9 CUT_ENTRY COVER).
        for (text, at, id) in covered {
            let block = Block {
                kind: BlockKind::Cut,
                text,
                collapsed: false,
                repeat: None,
            };
            self.drop_at("cut-entry-cover", &block, id, None, at);
        }
        // Each redraw names the first entry of its holder and the first entry at or after it.
        let scrollback_redraw = self
            .items
            .iter()
            .enumerate()
            .flat_map(|(index, item)| item.redraws.iter().map(move |r| (index, r)))
            .map(|(index, (text, time_ms))| ScrollbackDrop {
                text: text.clone(),
                time_ms: *time_ms,
                seq: out
                    .iter()
                    .position(|e| e.time_ms() >= *time_ms)
                    .unwrap_or(out.len()) as u64,
                holder_seq: bounds[index].1 as u64,
            })
            .collect();
        let lossy_rows = self.lossy_rows_now();
        let (unshown, drop_log) = verdicts(&self.lossy, &out, entries_of, &note_fate);
        Finished {
            entries: out,
            versions,
            dropped,
            unshown,
            drop_log,
            fated,
            fate_holders,
            fate_places,
            fate_siblings: fate_siblings
                .into_iter()
                .map(|n| n.and_then(|n| note_gap.get(&n).map(|seq| (n, *seq))))
                .collect(),
            lossy_rows,
            scrollback_redraw,
        }
    }

    /// The recording ended: the live window is committed, the held prompts are settled and the
    /// counts are checked. Calling it again changes nothing.
    pub fn close(&mut self) -> Result<(), String> {
        self.settle_gaps();
        // What stands on the last screen stayed until the recording ended.
        self.window.iter_mut().for_each(|l| l.frames = u32::MAX);
        self.ending = true;
        self.commit_all();
        self.resolve_overlay();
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
        let mut kept_rows: Vec<(u64, String, String)> = self
            .items
            .iter()
            .filter_map(|i| match &i.body {
                Body::Block { block, .. }
                    if block.kind == BlockKind::User && block.repeat.is_none() =>
                {
                    Some((i.time_ms, collapse(&block.text), first_row(&block.text)))
                }
                _ => None,
            })
            .collect();
        kept_rows.sort_by_key(|(t, _, _)| *t);
        // The first drawn row of each kept prompt, in step with `kept`.
        let first_rows: Vec<String> = kept_rows.iter().map(|(_, _, f)| f.clone()).collect();
        let kept: Vec<(u64, String)> = kept_rows.into_iter().map(|(t, k, _)| (t, k)).collect();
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
                        // The header shows the first drawn row of the prompt it follows, exactly.
                        let first_row =
                            block.repeat == Some(Repeat::Sticky) && first_rows[k] == *own;
                        if (is_copy(&kept[k].1, own, cut) || first_row) && (!cut || unique(own)) {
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
                Body::Gap(Gap::Preview(
                    block.text.clone(),
                    block.repeat == Some(Repeat::Inferred),
                ))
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
                    id: None,
                    redraws: Vec::new(),
                    origin: None,
                    strips: Vec::new(),
                },
            );
        }
    }

    /// The page is the one before: every block of the window stood one more frame.
    pub fn repeat_frame(&mut self) {
        for live in &mut self.window {
            live.frames += 1;
            let norm = live.key.norm.clone();
            if let Some(view) = live.views.iter_mut().find(|v| v.key.norm == norm) {
                view.frames += 1;
            }
        }
    }

    /// A page that is not placed (an overlay, or a menu drawn over the screen) can show a call the
    /// window holds as running in its finished state. That is the same call, the window takes the
    /// finished block, so the call is not committed as a stale running turn at the end.
    pub fn finish_running_from(&mut self, blocks: &[Block]) {
        let mut taken: Vec<usize> = Vec::new();
        for block in blocks
            .iter()
            .filter(|b| matches!(b.kind, BlockKind::Tool(ToolState::Done | ToolState::Failed)))
        {
            let finished = matching::row_identity(block);
            // The same call: the rows of the running block, counter left out, are the first rows
            // of the finished block. The running block with the most rows is the best fit, a
            // label alone is the start of every finished block with that label.
            let at = self
                .window
                .iter()
                .enumerate()
                .filter(|(i, l)| {
                    let rows = matching::row_identity(&l.block);
                    !l.committed
                        && !taken.contains(i)
                        && l.block.kind == BlockKind::Tool(ToolState::Running)
                        && names_its_call(&rows)
                        && finished.starts_with(&rows)
                })
                .max_by_key(|(i, l)| {
                    (
                        matching::row_identity(&l.block).len(),
                        std::cmp::Reverse(*i),
                    )
                })
                .map(|(i, _)| i);
            if let Some(i) = at {
                taken.push(i);
                self.window[i].block = block.clone();
                self.window[i].key = Key::of(block);
            }
        }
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
                    id: None,
                    redraws: Vec::new(),
                    origin: None,
                    strips: Vec::new(),
                });
            }
        }
    }
}

/// What became of a replaced block: chrome by a named rule, held by a kept block that is
/// collapsed or not (the block is the text or a later version that starts with it), or nothing
/// of the kind.
/// The fate of a replaced block and the kept block that holds it. `taken` are kept blocks that
/// already hold an equal copy of it (the label counts more calls), they hold no second one.
fn fate_of(
    note: &Note,
    (chrome, key): (ChromeRule, CallKey),
    kept: &[Kept],
    taken: &HashSet<usize>,
) -> (String, Option<usize>) {
    let (text, time) = (note.text, note.time);
    if let Some(rule) = chrome(text) {
        return (format!("chrome:{rule}"), None);
    }
    let rows = collapse(text);
    let head = first_row(text);
    let keys = key(text);
    // The rows under the head of a progress row (`⎿ $ command`) are text of that call. A kept
    // tool block supersedes the row only when it holds the call key as a whole word and every row
    // under the head: a group row `Ran 1 shell command`, a later answer or a key inside a longer
    // word does not hold them, the rows would be lost.
    let detail: Vec<String> = text
        .lines()
        .skip(1)
        .filter(|r| !is_status_row(r))
        // The rows begin with a result corner and a prompt sign, whatever the agent draws: only the
        // text from its first letter or digit on is compared.
        .map(|r| collapse(r.trim_start_matches(|c: char| !c.is_alphanumeric())))
        .filter(|r| !r.is_empty())
        .collect();
    // The command rows of the note (`⎿  $ command`) and the rest of its rows under the head.
    let command_of = |row: &str| {
        row.trim_start()
            .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '$')
            .strip_prefix("$ ")
            .map(collapse)
    };
    let commands: Vec<String> = text.lines().filter_map(command_of).collect();
    // Row index of each command in the note, counted like `block_rows`, for the same-row proof.
    let command_rows: Vec<(usize, String)> = block_rows(text)
        .iter()
        .enumerate()
        .filter_map(|(n, r)| command_of(r).map(|c| (n, c)))
        .collect();
    let others: Vec<&String> = detail.iter().filter(|r| !commands.contains(r)).collect();
    let holds_call = |held: &str, krows: &[String]| {
        if commands.is_empty() {
            return keys.iter().any(|k| contains_whole(held, k))
                && detail.iter().all(|r| {
                    let r = r.trim_end_matches('…').trim_end();
                    krows.iter().any(|k| {
                        collapse(k.trim_start_matches(|c: char| !c.is_alphanumeric())) == r
                    })
                });
        }
        // The command of the note is the command of the kept block, equal after squeezing (a
        // command cut with `…` is the start of it), and every other row is a whole row of it.
        let kept_commands: Vec<(usize, String)> = krows
            .iter()
            .enumerate()
            .filter_map(|(n, r)| {
                command_of(r)
                    .or_else(|| {
                        let inner = r.strip_suffix(')')?.split_once('(')?.1;
                        (n == 0).then(|| collapse(inner))
                    })
                    .map(|c| (n, c))
            })
            .collect();
        // A cut command is held only by the row at its own place in the block of its id (labels
        // H2): the same block and row, the text only checks it is a truncation. Text alone never
        // proves a cut row (decision 48).
        let owner = note.owner.unwrap_or_default();
        command_rows.iter().all(|(at, c)| {
            kept_commands.iter().any(|(n, k)| {
                k == c
                    || (c.ends_with('…')
                        && same_row(
                            RowAt {
                                block: owner,
                                row: *at,
                                text: c,
                            },
                            RowAt {
                                block: owner,
                                row: *n,
                                text: k,
                            },
                        ))
            })
        }) && others.iter().all(|r| {
            krows
                .iter()
                .any(|k| collapse(k.trim_start_matches(|c: char| !c.is_alphanumeric())) == **r)
        })
    };
    // A note of a window block is held only by that block, never by another block with its words
    // in front or the same call head (decision 48). A note with no id has no identity and is held
    // by nothing, so it stays a gap.
    let own = |id: &Option<u64>| note.owner.is_some() && *id == note.owner;
    let free = || {
        kept.iter()
            .enumerate()
            .filter(|(i, (_, _, _, _, _, id, _))| !taken.contains(i) && own(id))
    };
    // A label noted alone is held by the finished head of its own window block (decision 61, 48):
    // another block that finishes with an equal call is no state change of this one.
    let own_holder = || {
        free().find(|(_, (held, _, _, at, tool, _, krows))| {
            note.label
                && !held.starts_with(&rows)
                && *tool
                && *at >= time
                && holds_call(held, krows)
        })
    };
    let holds_finished = || {
        free()
            .filter(|_| !note.label)
            .find(|(_, (held, _, _, at, tool, _, krows))| {
                !held.starts_with(&rows) && *tool && *at >= time && holds_call(held, krows)
            })
            .filter(|_| !free().any(|(_, (held, _, _, _, _, _, _))| held.starts_with(&rows)))
    };
    if let Some((i, (_, collapsed, row, _, _, holder_id, _))) = own_holder().or_else(holds_finished)
    {
        // The finished form holds the call, not always the label over it: a label that names
        // the call (its own key, `Running 1 shell command…`) is held, a description is not and
        // stays an earlier-version gap (stage 8.14, decision 52).
        // A block cut to a row under its label (`⎿ $ …`, starting with a marker) has no label,
        // that row is the call's own text.
        // A timer bracket after the head, `(4s)`, is no part of the label (head-flip rule 9dd5bd43).
        let label = retire::without_timer(&head);
        let label = without_counter(&label);
        let label = match label.starts_with(|c: char| c.is_alphanumeric()) {
            true => label.trim_end_matches('…').trim_end(),
            false => "",
        };
        // Held only when it is the call itself (the holder's head row or the command), never by
        // equal words in the output (decision 48).
        // A label noted alone is also held by the finished head of its own window block, `Calling x`
        // by `Called x` (decision 61, a relabel of one block, never by name alone, decision 48).
        let finished = note.label && *holder_id == note.owner && keys.iter().any(|k| k == row);
        let named = *row == label || keys.iter().any(|k| k == label) || finished;
        let fate = if !(named || label.is_empty()) {
            "running-label"
        } else if *collapsed {
            "collapsed-detail"
        } else {
            "superseded"
        };
        return (fate.to_string(), Some(i));
    }
    // Held whole: every row of the note is a whole row of the kept block, in order, from its top.
    // A head row `Name(args)` alone, with nothing under it, is held by an equal first row.
    let note_rows: Vec<String> = text
        .lines()
        .filter(|r| !is_status_row(r))
        .map(collapse)
        .filter(|r| !r.is_empty())
        .collect();
    let found = free().find(|(_, (_, _, _, _, _, _, rows))| {
        !note_rows.is_empty()
            && rows.len() >= note_rows.len()
            && rows.iter().zip(&note_rows).all(|(a, b)| a == b)
    });
    match found {
        Some((i, (_, true, _, _, _, _, _))) => ("collapsed-detail".to_string(), Some(i)),
        Some((i, (_, false, _, _, _, _, _))) => ("superseded".to_string(), Some(i)),
        None => ("uncategorised".to_string(), None),
    }
}

/// The progress states Claude Code draws under a call head while it runs (`Agent(x)` over
/// `Initializing…`, `Fetch(x)` over `Fetching…`), measured on the recordings. Exact rows, a named
/// list, no prefix: the finished block replaces them, they are status chrome of the call.
const STATUS_ROWS: [&str; 2] = ["Initializing…", "Fetching…"];

fn is_status_row(row: &str) -> bool {
    STATUS_ROWS.contains(&collapse(row.trim_start_matches(|c: char| !c.is_alphanumeric())).as_str())
}

/// The collapsed rows of a text, empty rows left out.
fn block_rows(text: &str) -> Vec<String> {
    text.lines()
        .map(collapse)
        .filter(|r| !r.is_empty())
        .collect()
}

/// `needle` stands in `text` as a whole: not inside a longer word.
fn contains_whole(text: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(needle).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + needle.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// A noted replaced block as `fate_of` reads it.
struct Note<'a> {
    text: &'a str,
    time: u64,
    /// The earlier label of a running call, noted alone (stage 8.14).
    label: bool,
    /// The window block the note is an earlier version of.
    owner: Option<u64>,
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
        BlockKind::Thinking => TurnRole::Thinking,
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

/// The rows say which call this is: a command row under the label, or a first row that is the
/// call itself (`Read(a)`). A label alone (`Running checks`) fits every call with that label.
fn names_its_call(rows: &[String]) -> bool {
    rows.len() >= 2
        || rows
            .first()
            .is_some_and(|row| row.ends_with(')') && row.contains('('))
}

/// Rows of a text that count: trimmed, no blank row.
fn drop_rows_of(text: &str) -> Vec<String> {
    text.lines()
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .collect()
}

/// The first place where `want` stands as one unbroken run in `have`, in order, on rows nobody took
/// yet.
fn free_run(have: &[String], used: &[bool], want: &[String]) -> Option<usize> {
    if want.is_empty() || want.len() > have.len() {
        return None;
    }
    (0..=have.len() - want.len()).find(|&at| {
        want.iter()
            .enumerate()
            .all(|(k, w)| !used[at + k] && have[at + k] == *w)
    })
}

/// Marks the rows of `have` that some row of `want` equals and nobody took yet, one row per wanted
/// row, and returns them: a holder row serves one drop only, so `partly` needs a free row.
fn take_free_rows(have: &[String], used: &mut [bool], want: &[String]) -> Vec<usize> {
    let mut took = Vec::new();
    for w in want {
        if let Some(at) = (0..have.len()).find(|&at| !used[at] && have[at] == *w) {
            used[at] = true;
            took.push(at);
        }
    }
    took
}

/// What the entries say about every drop (ADR 7.3, PLAN R.3 0b-1). A drop is held only by the
/// entry of the block it came from (`entries_of`, its window block id and its note), never by
/// equal text elsewhere. One holder per unbroken run of drops of one text by one block: the run
/// takes its rows once, a second run of the same rows needs them a second time. A drop with no
/// owner is a run of its own and has no holder.
fn verdicts(
    lossy: &BTreeMap<&'static str, HashMap<String, Dropped>>,
    entries: &[Entry],
    entries_of: impl Fn(Option<u64>, Option<u64>) -> Vec<usize>,
    note_fate: &HashMap<u64, String>,
) -> (BTreeMap<&'static str, Vec<Unshown>>, Vec<DropLog>) {
    struct One<'a> {
        rule: &'static str,
        text: &'a str,
        d: &'a Dropped,
        e: &'a DropEvent,
        held: Held,
        seq: Option<u64>,
        /// The drop seq that starts the run this drop belongs to.
        run: u64,
    }
    let mut all: Vec<One> = Vec::new();
    for (rule, texts) in lossy {
        for (text, d) in texts {
            for e in &d.events {
                all.push(One {
                    rule,
                    text,
                    d,
                    e,
                    held: Held::None,
                    seq: None,
                    run: e.seq,
                });
            }
        }
    }
    all.sort_by_key(|o| o.e.seq);
    // Rows of each entry already taken by a run.
    let mut used: HashMap<usize, Vec<bool>> = HashMap::new();
    let mut last: HashMap<u64, (&'static str, &str, Held, Option<u64>, u64)> = HashMap::new();
    for o in all.iter_mut() {
        if let Some(owner) = o.e.owner {
            if let Some((rule, text, held, seq, run)) = last.get(&owner) {
                if *rule == o.rule && *text == o.text {
                    (o.held, o.seq, o.run) = (*held, *seq, *run);
                    continue;
                }
            }
        }
        let want = drop_rows_of(&o.e.raw);
        let mut best = (Held::None, None);
        // The rows a partly try took, freed again when a later holder takes the drop whole.
        let mut tried: Option<(usize, Vec<usize>)> = None;
        for at in entries_of(o.e.owner, o.e.note) {
            let have = drop_rows_of(entries[at].text().unwrap_or_default());
            let taken = used.entry(at).or_insert_with(|| vec![false; have.len()]);
            if let Some(start) = free_run(&have, taken, &want) {
                taken[start..start + want.len()]
                    .iter_mut()
                    .for_each(|t| *t = true);
                best = (Held::Whole, Some(entries[at].seq()));
                if let Some((at, rows)) = tried.take() {
                    let taken = used.get_mut(&at).expect("rows of a tried entry");
                    rows.into_iter().for_each(|r| taken[r] = false);
                }
                break;
            }
            let took = if best.0 == Held::None {
                take_free_rows(&have, taken, &want)
            } else {
                Vec::new()
            };
            if !took.is_empty() {
                best = (Held::Partly, Some(entries[at].seq()));
                tried = Some((at, took));
            } else if best.1.is_none() {
                best.1 = Some(entries[at].seq());
            }
        }
        (o.held, o.seq) = best;
        if let Some(owner) = o.e.owner {
            last.insert(owner, (o.rule, o.text, o.held, o.seq, o.run));
        }
    }
    // Per run: the first drop not held whole counts in the listing, the run's later drops add to it.
    let mut group: HashMap<u64, usize> = HashMap::new();
    let mut unshown: BTreeMap<&'static str, Vec<Unshown>> =
        lossy.keys().map(|r| (*r, Vec::new())).collect();
    let mut first: HashMap<u64, bool> = HashMap::new();
    for o in all.iter().filter(|o| o.held != Held::Whole) {
        let list = unshown.entry(o.rule).or_default();
        match group.get(&o.run) {
            Some(&at) => {
                list[at].times += 1;
                list[at].drops_at.push(o.e.at);
                if o.held == Held::None {
                    list[at].held = Held::None;
                }
                first.insert(o.e.seq, false);
            }
            None => {
                group.insert(o.run, list.len());
                first.insert(o.e.seq, true);
                list.push(Unshown {
                    text: o.text.to_string(),
                    rows: o.d.rows,
                    times: 1,
                    drops_at: vec![o.e.at],
                    kind: o.d.kind.clone(),
                    raw: o.e.raw.clone(),
                    owner_seq: o.seq,
                    held: o.held,
                    owner: o.e.owner,
                    fate: o.e.note.and_then(|n| note_fate.get(&n).cloned()),
                });
            }
        }
    }
    unshown
        .values_mut()
        .for_each(|l| l.sort_by(|a, b| a.text.cmp(&b.text)));
    let mut log = Vec::new();
    for (rule, texts) in lossy {
        let mut names: Vec<&String> = texts.keys().collect();
        names.sort();
        for text in names {
            let d = &texts[text];
            let mut mine: Vec<&One> = all
                .iter()
                .filter(|o| o.rule == *rule && o.text == text.as_str())
                .collect();
            mine.sort_by_key(|o| o.e.seq);
            log.push(DropLog {
                rule,
                text: text.clone(),
                rows: d.rows,
                drops_at: mine.iter().map(|o| o.e.at).collect(),
                unshown: mine.iter().any(|o| o.held != Held::Whole),
                holds: mine
                    .iter()
                    .map(|o| {
                        (
                            o.seq,
                            o.held,
                            o.held != Held::Whole && first.get(&o.e.seq) == Some(&true),
                        )
                    })
                    .collect(),
                raws: mine.iter().map(|o| o.e.raw.clone()).collect(),
            });
        }
    }
    (unshown, log)
}
