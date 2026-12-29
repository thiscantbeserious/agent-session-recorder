//! The `missing` rule of `--check` (ADR 8, decision 36, widened after the G9 diagnostics): every
//! prompt, answer part and call of the recording span must be in a turn or an unclassified gap.

use super::transcript::{collapse, Item};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What `missing` found and what it left out, per reason.
pub(super) struct Found {
    /// The printed lines with the transcript item each is about.
    pub lines: Vec<(String, usize)>,
    pub excluded: BTreeMap<&'static str, u64>,
    /// One line per excluded or unproven item, for the gate listing.
    pub listed: Vec<(String, usize)>,
    /// Pre-start items the screen does not prove were drawn: not in `lines`, counted on their own.
    pub unproven: u64,
    /// Items past the lower end of a clamped recording, counted on their own.
    pub after_unproven: u64,
}

/// What the check knows about the recording for the rule.
pub(super) struct Span<'a> {
    pub start_ms: i64,
    pub end: End,
    pub screen: &'a Screen,
}

/// The stamp lag past the upper end (`AFTER_END_FLOOR_S`, 600 s): a stamp is proven after the
/// recording only this far past it, a hold this far past it is impossible (PLAN TRUE END ONE STEP).
pub(super) const AFTER_END_FLOOR_MS: i64 = 600_000;

/// The recording end the check uses. `lower` is the end as far as it is known: the header end,
/// or on a clamped cast the latest held stamp carried to the last row. `upper` is the end it
/// cannot lie past: the header end, or on a clamped cast the time the file was last written,
/// `None` when unknown. `proven` is true when both are the one exact end (header or agr mark).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct End {
    pub lower: i64,
    pub upper: Option<i64>,
    pub proven: bool,
}

impl End {
    /// A stamp more than the floor past the upper end: after the recording, proven.
    pub(super) fn past_floor(&self, when: i64) -> bool {
        self.upper.is_some_and(|u| when > u + AFTER_END_FLOOR_MS)
    }

    /// Where a stamp lies: `None` inside the recording, `Some(true)` proven after it,
    /// `Some(false)` past one end but not proven after (the band up to the floor, and on an end
    /// contradiction the stretch between the upper and the lower end).
    pub(super) fn after(&self, when: i64) -> Option<bool> {
        let inside = when <= self.lower && self.upper.is_none_or(|u| when <= u);
        (!inside).then(|| when > self.lower && self.past_floor(when))
    }
}

/// The one recording end of the check (PLAN TRUE END). `end_ms` is the header start plus the
/// cast length. On a clamped cast that length lacks the removed silences, so the lower end is the
/// largest stamp of a held item plus the cast time from its holder to the last row (cast time
/// only loses time), never below `end_ms`, and the upper end is `file_end_ms`. A hold stamped
/// past the floor of the upper end is impossible and left out. `holds` gives per held item its
/// stamp and its holder's wall time, the last row is `last_ms`. Returns the end and the hold that
/// set it (its index in `holds`), `None` when `end_ms` stands.
pub(super) fn recording_end(
    end_ms: i64,
    clamped: bool,
    file_end_ms: Option<i64>,
    holds: &[(i64, i64)],
    last_ms: i64,
) -> (End, Option<usize>) {
    if !clamped {
        let end = End {
            lower: end_ms,
            upper: Some(end_ms),
            proven: true,
        };
        return (end, None);
    }
    let mut end = End {
        lower: end_ms,
        upper: file_end_ms,
        proven: false,
    };
    let best = holds
        .iter()
        .enumerate()
        .filter(|(_, &(stamp, _))| !end.past_floor(stamp))
        .map(|(i, &(stamp, drawn))| (stamp + (last_ms - drawn).max(0), i))
        .max();
    let by = match best {
        Some((b, i)) if b > end_ms => {
            end.lower = b;
            Some(i)
        }
        _ => None,
    };
    (end, by)
}

/// Every distinct row the cast drew, read once in the forms the rule searches.
pub(super) struct Screen {
    /// The rows the output does not hold, one per line, collapsed, without backticks: only these
    /// prove a pre-start item (ADR decision 59).
    text: String,
    /// Every row, lower case.
    lower: String,
    /// Each row of `text` whole, also without its leading marker glyph.
    rows: HashSet<String>,
}

impl Screen {
    /// `output` is the text of every turn and gap, a row equal to one of its lines is held.
    pub(super) fn new<'o>(screen: &str, output: impl Iterator<Item = &'o str>) -> Self {
        let plain = |l: &str| collapse(l).replace('`', "");
        let held: HashSet<String> = output
            .flat_map(str::lines)
            .map(|l| bare(&plain(l)).to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let all: Vec<String> = screen.lines().map(plain).collect();
        let unheld: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|row| !held.contains(bare(row)))
            .collect();
        let mut rows = HashSet::new();
        for row in &unheld {
            rows.insert(row.trim().to_string());
            rows.insert(bare(row).to_string());
        }
        Screen {
            lower: all.join("\n").to_lowercase(),
            text: unheld.join("\n"),
            rows,
        }
    }
}

/// A row without its leading marker glyph.
fn bare(row: &str) -> &str {
    row.trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim()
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
    /// Stamped past the lower end of a clamped recording, whose real end is unknown: counted on
    /// its own, against the finish line (PLAN TRUE END).
    AfterRecordingUnproven,
    /// From before the recording start and the screen does not prove it was drawn: not missing,
    /// counted as pre-start unproven.
    PreStartUnproven,
    /// From before the recording start, one of `n` items with the same drawn head: the head
    /// proves one of them missing, no single one is named (ADR decision 59). `first` is the one
    /// that carries the count.
    SharedHead { first: bool, n: usize },
}

