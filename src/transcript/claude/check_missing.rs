//! The `missing` rule of `--check` (ADR 8, decision 36, widened after the G9 diagnostics): every
//! prompt, answer part and call of the recording span must be in a turn or an unclassified gap.

use super::transcript::{collapse, Item};
use std::collections::{BTreeMap, HashSet};

/// What `missing` found and what it left out, per reason.
pub(super) struct Found {
    pub lines: Vec<String>,
    pub excluded: BTreeMap<&'static str, u64>,
    /// Pre-start items the screen does not prove were drawn: not in `lines`, counted on their own.
    pub unproven: u64,
}

/// What the check knows about the recording for the rule.
pub(super) struct Span<'a> {
    pub start_ms: i64,
    pub end_ms: i64,
    pub screen: &'a Screen,
}

/// Every distinct row the cast drew, read once in the forms the rule searches.
pub(super) struct Screen {
    /// One row per line, collapsed, without backticks.
    text: String,
    /// The same, lower case.
    lower: String,
    /// Each row whole, also without its leading marker glyph.
    rows: HashSet<String>,
}

impl Screen {
    pub(super) fn new(screen: &str) -> Self {
        let text = screen
            .lines()
            .map(|l| collapse(l).replace('`', ""))
            .collect::<Vec<_>>()
            .join("\n");
        let mut rows = HashSet::new();
        for row in text.lines() {
            let bare = row.trim_start_matches(|c: char| !c.is_alphanumeric());
            rows.insert(row.trim().to_string());
            rows.insert(bare.trim().to_string());
        }
        Screen {
            lower: text.to_lowercase(),
            text,
            rows,
        }
    }
}

/// What the rule makes of an item that no turn and no unclassified gap holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// Lost by the output. `pre_start` when it is history the screen proves was drawn.
    Missing { pre_start: bool },
    /// Excluded: a kind no cast draws, and this recording drew none either.
    NeverDrawn,
    /// Excluded: a call of a group run, counted by the group-row rule.
    GroupRun,
    /// Excluded: stamped after the recording end.
    AfterRecording,
    /// From before the recording start and the screen does not prove it was drawn: not missing,
    /// counted as pre-start unproven.
    PreStartUnproven,
}

impl Fate {
    /// The reason in the coverage dump.
    pub(super) fn coverage_reason(self) -> &'static str {
        match self {
            Fate::Missing { .. } => "missing",
            Fate::NeverDrawn => "never_drawn",
            Fate::GroupRun => "folded",
            Fate::AfterRecording => "after_recording",
            Fate::PreStartUnproven => "before_recording_unproven",
        }
    }
}

/// The fate of the item at `at`, `None` when a turn or an unclassified gap holds it (`covered`).
/// `folded` holds the calls of group runs. An item stamped after the recording is left out, one
/// from before it is missing only when the screen proves it was drawn (ADR 8, exclusions).
pub(super) fn fate(
    at: usize,
    item: &Item,
    covered: &HashSet<usize>,
    folded: &HashSet<usize>,
    span: &Span,
    ts_of: &dyn Fn(&Item) -> i64,
) -> Option<Fate> {
    if covered.contains(&at) {
        return None;
    }
    // A kind that no cast draws, unless this recording drew it: then it is checkable.
    if never_drawn(item) && !drawn_here(item, span.screen) {
        return Some(Fate::NeverDrawn);
    }
    let when = ts_of(item);
    Some(if folded.contains(&at) {
        Fate::GroupRun
    } else if when > span.end_ms {
        Fate::AfterRecording
    } else if when >= span.start_ms {
        Fate::Missing { pre_start: false }
    } else if on_screen(item, span.screen) {
        Fate::Missing { pre_start: true }
    } else {
        Fate::PreStartUnproven
    })
}

