//! Turn traces from agent recordings.

mod agent;
mod block;
mod check_report;
pub mod claude;
mod entry;
mod ledger;
mod replay;
mod report;
mod same_row;

pub use block::{Block, BlockKind, Parsed, Repeat, Row, RowAccount, ToolState};
pub use check_report::{CheckReport, LineIds};
pub use entry::{ms_from_secs, write_jsonl, Entry, GapReason, PlainGap, Role, TurnRole};
pub use ledger::{
    CallCount, CallKey, ChromeRule, Counts, DropLog, Finished, Ledger, RcLog, ScrollbackDrop,
    Unshown,
};

pub use agent::{Agent, NextEvent, Page};
pub use report::{RcRecord, Report};
pub use same_row::{same_row, RowAt};

use anyhow::{bail, Context, Result};
use std::path::Path;

/// The entries of a recording and the totals of the conversion.
pub struct Converted {
    pub entries: Vec<Entry>,
    pub report: Report,
    /// Lines for the caller to show, the library never prints.
    pub notes: Vec<String>,
    /// Wall clock of the recording, from the header, `None` without a start time.
    pub clock: Option<Clock>,
    /// Set when no entry is a turn: the entries are all gaps and the caller fails with this text
    /// after it has written them.
    pub no_turns: Option<String>,
    agent: &'static dyn Agent,
}

impl Converted {
    /// Match the turns against the session transcript of the agent that was recorded.
    pub fn check(&self, transcript: &str) -> Result<CheckReport, String> {
        let clock = self
            .clock
            .ok_or("the recording header has no timestamp, --check needs it")?;
        let screen = self.report.screen_texts.join("\n");
        let mut report = self.agent.check(
            &self.entries,
            transcript,
            &clock,
            &self.report.widths,
            &screen,
        )?;
        // Scroll-back redraws left the output (decision 63): counted and listed, no failure.
        report.scrollback_redraw = self.report.scrollback_redraw.len() as u64;
        for d in &self.report.scrollback_redraw {
            let head: String = d.text.chars().take(70).collect();
            report.listed.push(format!(
                "listed: scrollback-redraw: {head} holder seq {} [seq {}, time {:.3}]",
                d.holder_seq,
                d.seq,
                d.time_ms as f64 / 1000.0
            ));
        }
        report.erased_unsettled = self.report.erased_unsettled;
        report.overwritten_vanished = self.report.overwritten_vanished;
        Ok(report)
    }
}

/// `2.1.322` as numbers, `None` when it is not three of them.
fn version_numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|p| p.parse::<u64>().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

fn newer_than_tested(version: &str, tested: &str) -> bool {
    matches!((version_numbers(version), version_numbers(tested)), (Some(v), Some(t)) if v > t)
}

/// The agents `agr transcript` knows.
static AGENTS: [&dyn Agent; 1] = [&claude::Claude];

/// The agent that recorded `command`, by its first word.
fn agent_for(command: &str) -> Option<&'static dyn Agent> {
    let program = command.split_whitespace().next()?;
    let name = Path::new(program).file_name()?.to_str()?;
    AGENTS.iter().copied().find(|a| a.program() == name)
}

/// The notes for the caller: a banner newer than the newest tested version.
fn version_notes(report: &Report, agent: &dyn Agent) -> Vec<String> {
    let tested = agent.newest_tested();
    match report.version.as_deref() {
        Some(v) if newer_than_tested(v, tested) => vec![format!(
            "{} v{v} is newer than v{tested}, the newest tested, output is best effort",
            agent.name()
        )],
        _ => Vec::new(),
    }
}

/// The wall clock of a recording for `--check`: start and end in milliseconds, from the header,
/// and whether the cast is clamped (silence removed), so its end lies before the real one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Clock {
    pub start_ms: i64,
    pub end_ms: i64,
    pub clamped: bool,
    /// `end_ms` is the original length from agr's `agr_idle_removed` mark, so it is proven.
    pub mark: bool,
    /// When the cast file was last written, the upper end of a clamped cast.
    pub file_end_ms: Option<i64>,
}