impl Fate {
    /// The reason in the coverage dump.
    pub(super) fn coverage_reason(self) -> &'static str {
        match self {
            Fate::Missing { .. } => "missing",
            Fate::NeverDrawn => "never_drawn",
            Fate::GroupRun => "folded",
            Fate::AfterRecording => "after_recording",
            Fate::AfterRecordingUnproven => "after_recording_unproven",
            Fate::PreStartUnproven => "before_recording_unproven",
            Fate::SharedHead { .. } => "missing_one_of_shared_head",
        }
    }

    /// The check-line columns the item lands in, as `missing` below counts it, comma-joined.
    pub(super) fn columns(self) -> &'static str {
        match self {
            Fate::Missing { pre_start: false } => "missing",
            Fate::Missing { pre_start: true } | Fate::SharedHead { first: true, .. } => {
                "missing,missing-left-out/counted-proven-on-screen"
            }
            Fate::PreStartUnproven | Fate::SharedHead { first: false, .. } => "pre-start-unproven",
            Fate::AfterRecordingUnproven => "after-recording-unproven",
            Fate::NeverDrawn => "missing-left-out/never-drawn",
            Fate::GroupRun => "missing-left-out/group-run",
            Fate::AfterRecording => "missing-left-out/after-recording",
        }
    }
}

/// The fate of every item, `None` when a turn or an unclassified gap holds it (`covered`).
/// `folded` holds the calls of group runs. An item stamped after the recording is left out, one
/// from before it is missing only when the screen proves it was drawn (ADR 8, exclusions), and
/// a drawn head that `n` items share proves only one of them (ADR decision 59).
pub(super) fn fates(
    items: &[Item],
    covered: &HashSet<usize>,
    folded: &HashSet<usize>,
    span: &Span,
    ts_of: &dyn Fn(&Item) -> i64,
) -> Vec<Option<Fate>> {
    let mut out: Vec<Option<Fate>> = items
        .iter()
        .enumerate()
        .map(|(at, item)| fate(at, item, covered, folded, span, ts_of))
        .collect();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, item) in items.iter().enumerate() {
        if out[at] == Some(Fate::Missing { pre_start: true }) {
            let head = proof_head(item).unwrap_or_default();
            groups.entry(head).or_default().push(at);
        }
    }
    for group in groups.values().filter(|g| g.len() > 1) {
        for (i, &at) in group.iter().enumerate() {
            out[at] = Some(Fate::SharedHead {
                first: i == 0,
                n: group.len(),
            });
        }
    }
    out
}

fn fate(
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
    } else if let Some(proven) = span.end.after(when) {
        if proven {
            Fate::AfterRecording
        } else {
            Fate::AfterRecordingUnproven
        }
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
    pos: &dyn Fn(usize) -> String,
) -> Found {
    let mut found = Found {
        lines: Vec::new(),
        excluded: BTreeMap::new(),
        listed: Vec::new(),
        unproven: 0,
        after_unproven: 0,
    };
    for (at, (item, fate)) in items
        .iter()
        .zip(fates(items, covered, folded, span, ts_of))
        .enumerate()
    {
        let Some(line) = describe(item) else {
            continue;
        };
        let key = match fate {
            None => continue,
            Some(Fate::Missing { pre_start: false }) => {
                found.lines.push((format!("{line} {}", pos(at)), at));
                continue;
            }
            Some(Fate::Missing { pre_start: true }) => {
                found.lines.push((format!("{line} {}", pos(at)), at));
                "counted-proven-on-screen"
            }
            Some(Fate::SharedHead { first: true, n }) => {
                found
                    .lines
                    .push((format!("{line} (1 of {n} with this head) {}", pos(at)), at));
                "counted-proven-on-screen"
            }
            Some(Fate::PreStartUnproven | Fate::SharedHead { first: false, .. }) => {
                found.unproven += 1;
                found.listed.push((
                    format!("listed: pre-start-unproven: {}", &line["missing: ".len()..])
                        + &format!(" {}", pos(at)),
                    at,
                ));
                continue;
            }
            Some(Fate::AfterRecordingUnproven) => {
                found.after_unproven += 1;
                found.listed.push((
                    format!(
                        "listed: after-recording-unproven: {}",
                        &line["missing: ".len()..]
                    ) + &format!(" {}", pos(at)),
                    at,
                ));
                continue;
            }
            Some(Fate::NeverDrawn) => "never-drawn",
            Some(Fate::GroupRun) => "group-run",
            Some(Fate::AfterRecording) => "after-recording",
        };
        found.listed.push((
            format!(
                "listed: missing-left-out/{key}: {}",
                &line["missing: ".len()..]
            ) + &format!(" {}", pos(at)),
            at,
        ));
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

/// The most of an item the screen can show (ADR decision 59): a prompt's first line (the row
/// width comes with decision 58.1), a call's `Name(` and its whole first argument up to its first
/// line end, else the head of `head_of`.
fn proof_head(item: &Item) -> Option<String> {
    let first_line = |t: &str| t.lines().next().unwrap_or_default().to_string();
    let head = match item {
        Item::Typed { first, .. } => first.clone(),
        Item::ToolUse { values, name, .. } => format!(
            "{name}({}",
            values.first().map_or(String::new(), |v| first_line(v))
        ),
        other => return head_of(other),
    };
    let head = collapse(&head).replace('`', "");
    (!head.is_empty()).then_some(head)
}

/// Whether the recording drew the item: a long head as a substring of an unheld row, a short
/// one (`continue`, `yes` sit in any screen) only as a whole drawn row, without its marker glyph.
fn on_screen(item: &Item, screen: &Screen) -> bool {
    let Some(head) = proof_head(item) else {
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

pub(super) fn describe(item: &Item) -> Option<String> {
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
