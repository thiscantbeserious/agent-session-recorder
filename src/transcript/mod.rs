//! Turn traces from agent recordings.

mod agent;
mod block;
mod check_report;
pub mod claude;
mod entry;
mod ledger;
mod replay;
mod report;

pub use block::{Block, BlockKind, Parsed, Repeat, Row, RowAccount, ToolState};
pub use check_report::CheckReport;
pub use entry::{ms_from_secs, write_jsonl, Entry, GapReason, PlainGap, Role, TurnRole};
pub use ledger::{CallCount, CallKey, ChromeRule, Counts, DropLog, Finished, Ledger, Unshown};

pub use agent::{Agent, NextEvent, Page};
pub use report::Report;

use anyhow::{bail, Context, Result};
use std::path::Path;

/// The entries of a recording and the totals of the conversion.
pub struct Converted {
    pub entries: Vec<Entry>,
    pub report: Report,
    /// Lines for the caller to show, the library never prints.
    pub notes: Vec<String>,
    /// Wall clock of the recording start and end in milliseconds, from the header.
    pub wall_clock: Option<(i64, i64)>,
    /// Set when no entry is a turn: the entries are all gaps and the caller fails with this text
    /// after it has written them.
    pub no_turns: Option<String>,
    agent: &'static dyn Agent,
}

impl Converted {
    /// Match the turns against the session transcript of the agent that was recorded.
    pub fn check(&self, transcript: &str) -> Result<CheckReport, String> {
        let (start, end) = self
            .wall_clock
            .ok_or("the recording header has no timestamp, --check needs it")?;
        let screen = self.report.screen_texts.join("\n");
        let mut report = self.agent.check(
            &self.entries,
            transcript,
            start,
            end,
            &self.report.widths,
            &screen,
        )?;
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

/// Wall clock of the recording start and end, from the header.
fn wall_clock(file: &crate::AsciicastFile) -> Option<(i64, i64)> {
    let start = file.header.timestamp? * 1000;
    let duration = file.header.duration.unwrap_or_else(|| file.duration());
    Some((start, start + (duration * 1000.0) as i64))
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
        wall_clock: wall_clock(&file),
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