/// One line per prompt, answer part, call or notice whose fate is missing, the excluded ones
/// counted per reason.
pub(super) fn missing(
    items: &[Item],
    covered: &HashSet<usize>,
    folded: &HashSet<usize>,
    span: &Span,
    ts_of: &dyn Fn(&Item) -> i64,
) -> Found {
    let mut found = Found {
        lines: Vec::new(),
        excluded: BTreeMap::new(),
        unproven: 0,
    };
    for (at, item) in items.iter().enumerate() {
        let Some(line) = describe(item) else {
            continue;
        };
        let key = match fate(at, item, covered, folded, span, ts_of) {
            None => continue,
            Some(Fate::Missing { pre_start: false }) => {
                found.lines.push(line);
                continue;
            }
            Some(Fate::Missing { pre_start: true }) => {
                found.lines.push(line);
                "counted-proven-on-screen"
            }
            Some(Fate::PreStartUnproven) => {
                found.unproven += 1;
                continue;
            }
            Some(Fate::NeverDrawn) => "never-drawn",
            Some(Fate::GroupRun) => "group-run",
            Some(Fate::AfterRecording) => "after-recording",
        };
        *found.excluded.entry(key).or_default() += 1;
    }
    found
}

/// The recording shows a row of this never-drawn kind: its text for a prompt or an answer, `Name(`
/// for a call. Case does not count, the words of an answer are lower case.
fn drawn_here(item: &Item, screen: &Screen) -> bool {
    let needle = match item {
        Item::ToolUse { name, .. } => format!("{name}("),
        other => match head_of(other) {
            Some(head) => head,
            None => return false,
        },
    };
    screen.lower.contains(&needle.to_lowercase())
}

/// The shortest head of text that shows an item was on screen as a substring.
const MIN_PROOF: usize = 20;

/// The head of the item's text: a prompt's first 40 characters, an answer's first 8 words, a
/// call's `Name(` and the start of its first argument, a notice's first 40 characters.
fn head_of(item: &Item) -> Option<String> {
    let head: String = match item {
        Item::Typed { text, .. } => text.chars().take(40).collect(),
        Item::Part { words, .. } => words.iter().take(8).cloned().collect::<Vec<_>>().join(" "),
        // A call is drawn as `Name(arguments…)`.
        Item::ToolUse { values, name, .. } => format!(
            "{name}({}",
            values
                .first()
                .map_or(String::new(), |v| v.chars().take(30).collect())
        ),
        Item::Notice { summary, .. } => summary.chars().take(40).collect(),
        Item::Result { .. } | Item::Thinking { .. } => return None,
    };
    let head = collapse(&head).replace('`', "");
    (!head.is_empty()).then_some(head)
}

/// Whether the recording drew the item: a long head as a substring of the screen text, a short
/// one (`continue`, `yes` sit in any screen) only as a whole drawn row, without its marker glyph.
fn on_screen(item: &Item, screen: &Screen) -> bool {
    let Some(head) = head_of(item) else {
        return false;
    };
    if head.chars().count() >= MIN_PROOF {
        return screen.text.contains(&head);
    }
    screen.rows.contains(&head)
}

/// Items the screen never draws as a turn of their own (ADR 8, measured on the archive): the
/// two placeholder prompts of an interrupt (drawn as `⎿ Interrupted · What should Claude do
/// instead?`), `No response requested.` (in no recording) and the spend limit text, which is the
/// text of a tool turn's result row.
pub(super) fn never_drawn(item: &Item) -> bool {
    match item {
        Item::Typed { text, .. } => matches!(
            collapse(text).as_str(),
            "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
        ),
        // In no archive cast: 0 draws of `No response requested` over 716 casts.
        Item::Part { words, .. } => words.join(" ") == "no response requested",
        // No `SendMessage(` or `ListAgents` row in any of the 716 archive casts (ADR 8, L8).
        Item::ToolUse { name, .. } => matches!(name.as_str(), "SendMessage" | "ListAgents"),
        _ => false,
    }
}

fn describe(item: &Item) -> Option<String> {
    let (what, text) = match item {
        Item::Typed { text, .. } => ("prompt", text.clone()),
        Item::Part { words, .. } => ("answer", words.join(" ")),
        Item::ToolUse { name, values, .. } => (
            "call",
            format!("{name}({})", values.first().map_or("", String::as_str)),
        ),
        Item::Notice { summary, .. } => ("notice", summary.clone()),
        _ => return None,
    };
    let head: String = collapse(&text).chars().take(70).collect();
    Some(format!("missing: {what} {head}"))
}
