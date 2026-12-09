//! `--check`: every emitted turn is matched against a Claude Code transcript (ADR 8).

use super::check_missing::{missing, Event};
use super::check_plan::plan;
use super::check_tool::{
    described, group_windows, kind_of, label_only, notices, parse_row, runs, single, special,
    under_fits, unverified, Kind, ToolRow,
};
use super::check_words::fits;
use super::transcript::{collapse, read, Item};
use crate::transcript::{CheckReport, Entry, GapReason, Role};
use std::collections::{HashMap, HashSet};

/// The rows of a drawn text are the transcript text, a row break stands for a space or for nothing
/// (a long token wrapped at the screen width loses its space on the way). A space inside a row
/// stays a difference.
fn wrap_equal(drawn: &str, transcript: &str) -> bool {
    if !drawn.contains('\n') {
        return false;
    }
    let transcript = collapse(transcript);
    let mut rest = transcript.as_str();
    let rows: Vec<String> = drawn
        .lines()
        .map(|l| collapse(&l.replace('`', "")))
        .filter(|l| !l.is_empty())
        .collect();
    for (i, row) in rows.iter().enumerate() {
        let Some(after) = rest.strip_prefix(row.as_str()) else {
            return false;
        };
        rest = after;
        // At a break the space of the transcript may be gone.
        if i + 1 < rows.len() {
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
    }
    rest.is_empty()
}

/// The text with every `[Image #N]` placeholder and all white space taken out.
fn without_images(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("[Image #") {
        out.push_str(&rest[..at]);
        match rest[at..].find(']') {
            Some(end) => rest = &rest[at + end + 1..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect()
}

/// How the screen starts a message from another session.
const TEAMMATE_HEAD: &str = "Another Claude session sent a message:";

fn gap_name(reason: GapReason) -> &'static str {
    match reason {
        GapReason::Collapsed => "collapsed",
        GapReason::Cut => "cut",
        GapReason::Unseen => "unseen",
        GapReason::Unclassified => "unclassified",
        GapReason::Redrawn => "redrawn",
    }
}

/// The transcript items an entry can match, with the items that pairing uses up.
struct Cand {
    at: usize,
    used: Vec<usize>,
}

enum Pick {
    Match(usize, Vec<usize>),
    Order,
    Duplicate,
    None,
}

struct Matcher<'a> {
    items: &'a [Item],
    runs: Vec<Vec<usize>>,
    results: HashMap<&'a str, i64>,
    start_ms: i64,
    end_ms: i64,
    cursor: usize,
    turn_paired: HashSet<usize>,
    /// The runs a group row was paired in, all their folded calls must end up in some row.
    group_runs: HashSet<usize>,
    /// First transcript position of the candidate each planned turn pairs with.
    planned_at: HashSet<usize>,
    gap_paired: HashSet<usize>,
    /// Calls a label-only row claimed.
    label_claimed: HashSet<usize>,
    /// The collapsed text of every unclassified gap that paired with a transcript item.
    gap_texts: HashMap<usize, Vec<(String, bool)>>,
    /// The calls rows other than group rows pair with, found before the group rows are placed.
    claimed: HashSet<usize>,
    /// Group rows whose age the pick could not tell from another window: the problem head, the
    /// redrawn flag, and the other-age windows that were free. Judged once every turn is paired.
    age_doubts: Vec<(String, bool, Vec<Vec<usize>>)>,
    /// While the claims are collected, group rows have no candidates.
    claiming: bool,
    resume_pending: bool,
    /// The transcript positions the last matched turn used, first and last.
    last_used: Option<(usize, usize)>,
    report: CheckReport,
}

fn ts_of(item: &Item) -> i64 {
    match item {
        Item::Typed { ts, .. }
        | Item::Part { ts, .. }
        | Item::ToolUse { ts, .. }
        | Item::Notice { ts, .. }
        | Item::Result { ts, .. } => *ts,
    }
}

impl<'a> Matcher<'a> {
    fn user_cands(&self, raw: &str) -> Vec<Cand> {
        let text = collapse(raw);
        // A paste is drawn as a placeholder for text the transcript holds in full.
        let any = text.starts_with("[Pasted text #");
        // The screen draws a code span without its backticks.
        let plain = |t: &str| t.replace('`', "");
        let text = plain(&text);
        // A raw teammate message is cut by the screen: its start up to the ellipsis.
        let first_row = collapse(raw.lines().next().unwrap_or_default()).replace('`', "");
        let cut = first_row
            .strip_suffix('…')
            .filter(|c| c.starts_with(TEAMMATE_HEAD) && c.len() >= 40)
            .map(str::trim_end);
        // The space around an image placeholder may differ on screen.
        let images = |t: &str| without_images(&plain(t));
        let imageless = images(&text);
        let hit = |item: &Item| matches!(item, Item::Typed { text: t, shown, .. } if any || plain(t) == text || plain(shown) == text || cut.is_some_and(|c| plain(t).starts_with(c)) || (text.contains("[Image #") && images(t) == imageless) || wrap_equal(raw, &plain(t)));
        (0..self.items.len())
            .filter(|&i| hit(&self.items[i]))
            .map(|at| Cand { at, used: vec![at] })
            .collect()
    }

    fn answer_cands(&self, text: &str) -> Vec<Cand> {
        let hit = |item: &Item| matches!(item, Item::Part { words: w, .. } if fits(text, w));
        (0..self.items.len())
            .filter(|&i| hit(&self.items[i]))
            .map(|at| Cand { at, used: vec![at] })
            .collect()
    }

    fn tool_cands(&self, text: &str) -> Vec<Cand> {
        let notices = notices(self.items, text);
        if !notices.is_empty() {
            return notices
                .into_iter()
                .map(|at| Cand { at, used: vec![at] })
                .collect();
        }
        let fixed = special(self.items, &self.runs, text);
        if !fixed.is_empty() {
            return fixed
                .into_iter()
                .map(|used| Cand { at: used[0], used })
                .collect();
        }
        let labelled = described(self.items, text);
        if !labelled.is_empty() {
            return labelled
                .into_iter()
                .map(|at| Cand { at, used: vec![at] })
                .collect();
        }
        match parse_row(text) {
            Some(ToolRow::Group(_)) if self.claiming => Vec::new(),
            // A call another row pairs with is drawn as that row, a group never holds it.
            Some(ToolRow::Group(group)) => self
                .runs
                .iter()
                .flat_map(|run| group_windows(self.items, run, &group))
                .filter(|window| under_fits(self.items, window, text))
                .filter(|used| !used.iter().any(|u| self.claimed.contains(u)))
                .map(|used| Cand { at: used[0], used })
                .collect(),
            Some(row) => single(self.items, &row)
                .into_iter()
                .map(|at| Cand { at, used: vec![at] })
                .collect(),
            None => Vec::new(),
        }
    }

    fn cands(&self, entry: &Entry) -> Vec<Cand> {
        let text = entry.text().unwrap_or_default();
        match entry.role() {
            Role::User => self.user_cands(text),
            Role::Assistant => self.answer_cands(text),
            Role::Tool => self.tool_cands(text),
            Role::Gap => {
                let mut all = self.user_cands(text);
                all.extend(self.answer_cands(text));
                all.extend(self.tool_cands(text));
                all
            }
        }
    }

    /// The planned candidate. A turn outside the plan is a duplicate when every candidate is
    /// taken by another turn, else out of order.
    fn pick(&self, cands: &[Cand], planned: Option<&Cand>) -> Pick {
        if let Some(c) = planned {
            return Pick::Match(c.at, c.used.clone());
        }
        if cands.is_empty() {
            return Pick::None;
        }
        if cands.iter().all(|c| self.planned_at.contains(&c.at)) {
            return Pick::Duplicate;
        }
        Pick::Order
    }

    /// Every candidate is history from before the recording, a copy of it drawn again by a later
    /// `/resume` is no duplicate.
    fn is_old(&self, cands: &[Cand]) -> bool {
        cands
            .iter()
            .all(|c| ts_of(&self.items[c.at]) < self.start_ms)
    }

    fn problem(&mut self, what: &str, entry: &Entry) {
        let head: String = entry.text().unwrap_or_default().chars().take(400).collect();
        let head = head.replace('\n', " ");
        self.report
            .problems
            .push(format!("{what}: {:?} {head}", entry.role()));
    }

    /// The free windows of the picked window's run, after the cursor, whose call is of the other
    /// age than the picked one.
    fn other_age_windows(&self, picked: &Pick, cands: &[Cand]) -> Vec<Vec<usize>> {
        let Pick::Match(at, used) = picked else {
            return Vec::new();
        };
        let old = |i: usize| ts_of(&self.items[i]) < self.start_ms;
        let run = self.runs.iter().find(|r| r.contains(&used[0]));
        cands
            .iter()
            .filter(|c| {
                c.at > self.cursor
                    && run.is_some_and(|r| r.contains(&c.at))
                    && !c
                        .used
                        .iter()
                        .any(|u| used.contains(u) || self.turn_paired.contains(u))
                    && old(c.at) != old(*at)
            })
            .map(|c| c.used.clone())
            .collect()
    }

    /// A doubt stays when one of its other-age windows was taken by no turn: only the age of the
    /// call tells which window the row is, so it is no pass. Judged at the end, the plan is a
    /// guess about first positions.
    fn judge_age_doubts(&mut self) {
        for (head, redrawn, windows) in std::mem::take(&mut self.age_doubts) {
            if windows
                .iter()
                .any(|w| !w.iter().any(|u| self.turn_paired.contains(u)))
            {
                if redrawn {
                    self.report.wrong_flags += 1;
                } else {
                    self.report.missing_flags += 1;
                }
                self.report.problems.push(format!(
                    "ambiguous flag, an old and a new window fit: {head}"
                ));
            }
        }
    }

    fn flag(&mut self, entry: &Entry, at: usize) {
        let old = ts_of(&self.items[at]) < self.start_ms;
        if entry.is_redrawn() {
            self.report.redrawn_matched += 1;
        }
        match (entry.is_redrawn(), old) {
            (true, false) => {
                self.report.wrong_flags += 1;
                self.problem("wrong flag", entry);
            }
            (false, true) => {
                self.report.missing_flags += 1;
                self.problem("missing flag", entry);
            }
            _ => {}
        }
    }

    /// A tool turn still running although the transcript holds its result before the end.
    fn stale(&mut self, entry: &Entry, used: &[usize], cut_follows: bool) {
        let done = |i: &usize| matches!(&self.items[*i], Item::ToolUse { id, .. } if self.results.get(id.as_str()).is_some_and(|ts| *ts < self.end_ms));
        if entry.is_running() && !cut_follows && used.iter().any(done) {
            self.report.stale_running += 1;
            self.problem("stale running", entry);
        }
    }

    /// A running row that is a label only (decision 51): unverified when an unclaimed `Bash` call
    /// lies between the neighbouring matched turns, it then claims that call. When every call
    /// there is claimed the row repeats one, else nothing in the window can be it.
    fn label_only_row(&mut self, entry: &Entry, next_at: usize) {
        let window = self.cursor..next_at.max(self.cursor);
        let bash: Vec<usize> = window
            .filter(|&i| matches!(&self.items[i], Item::ToolUse { name, .. } if name == "Bash"))
            .collect();
        let free = bash.iter().copied().find(|i| {
            !self.turn_paired.contains(i)
                && !self.planned_at.contains(i)
                && !self.label_claimed.contains(i)
                && !self.claimed.contains(i)
        });
        match free {
            Some(i) => {
                self.label_claimed.insert(i);
                self.report.unverified += 1;
            }
            None if !bash.is_empty() => {
                self.report.duplicates += 1;
                self.problem("duplicate", entry);
            }
            None => {
                self.report.wrong += 1;
                self.problem("no match", entry);
            }
        }
    }

    fn turn(&mut self, entry: &Entry, planned: Option<&Cand>, cut_follows: bool, next_at: usize) {
        let text = entry.text().unwrap_or_default();
        let cands = self.cands(entry);
        self.last_used = None;
        if entry.role() == Role::User
            && cands.is_empty()
            && text.trim_start().starts_with("/resume")
        {
            self.resume_pending = true;
            return;
        }
        if cands.is_empty() && entry.is_running() && label_only(text) {
            return self.label_only_row(entry, next_at);
        }
        let mut picked = self.pick(&cands, planned);
        let mut other_ages: Vec<Vec<usize>> = Vec::new();
        // A group row is only a count, so any window of that size fits. The screen shows calls in
        // order: the row takes the first free window after the last matched position, not later
        // than the planned one, which is chosen by first positions alone. The pick never looks at
        // the redrawn flag, the flag is what the check verifies afterwards.
        if let Pick::Match(at, used) = &picked {
            if matches!(parse_row(text), Some(ToolRow::Group(_))) {
                let free_of = |c: &&Cand| !c.used.iter().any(|u| self.turn_paired.contains(u));
                let free = cands
                    .iter()
                    .filter(|c| c.at > self.cursor && c.at <= *at)
                    .filter(free_of)
                    .min_by_key(|c| c.at);
                let overlaps = used.iter().any(|u| self.turn_paired.contains(u));
                if let Some(c) = free {
                    picked = Pick::Match(c.at, c.used.clone());
                } else if overlaps {
                    // Nothing earlier is free: a later free window of the same run, as before.
                    let run = self.runs.iter().find(|r| r.contains(&used[0]));
                    let later = cands
                        .iter()
                        .filter(|c| c.at >= self.cursor && run.is_some_and(|r| r.contains(&c.at)))
                        .find(|c| !c.used.iter().any(|u| self.turn_paired.contains(u)));
                    if let Some(c) = later {
                        picked = Pick::Match(c.at, c.used.clone());
                    }
                }
                other_ages = self.other_age_windows(&picked, &cands);
            }
        }
        match picked {
            Pick::Match(_, used) if used.iter().any(|u| self.turn_paired.contains(u)) => {
                // Two group rows cannot be the same calls.
                self.report.duplicates += 1;
                self.problem("duplicate", entry);
            }
            Pick::Match(at, used) => {
                self.gaps_before(entry, &used);
                let flags = (self.report.wrong_flags, self.report.missing_flags);
                self.flag(entry, at);
                if !other_ages.is_empty()
                    && flags == (self.report.wrong_flags, self.report.missing_flags)
                {
                    let head: String = entry
                        .text()
                        .unwrap_or_default()
                        .chars()
                        .take(70)
                        .collect::<String>()
                        .replace('\n', " ");
                    let head = format!("{:?} {head}", entry.role());
                    self.age_doubts.push((head, entry.is_redrawn(), other_ages));
                }
                self.stale(entry, &used, cut_follows);
                if std::mem::take(&mut self.resume_pending) && !entry.is_redrawn() {
                    self.report.wrong += 1;
                    self.problem("resume not followed by a redrawn turn", entry);
                }
                self.cursor = at;
                self.last_used = used
                    .iter()
                    .min()
                    .zip(used.iter().max())
                    .map(|(a, b)| (*a, *b));
                if matches!(parse_row(text), Some(ToolRow::Group(_))) {
                    self.group_runs
                        .extend(self.runs.iter().position(|r| r.contains(&at)));
                }
                self.turn_paired.extend(used);
            }
            // A redrawn turn is the history drawn again by a later /resume, its twin was matched.
            Pick::Duplicate if entry.is_redrawn() && self.is_old(&cands) => {}
            Pick::Duplicate => {
                self.report.duplicates += 1;
                self.problem("duplicate", entry);
            }
            Pick::Order => {
                self.report.wrong += 1;
                self.problem("order", entry);
            }
            Pick::None
                if entry.role() == Role::Tool
                    && unverified(self.items, text, &(self.cursor..next_at)) =>
            {
                self.report.unverified += 1;
            }
            Pick::None => {
                self.report.wrong += 1;
                self.problem("no match", entry);
            }
        }
    }

    /// The gaps that paired with the items of a turn, drawn before it: an earlier version of an
    /// assistant or tool turn (decision 52) or a queue preview equal to a user turn (decision 54)
    /// is counted on its own, any other is a duplicate.
    fn gaps_before(&mut self, entry: &Entry, used: &[usize]) {
        let texts: Vec<(String, bool)> = used
            .iter()
            .filter_map(|u| self.gap_texts.get(u))
            .flatten()
            .cloned()
            .collect();
        if texts.is_empty() {
            return;
        }
        let turn = collapse(entry.text().unwrap_or_default());
        let earlier = |(g, _): &(String, bool)| {
            g.len() < turn.len() && turn.starts_with(g.as_str()) && turn[g.len()..].starts_with(' ')
        };
        match entry.role() {
            Role::Assistant | Role::Tool if texts.iter().all(earlier) => {
                self.report.earlier_version_gaps += texts.len() as u64;
            }
            // Only a gap the converter marked as a queue preview, with the text of the turn.
            Role::User if texts.iter().all(|(g, preview)| *preview && *g == turn) => {
                self.report.queued_preview_gaps += texts.len() as u64;
            }
            _ => {
                self.report.duplicates += 1;
                self.problem("duplicate of a gap", entry);
            }
        }
    }

    /// An unclassified gap only takes part in the duplicate check, never in the order.
    fn gap(&mut self, entry: &Entry) {
        let cands = self.cands(entry);
        let Some(c) = cands.iter().find(|c| c.at >= self.cursor).or(cands.first()) else {
            return;
        };
        if c.used.iter().any(|u| self.turn_paired.contains(u)) {
            self.report.duplicates += 1;
            self.problem("gap duplicates a turn", entry);
        } else {
            self.gap_paired.extend(c.used.iter().copied());
            for u in &c.used {
                self.gap_texts.entry(*u).or_default().push((
                    collapse(entry.text().unwrap_or_default()),
                    entry.is_queue_preview(),
                ));
            }
        }
    }

    /// A run drawn as group rows must be drawn whole: a call that is folded into a group and in no
    /// row is a turn the screen never showed, or a row that counted too few calls.
    fn uncovered_runs(&mut self) {
        let mut runs: Vec<usize> = self.group_runs.iter().copied().collect();
        runs.sort_unstable();
        for r in runs {
            let left: Vec<String> = self.runs[r]
                .iter()
                .filter(|i| kind_of(&self.items[**i]) != Kind::Own && !self.turn_paired.contains(i))
                .filter_map(|i| match &self.items[*i] {
                    Item::ToolUse { name, values, .. } => {
                        let first: String = values
                            .first()
                            .map_or("", String::as_str)
                            .chars()
                            .take(40)
                            .collect();
                        Some(format!("{name}({first})"))
                    }
                    _ => None,
                })
                .collect();
            if !left.is_empty() {
                self.report.wrong += 1;
                self.report.problems.push(format!(
                    "group rows leave calls of their run uncovered: {}",
                    left.join(", ")
                ));
            }
        }
    }

    fn missing(&mut self, events: &[Event]) {
        let mut folded: HashSet<usize> = self
            .group_runs
            .iter()
            .flat_map(|r| self.runs[*r].iter().copied())
            .collect();
        // Messages stamped after the recording ended belong to a later or another session.
        folded.extend((0..self.items.len()).filter(|&i| ts_of(&self.items[i]) > self.end_ms));
        let lines = missing(self.items, events, &self.turn_paired, &folded);
        self.report.missing += lines.len() as u64;
        self.report.problems.extend(lines);
    }

    fn totals(&mut self) {
        let mut total = [0u64; 3];
        let mut matched = [0u64; 3];
        for (i, item) in self.items.iter().enumerate() {
            let kind = match item {
                Item::Typed { .. } => 0,
                Item::Part { .. } => 1,
                Item::ToolUse { .. } | Item::Notice { .. } => 2,
                Item::Result { .. } => continue,
            };
            total[kind] += 1;
            matched[kind] += u64::from(self.turn_paired.contains(&i));
        }
        self.report.prompts = (matched[0], total[0]);
        self.report.answers = (matched[1], total[1]);
        self.report.tools = (matched[2], total[2]);
    }
}

/// Match `entries` against the Claude Code transcript `jsonl`. `start_ms` and `end_ms` are the
/// wall clock of the recording, from its header.
pub fn check_against(
    entries: &[Entry],
    jsonl: &str,
    start_ms: i64,
    end_ms: i64,
) -> Result<CheckReport, String> {
    let items = read(jsonl);
    if items.is_empty() {
        return Err("the transcript holds no messages".to_string());
    }
    let results = items
        .iter()
        .filter_map(|i| {
            if let Item::Result { id, ts, .. } = i {
                Some((id.as_str(), *ts))
            } else {
                None
            }
        })
        .collect();
    let mut m = Matcher {
        runs: runs(&items),
        items: &items,
        results,
        start_ms,
        end_ms,
        cursor: 0,
        turn_paired: HashSet::new(),
        group_runs: HashSet::new(),
        planned_at: HashSet::new(),
        gap_paired: HashSet::new(),
        label_claimed: HashSet::new(),
        gap_texts: HashMap::new(),
        claimed: HashSet::new(),
        age_doubts: Vec::new(),
        claiming: true,
        resume_pending: false,
        last_used: None,
        report: CheckReport::default(),
    };
    let is_turn = |e: &&Entry| !(e.role() == Role::Gap && e.reason().is_some());
    // First the rows that are no group: the calls they pair with are not the group rows' to take.
    let singles: Vec<Vec<Cand>> = entries
        .iter()
        .filter(is_turn)
        .filter(|e| e.role() == Role::Tool)
        .map(|e| m.cands(e))
        .collect();
    let single_at: Vec<Vec<usize>> = singles
        .iter()
        .map(|cs| cs.iter().map(|c| c.at).collect())
        .collect();
    for (k, pick) in plan(&single_at, items.len()).into_iter().enumerate() {
        if let Some(j) = pick {
            m.claimed.extend(singles[k][j].used.iter().copied());
        }
    }
    m.claiming = false;
    let all: Vec<Vec<Cand>> = entries.iter().filter(is_turn).map(|e| m.cands(e)).collect();
    let positions: Vec<Vec<usize>> = all
        .iter()
        .map(|cs| cs.iter().map(|c| c.at).collect())
        .collect();
    let chosen = plan(&positions, items.len());
    let plan_of = |k: usize| chosen[k].map(|j| &all[k][j]);
    m.planned_at = (0..all.len()).filter_map(plan_of).map(|c| c.at).collect();
    let mut k = 0;
    let mut events = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let cut_follows = entries
            .get(at + 1)
            .is_some_and(|e| e.role() == Role::Gap && e.reason() == Some(GapReason::Cut));
        match (entry.role(), entry.reason()) {
            (Role::Gap, Some(reason)) => {
                *m.report.gaps.entry(gap_name(reason)).or_default() += 1;
                if reason == GapReason::Unclassified {
                    m.gap(entry);
                }
                events.push(Event::Break);
            }
            _ => {
                // The next planned turn bounds the positions a cut row may be unverified against.
                let next_at = (k + 1..all.len())
                    .find_map(plan_of)
                    .map_or(items.len(), |c| c.at);
                m.turn(entry, plan_of(k), cut_follows, next_at);
                events.push(
                    m.last_used
                        .map_or(Event::Break, |(a, b)| Event::Matched(a, b)),
                );
                k += 1;
            }
        }
    }
    m.uncovered_runs();
    m.judge_age_doubts();
    m.missing(&events);
    m.report.wrong += u64::from(m.resume_pending);
    m.totals();
    Ok(m.report)
}