/// The cast is clamped (silence removed, PLAN TRUE END): its limit is the header
/// `idle_time_limit`, else its largest interval, and at least two intervals equal a limit of at
/// most 10 s. Feature casts carry no mark of the removal, the intervals are the evidence.
pub fn is_clamped(file: &crate::AsciicastFile) -> bool {
    let limit = file
        .header
        .idle_time_limit
        .unwrap_or_else(|| file.events.iter().map(|e| e.time).fold(0.0, f64::max));
    let at_limit = file
        .events
        .iter()
        .filter(|e| (e.time - limit).abs() < 1e-9)
        .count();
    limit > 0.0 && limit <= 10.0 && at_limit >= 2
}

/// Wall clock of the recording start and end, from the header, with the time the file was last
/// written (`file_end_ms`, read by the caller). agr's `agr_idle_removed` mark gives the seconds
/// cut from the cast, so the original length is a proven end, unless a repair left its pairs
/// unsure (`agr_idle_removed_repaired_at`).
pub fn wall_clock(file: &crate::AsciicastFile, file_end_ms: Option<i64>) -> Option<Clock> {
    let start = file.header.timestamp? * 1000;
    let duration = file.header.duration.unwrap_or_else(|| file.duration());
    let removed = idle_removed(file);
    Some(Clock {
        start_ms: start,
        end_ms: start + ((duration + removed.unwrap_or(0.0)) * 1000.0) as i64,
        clamped: removed.is_none() && is_clamped(file),
        mark: removed.is_some(),
        file_end_ms,
    })
}

/// The seconds agr's mark says it cut, `None` without a whole, unrepaired mark.
fn idle_removed(file: &crate::AsciicastFile) -> Option<f64> {
    let extra = &file.header.extra;
    if extra.contains_key("agr_idle_removed_repaired_at") {
        return None;
    }
    extra
        .get("agr_idle_removed")?
        .as_array()?
        .iter()
        .map(|pair| pair.as_array()?.get(1)?.as_f64())
        .sum()
}

/// When the file was last written, in milliseconds since the epoch: the cast cannot end later.
fn file_end_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

pub fn convert_report(path: &Path) -> Result<Converted> {
    let file = crate::AsciicastFile::parse(path).with_context(|| path.display().to_string())?;
    let command = file.header.command.clone().unwrap_or_default();
    let Some(agent) = agent_for(&command) else {
        let names: Vec<&str> = AGENTS.iter().map(|a| a.name()).collect();
        bail!(
            "agr transcript supports {} recordings only, {} recorded '{command}'",
            names.join(", "),
            path.display()
        );
    };
    let (entries, report) = replay::run(&file, agent).map_err(anyhow::Error::msg)?;
    let no_turns = entries
        .iter()
        .all(|e| e.role() == Role::Gap)
        .then(|| format!("no {} turns found in {}", agent.name(), path.display()));
    let notes = version_notes(&report, agent);
    Ok(Converted {
        entries,
        report,
        notes,
        clock: wall_clock(&file, file_end_ms(path)),
        no_turns,
        agent,
    })
}

pub fn convert(path: &Path) -> Result<Vec<Entry>> {
    let converted = convert_report(path)?;
    match converted.no_turns {
        Some(message) => bail!(message),
        None => Ok(converted.entries),
    }
}

/// `Running 1 shell command · 2s…` and `Running 1 shell command…` are the same label: the text
/// without a trailing `…` and without a running counter ` · 6s`, ` · 1m 4s`.
pub(crate) fn label_of(text: &str) -> &str {
    let text = text.trim_end().trim_end_matches('…');
    match text.rsplit_once(" · ") {
        Some((head, tail)) if is_counter(tail) => head,
        _ => text,
    }
}

/// ` · 6s`, `1m 4s`: digits with h, m or s, space-joined.
pub(crate) fn is_counter(tail: &str) -> bool {
    tail.split(' ').all(|part| {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && part.len() == digits.len() + 1
    })
}

/// The words of a text joined by one space: `split_whitespace` and `join(" ")` in one pass, with
/// a byte loop for ASCII text (the same whitespace set as `char::is_whitespace` there).
pub(crate) fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    if text.is_ascii() {
        for word in text
            .split([' ', '\t', '\n', '\x0b', '\x0c', '\r'])
            .filter(|w| !w.is_empty())
        {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        return out;
    }
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}
