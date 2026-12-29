//! `--check`: every emitted turn is matched against a Claude Code transcript (ADR 8).

use super::check_missing::{describe, fates, missing, recording_end, End, Fate, Screen, Span};
use super::check_plan::plan;
use super::check_repeat::{repeats, Repeat};
use super::check_tool::{
    described, group_windows, kind_of, label_only, notices, parse_row_in, runs, single, special,
    under_fits, under_has_text, unverified, Kind, ToolRow,
};
use super::check_words::{holds_whole, is_answer_run, is_run, Drawn};
use super::transcript::{collapse, read_with_sessions, words, Item};
use crate::transcript::{CheckReport, Entry, GapReason, LineIds, Role};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The rows of a drawn text are the transcript text, a row break stands for a space or for nothing
/// (a long token wrapped at the screen width loses its space on the way). A space inside a row
/// stays a difference.
fn wrap_equal_rows(rows: &[String], transcript: &str) -> bool {
    let transcript = collapse(transcript);
    let mut rest = transcript.as_str();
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

/// The rows of a drawn text for `wrap_equal_rows`, `None` when it was drawn on one row.
fn wrap_rows(drawn: &str) -> Option<Vec<String>> {
    drawn.contains('\n').then(|| {
        drawn
            .lines()
            .map(|l| collapse(&l.replace('`', "")))
            .filter(|l| !l.is_empty())
            .collect()
    })
}

/// The text without its `[Image #N]` placeholders, white space collapsed.
fn strip_images(text: &str) -> String {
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
    collapse(&out)
}

/// How many `[Image #N]` placeholders the text names.
fn image_count(text: &str) -> usize {
    text.matches("[Image #").count()
}

/// The gap holds the start of the user turn right after it, at a word boundary: a prompt that
/// grew left its old text behind (decision 52 for prompts). Position decides, text alone does not.
fn is_old_prompt_text(gap: &Entry, next: Option<&Entry>) -> bool {
    let Some(next) = next.filter(|e| e.role() == Role::User && e.reason().is_none()) else {
        return false;
    };
    let old = collapse(gap.text().unwrap_or_default());
    let new = collapse(next.text().unwrap_or_default());
    !old.is_empty()
        && old.len() < new.len()
        && new.starts_with(&old)
        && new[old.len()..].starts_with(' ')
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
    /// Per item, when its session started (PLAN P1d), `None` without a session id.
    session_start: &'a [Option<i64>],
    /// The items a candidate was refused for, a row drawn before their session started (PLAN P1d
    /// part 2): each counts once, however many passes refused it.
    refused: RefCell<BTreeSet<usize>>,
    runs: Vec<Vec<usize>>,
    results: HashMap<&'a str, i64>,
    start_ms: i64,
    end_ms: i64,
    /// The cast is clamped: `end_ms` lies before the real end (PLAN TRUE END).
    clamped: bool,
    /// `end_ms` is the original length from agr's mark.
    mark: bool,
    /// When the cast file was last written, the upper end of a clamped cast.
    file_end_ms: Option<i64>,
    /// Wall time of the last output row, header start plus its cast time.
    last_ms: i64,
    /// Running rows whose call's results may lie past the recording end, with the earliest
    /// result: judged against the recording end once every turn is paired.
    late_running: Vec<(Entry, i64)>,
    cursor: usize,
    turn_paired: HashSet<usize>,
    /// The runs a group row was paired in, all their folded calls must end up in some row.
    group_runs: HashSet<usize>,
    /// First transcript position of the candidate each planned turn pairs with.
    planned_at: HashSet<usize>,
    gap_paired: HashSet<usize>,
    /// Where the open `/resume` entry stands, for the line the run end gives it.
    resume_at: String,
    /// The output seq and time (ms) of the turn or gap each paired item went to, for the position
    /// every problem, missing and coverage line carries.
    placed: BTreeMap<usize, (u64, u64)>,
    /// The window block of the entry each paired item went to (R.10.1), no pairing rule reads it yet.
    placed_block: HashMap<usize, u64>,
    /// Calls a label-only row claimed.
    label_claimed: HashSet<usize>,
    /// The repeats of a continued session, by the earlier copy.
    repeats: HashMap<usize, Repeat>,
    /// The collapsed text of every unclassified gap that paired with a transcript item.
    gap_texts: HashMap<usize, Vec<GapText>>,
    /// Gap entries seen so far, the next number is the id of the next gap.
    gaps_seen: usize,
    /// Terminal widths of the recording, to find words the terminal broke.
    widths: &'a [usize],
    /// Every distinct row the recording drew.
    screen: Screen,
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

/// Where an entry stands in the output.
/// The printed line of a problem about `entry`.
fn problem_text(what: &str, entry: &Entry) -> String {
    let head: String = entry.text().unwrap_or_default().chars().take(400).collect();
    let head = head.replace('\n', " ");
    format!("{what}: {:?} {head} {}", entry.role(), at_entry(entry))
}

/// Where a line about `entry` comes from: its output entry and window block.
fn ids_of(entry: &Entry) -> LineIds {
    LineIds {
        entry: Some(entry.seq()),
        block: entry.block(),
        ..LineIds::default()
    }
}

fn at_entry(entry: &Entry) -> String {
    format!("[seq {}, {}]", entry.seq(), secs(entry.time_ms() as i64))
}

/// Milliseconds as `time N.NNN`, the form of the position in every problem line.
fn secs(ms: i64) -> String {
    format!("time {:.3}", ms as f64 / 1000.0)
}

fn ts_of(item: &Item) -> i64 {
    match item {
        Item::Typed { ts, .. }
        | Item::Part { ts, .. }
        | Item::Thinking { ts, .. }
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
        // The screen draws a code span without its backticks and bold text without its `**` pairs.
        let plain = |t: &str| {
            let t = t.replace('`', "");
            if t.matches("**").count().is_multiple_of(2) {
                t.replace("**", "")
            } else {
                t
            }
        };
        let text = plain(&text);
        // A raw teammate message is cut by the screen: its start up to the ellipsis.
        let first_row = collapse(raw.lines().next().unwrap_or_default()).replace('`', "");
        let cut = first_row
            .strip_suffix('…')
            .filter(|c| c.starts_with(TEAMMATE_HEAD) && c.len() >= 40)
            .map(str::trim_end);
        // The rows after the ellipsis of a cut teammate message are text of the message.
        let rest: String = raw
            .lines()
            .skip(1)
            .flat_map(str::split_whitespace)
            .collect::<String>()
            .replace('`', "");
        let placeholders = image_count(&text);
        let imageless = strip_images(&text);
        let rows = wrap_rows(raw);
        // ponytail: per-item forms are built per call, cache them on the Matcher if this is hot again.
        let hit = |item: &Item| match item {
            Item::Typed {
                text: t,
                shown,
                images,
                ..
            } => {
                if any {
                    return true;
                }
                let t_plain = plain(t);
                t_plain == text
                    || plain(shown) == text
                    || cut.is_some_and(|c| {
                        t_plain.starts_with(c)
                            && t_plain.split_whitespace().collect::<String>().contains(&rest)
                    })
                    // Each placeholder is an image block of the message, the rest is its text.
                    || (placeholders > 0 && *images == placeholders && strip_images(&t_plain) == imageless)
                    || rows.as_ref().is_some_and(|r| wrap_equal_rows(r, &t_plain))
            }
            _ => false,
        };
        (0..self.items.len())
            .filter(|&i| hit(&self.items[i]))
            .map(|at| Cand { at, used: vec![at] })
            .collect()
    }

    /// The same text typed twice, once before the recording and once in it: a redrawn turn is the
    /// old copy, a live turn the new one. Only when both exist, else the one there is.
    fn by_age(&self, cands: Vec<Cand>, redrawn: bool) -> Vec<Cand> {
        let is_old = |c: &Cand| ts_of(&self.items[c.at]) < self.start_ms;
        if cands.iter().any(|c| is_old(c) == redrawn) {
            cands.into_iter().filter(|c| is_old(c) == redrawn).collect()
        } else {
            cands
        }
    }

    fn answer_cands(&self, text: &str) -> Vec<Cand> {
        let drawn = Drawn::new(text, self.widths);
        let hit = |item: &Item| matches!(item, Item::Part { words: w, .. } if drawn.fits(w));
        let parts: Vec<Cand> = (0..self.items.len())
            .filter(|&i| hit(&self.items[i]))
            .map(|at| Cand { at, used: vec![at] })
            .collect();
        // Drawn thinking looks like an answer: no text part holds it, a thinking block may.
        if parts.is_empty() {
            self.thinking_cands(text, is_answer_run)
        } else {
            parts
        }
    }

    fn thinking_cands(&self, text: &str, is_run: fn(&str, &[String]) -> bool) -> Vec<Cand> {
        let hit = |item: &Item| matches!(item, Item::Thinking { words: w, .. } if is_run(text, w));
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
        match parse_row_in(self.items, text) {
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

    /// The candidates of an entry, without those it was drawn too early for. The age rule of a
    /// user turn picks among what is left.
    fn cands(&self, entry: &Entry) -> Vec<Cand> {
        let cands = self.in_session(entry, self.cands_any(entry));
        if entry.role() == Role::User {
            self.by_age(cands, entry.is_redrawn())
        } else {
            cands
        }
    }

    /// A row drawn before the session of an item started cannot show that item (PLAN P1d): a
    /// candidate goes when any item it uses belongs to such a session, a group window whole.
    fn in_session(&self, entry: &Entry, cands: Vec<Cand>) -> Vec<Cand> {
        let drawn = self.start_ms + entry.time_ms() as i64;
        cands
            .into_iter()
            .filter(|c| {
                let early: Vec<usize> = c
                    .used
                    .iter()
                    .copied()
                    .filter(|&u| self.session_start[u].is_some_and(|s| s > drawn))
                    .collect();
                self.refused.borrow_mut().extend(&early);
                early.is_empty()
            })
            .collect()
    }

    fn cands_any(&self, entry: &Entry) -> Vec<Cand> {
        let text = entry.text().unwrap_or_default();
        match entry.role() {
            Role::User => self.user_cands(text),
            Role::Assistant => self.answer_cands(text),
            Role::Tool => self.tool_cands(text),
            Role::Thinking => self.thinking_cands(text, is_run),
            Role::Gap => {
                let mut all = self.user_cands(text);
                // A group head with no row under it, or a corner whose payload is blank, draws
                // no call of any window: `under_fits` would let it take the first free window of
                // the same count at any distance, a hold by count alone against decision 48. It
                // draws no answer either, the in-order answer fit would take any answer that has
                // its words apart. User and queue-preview candidates keep their turn.
                if !matches!(parse_row_in(self.items, text), Some(ToolRow::Group(_)))
                    || under_has_text(text)
                {
                    all.extend(self.answer_cands(text));
                    all.extend(self.tool_cands(text));
                }
                all
            }
        }
    }

    /// A typed message lies between the last matched item and `at`: the block is of another prompt.
    /// A prompt queued while the agent worked does not count, the turn absorbed it later.
    fn crosses_prompt(&self, at: usize) -> bool {
        self.items.get(self.cursor + 1..at).is_some_and(|between| {
            between
                .iter()
                .any(|i| matches!(i, Item::Typed { queued: false, .. }))
        })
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

    /// The only writers of `report.problems` and `report.listed`: the line and where it comes
    /// from go in together, so the ids of one line can never shift onto another.
    fn push_problem(&mut self, text: String, ids: LineIds) {
        self.report.problems.push(text);
        self.report.line_ids.push(LineIds {
            problem: true,
            ..ids
        });
    }

    fn push_listed(&mut self, text: String, ids: LineIds) {
        self.report.listed.push(text);
        self.report.line_ids.push(LineIds {
            problem: false,
            ..ids
        });
    }

    fn problem(&mut self, what: &str, entry: &Entry) {
        self.push_problem(problem_text(what, entry), ids_of(entry));
    }

    /// `problem` for a gap that copies a turn: the record also names the turn that holds the item.
    fn problem_held(&mut self, what: &str, entry: &Entry, held: usize) {
        let ids = LineIds {
            turn_entry: self.placed.get(&held).map(|p| p.0),
            turn_block: self.placed_block.get(&held).copied(),
            ..ids_of(entry)
        };
        self.push_problem(problem_text(what, entry), ids);
    }

    /// One line of a count-only bucket of the check line, so the gate can list it per occurrence.
    fn list(&mut self, bucket: &str, who: &str, head: &str, pos: String, ids: LineIds) {
        let head: String = collapse(head).chars().take(70).collect();
        self.push_listed(format!("listed: {bucket}: {who} {head} {pos}"), ids);
    }

    /// `list` for the entry that made the count move.
    fn list_entry(&mut self, bucket: &str, entry: &Entry) {
        self.list(
            bucket,
            &format!("{:?}", entry.role()),
            entry.text().unwrap_or_default(),
            at_entry(entry),
            ids_of(entry),
        );
    }

    /// One line per gap text a turn took, at the turn's position.
    fn list_each(&mut self, bucket: &str, entry: &Entry, gaps: &[GapText]) {
        for g in gaps {
            let who = format!("{:?}", entry.role());
            let ids = LineIds {
                entry: Some(g.seq),
                block: g.block,
                turn_entry: Some(entry.seq()),
                turn_block: entry.block(),
                ..LineIds::default()
            };
            self.list(bucket, &who, &g.text, at_entry(entry), ids);
        }
    }

    /// The items an entry paired with are placed at its seq and time.
    fn place(&mut self, used: &[usize], entry: &Entry) {
        for u in used {
            self.placed.insert(*u, (entry.seq(), entry.time_ms()));
            // The block follows the entry that holds the item now, none when that entry has none.
            match entry.block() {
                Some(b) => self.placed_block.insert(*u, b),
                None => self.placed_block.remove(u),
            };
        }
    }

    /// Where a transcript item stands: the output position of the nearest paired item before it
    /// and its own time since the recording start.
    fn after(&self, at: usize) -> String {
        let seq = self
            .placed
            .range(..at)
            .next_back()
            .map_or("none".to_string(), |(_, p)| p.0.to_string());
        format!(
            "[after seq {seq}, {}]",
            secs(ts_of(&self.items[at]) - self.start_ms)
        )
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
                let which = if redrawn {
                    "wrong flag"
                } else {
                    "missing flag"
                };
                if redrawn {
                    self.report.wrong_flags += 1;
                } else {
                    self.report.missing_flags += 1;
                }
                self.push_problem(
                    format!("ambiguous flag, an old and a new window fit ({which}): {head}"),
                    LineIds::default(),
                );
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

    /// A tool turn still running although the transcript holds its result before the end. A
    /// result that may lie past the end waits for the recording end (`judge_late_running`).
    fn stale(&mut self, entry: &Entry, used: &[usize], cut_follows: bool) {
        if !entry.is_running() || cut_follows {
            return;
        }
        let results: Vec<i64> = used
            .iter()
            .filter_map(|i| match &self.items[*i] {
                Item::ToolUse { id, .. } => self.results.get(id.as_str()).copied(),
                _ => None,
            })
            .collect();
        // Before the header end, and on a clamped cast not past the file time: inside for sure.
        let inside = |ts: &i64| {
            *ts < self.end_ms && (!self.clamped || self.file_end_ms.is_none_or(|u| *ts <= u))
        };
        if results.iter().any(inside) {
            self.report.stale_running += 1;
            self.problem("stale running", entry);
        } else if let Some(first) = results.iter().min() {
            self.late_running.push((entry.clone(), *first));
        }
    }

    /// The running rows `stale` left for the recording end: a result inside it makes the row
    /// stale, one that may lie past it is counted on its own against the finish line, one proven
    /// after it is right to run.
    fn judge_late_running(&mut self) {
        let end = self.end().0;
        for (entry, result) in std::mem::take(&mut self.late_running) {
            match end.after(result) {
                None => {
                    self.report.stale_running += 1;
                    self.problem("stale running", &entry);
                }
                Some(false) => {
                    self.report.stale_running_unproven += 1;
                    self.list_entry("stale-running-unproven", &entry);
                }
                Some(true) => {}
            }
        }
    }

    /// The recording end (`recording_end`) from the turn holds, and the item and seq of the hold
    /// that set it.
    fn end(&self) -> (End, Option<(usize, u64)>) {
        let mut holds: Vec<(usize, i64, i64, u64)> = self
            .turn_paired
            .iter()
            .filter_map(|&at| {
                self.placed
                    .get(&at)
                    .map(|&(seq, t)| (at, ts_of(&self.items[at]), self.start_ms + t as i64, seq))
            })
            .collect();
        holds.sort_unstable();
        let pairs: Vec<(i64, i64)> = holds.iter().map(|h| (h.1, h.2)).collect();
        let (end, by) = recording_end(
            self.end_ms,
            self.clamped,
            self.file_end_ms,
            &pairs,
            self.last_ms,
        );
        (end, by.map(|i| (holds[i].0, holds[i].3)))
    }

    /// The line that names the recording end, its source and what set it, and the listing of
    /// what contradicts it: holds past the floor of the upper end, a lower end above the upper.
    fn end_note(&mut self) {
        let (end, by) = self.end();
        let start_ms = self.start_ms;
        let s = |ms: i64| (ms - start_ms) as f64 / 1000.0;
        let placed: Vec<(usize, u64)> = self.placed.iter().map(|(&a, &(q, _))| (a, q)).collect();
        for (at, seq) in placed {
            let stamp = ts_of(&self.items[at]);
            let held = self.turn_paired.contains(&at) || self.gap_paired.contains(&at);
            if let (true, true, Some(upper)) = (held, end.past_floor(stamp), end.upper) {
                self.report.held_after_file_end += 1;
                let ids = LineIds {
                    entry: Some(seq),
                    block: self.placed_block.get(&at).copied(),
                    item: Some(at),
                    ..LineIds::default()
                };
                self.push_listed(
                    format!(
                        "listed: held-after-file-end: item {at} held at seq {seq}, margin {:.3} s",
                        (stamp - upper) as f64 / 1000.0
                    ),
                    ids,
                );
            }
        }
        if let Some(upper) = end.upper.filter(|u| *u < end.lower) {
            self.report.end_contradiction = 1;
            self.push_listed(
                format!(
                    "listed: end-contradiction: lower {:.3} s above upper {:.3} s",
                    s(end.lower),
                    s(upper)
                ),
                LineIds::default(),
            );
        }
        self.report.end_note = Some(if end.proven {
            let source = if self.mark { "mark" } else { "span" };
            format!("recording end: {source} {:.3} s, proven", s(end.lower))
        } else {
            let by = by.map_or("the header".to_string(), |(at, seq)| {
                format!("item {at} held at seq {seq}")
            });
            let upper = end
                .upper
                .map_or("none".to_string(), |u| format!("mtime {:.3} s", s(u)));
            format!(
                "recording end: clamped, lower {:.3} s, set by {by}, upper {upper}, unproven",
                s(end.lower)
            )
        });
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
                self.list_entry("unverified", entry);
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
            self.resume_at = at_entry(entry);
            return;
        }
        if cands.is_empty() && entry.is_running() && label_only(self.items, text) {
            return self.label_only_row(entry, next_at);
        }
        let mut picked = self.pick(&cands, planned);
        let mut other_ages: Vec<Vec<usize>> = Vec::new();
        // A group row is only a count, so any window of that size fits. The screen shows calls in
        // order: the row takes the first free window after the last matched position, not later
        // than the planned one, which is chosen by first positions alone. The pick never looks at
        // the redrawn flag, the flag is what the check verifies afterwards.
        if let Pick::Match(at, used) = &picked {
            if matches!(parse_row_in(self.items, text), Some(ToolRow::Group(_))) {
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
                    let head = format!("{:?} {head} {}", entry.role(), at_entry(entry));
                    self.age_doubts.push((head, entry.is_redrawn(), other_ages));
                }
                self.stale(entry, &used, cut_follows);
                if std::mem::take(&mut self.resume_pending) && !entry.is_redrawn() {
                    self.report.wrong += 1;
                    self.problem("resume not followed by a redrawn turn", entry);
                }
                if entry.role() == Role::Assistant
                    && matches!(self.items[at], Item::Thinking { .. })
                {
                    if self.crosses_prompt(at) {
                        self.report.wrong += 1;
                        self.problem("thinking block of another prompt span", entry);
                        return;
                    }
                    self.report.answers_from_thinking += 1;
                    self.list_entry("answers-from-thinking", entry);
                }
                self.cursor = at;
                self.last_used = used
                    .iter()
                    .min()
                    .zip(used.iter().max())
                    .map(|(a, b)| (*a, *b));
                if matches!(parse_row_in(self.items, text), Some(ToolRow::Group(_))) {
                    self.group_runs
                        .extend(self.runs.iter().position(|r| r.contains(&at)));
                }
                self.place(&used, entry);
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
                self.list_entry("unverified", entry);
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
        let texts: Vec<GapText> = used
            .iter()
            .filter_map(|u| self.gap_texts.get(u))
            .flatten()
            .cloned()
            .collect();
        // A gap that holds several items of the turn is one drawing.
        let mut seen = HashSet::new();
        let texts: Vec<GapText> = texts.into_iter().filter(|g| seen.insert(g.id)).collect();
        if texts.is_empty() {
            return;
        }
        let turn = collapse(entry.text().unwrap_or_default());
        let earlier = |GapText { text: g, .. }: &GapText| {
            g.len() < turn.len() && turn.starts_with(g.as_str()) && turn[g.len()..].starts_with(' ')
        };
        // Each gap is told by itself, so the count never depends on the order the gaps were drawn
        // in (O1a): an earlier version, a queue preview or a copy.
        for g in &texts {
            let one = std::slice::from_ref(g);
            match entry.role() {
                Role::Assistant | Role::Tool if earlier(g) => {
                    self.report.earlier_version_gaps += 1;
                    self.list_each("earlier-version-gaps", entry, one);
                }
                // The converter marked the gap as a running version of a tool row, the call is the key.
                Role::Tool if g.running => {
                    self.report.earlier_version_gaps += 1;
                    self.list_each("earlier-version-gaps", entry, one);
                }
                // Only a gap the converter marked as a queue preview, with the text of the turn.
                Role::User
                    if g.preview
                        && !g.position_only
                        && g.text == turn
                        && g.time_ms <= entry.time_ms() =>
                {
                    self.report.queued_preview_gaps += 1;
                    // The row names the gap itself, the proof that it came before its turn.
                    let head = format!("gap seq {} {}: {}", g.seq, secs(g.time_ms as i64), g.text);
                    let ids = LineIds {
                        entry: Some(g.seq),
                        block: g.block,
                        turn_entry: Some(entry.seq()),
                        turn_block: entry.block(),
                        ..LineIds::default()
                    };
                    self.list("queued-preview-gaps", "User", &head, at_entry(entry), ids);
                }
                _ => {
                    self.report.duplicates += 1;
                    self.problem("duplicate of a gap", entry);
                }
            }
        }
    }

    /// A queue preview cut by the screen (`…`) is the start of the typed message.
    fn preview_cands(&self, text: &str) -> Vec<Cand> {
        let text = collapse(text).replace('`', "");
        let Some(start) = text
            .strip_suffix('…')
            .map(str::trim_end)
            .filter(|s| s.len() >= 10)
        else {
            return Vec::new();
        };
        (0..self.items.len())
            .filter(|&i| matches!(&self.items[i], Item::Typed { text: t, .. } if t.replace('`', "").starts_with(start)))
            .map(|at| Cand { at, used: vec![at] })
            .collect()
    }

    /// The gap copies of an item no turn took, beyond the first: no duplicate (gaps alone are one
    /// drawing repeated) but never silent.
    fn gap_copies_no_turn(&mut self) {
        let mut open: Vec<usize> = self
            .gap_texts
            .iter()
            .filter(|(item, gaps)| gaps.len() > 1 && !self.turn_paired.contains(item))
            .map(|(item, _)| *item)
            .collect();
        open.sort_unstable();
        for item in open {
            let pos = self.after(item);
            let copies: Vec<(String, u64, Option<u64>)> = self.gap_texts[&item][1..]
                .iter()
                .map(|g| (g.text.clone(), g.seq, g.block))
                .collect();
            for (text, entry, block) in copies {
                self.report.gap_copies_no_turn += 1;
                let ids = LineIds {
                    entry: Some(entry),
                    block,
                    item: Some(item),
                    ..LineIds::default()
                };
                self.list("gap-copies-no-turn", "Gap", &text, pos.clone(), ids);
            }
        }
    }

    /// Queue preview gaps whose transcript message no turn took: found.
    fn previews_found(&mut self) {
        let mut open: Vec<usize> = self
            .gap_texts
            .iter()
            .filter(|(item, gaps)| {
                gaps.iter().any(|g| g.preview) && !self.turn_paired.contains(item)
            })
            .map(|(item, _)| *item)
            .collect();
        open.sort_unstable();
        self.report.queued_preview_found = open.len() as u64;
        for item in open {
            let pos = self.after(item);
            let text = self.gap_texts[&item][0].text.clone();
            let first = &self.gap_texts[&item][0];
            let ids = LineIds {
                entry: Some(first.seq),
                block: first.block,
                item: Some(item),
                ..LineIds::default()
            };
            self.list("queued-preview-found", "Gap", &text, pos, ids);
        }
    }

    /// The repeat of `c` in a continued session when the order says the gap is the later copy:
    /// the output is past the continuation prompt. Else `c`, so a gap before the continuation
    /// that redraws a paired copy stays a duplicate and never hides a lost repeat.
    fn in_order<'c>(&self, c: &'c Cand, cands: &'c [Cand]) -> &'c Cand {
        let Some(rep) = self.repeats.get(&c.at) else {
            return c;
        };
        if self.cursor <= rep.after {
            return c;
        }
        let free = |u: &usize| !self.turn_paired.contains(u) && !self.gap_paired.contains(u);
        cands
            .iter()
            .find(|r| r.at == rep.at && r.used.iter().all(free))
            .unwrap_or(c)
    }

    /// The gap text holds every word of a word item (answer, thinking, typed message) as one run.
    /// Calls, results and notices pair by their row, not by word share: unchanged here.
    fn drawn_whole(&self, entry: &Entry, at: usize) -> bool {
        let text = entry.text().unwrap_or_default();
        match &self.items[at] {
            Item::Part { shown: w, .. } | Item::Thinking { words: w, .. } => {
                holds_whole(text, self.widths, w)
            }
            Item::Typed { shown, .. } => holds_whole(text, self.widths, &words(shown)),
            _ => true,
        }
    }

    /// An unclassified gap only takes part in the duplicate check, never in the order.
    fn gap(&mut self, entry: &Entry) {
        self.gaps_seen += 1;
        let mut cands = self.cands(entry);
        if entry.is_queue_preview() {
            let previews = self.preview_cands(entry.text().unwrap_or_default());
            cands.extend(self.in_session(entry, previews));
        }
        // A queue preview comes before the message that is delivered later: the next equal one
        // that no turn took, not the one just matched.
        let later = entry.is_queue_preview().then(|| {
            cands.iter().find(|c| {
                c.at > self.cursor && !c.used.iter().any(|u| self.turn_paired.contains(u))
            })
        });
        let Some(c) = later
            .flatten()
            .or_else(|| cands.iter().find(|c| c.at >= self.cursor))
            .or(cands.first())
        else {
            return;
        };
        let picked = c.at;
        let c = self.in_order(c, &cands);
        if let Some(held) = c.used.iter().find(|u| self.turn_paired.contains(u)) {
            self.report.duplicates += 1;
            self.problem_held("gap duplicates a turn", entry, *held);
        } else {
            if c.at != picked {
                self.report.continued_repeat += 1;
                self.list_entry("continued-repeat", entry);
            }
            // A gap holds only items it draws whole (R.10.1a), and a queue preview, the grey copy
            // of a typed message, never holds an answer. A refused hold still keeps its text, so
            // a later turn of the item counts the gap as today.
            let preview_answer = entry.is_queue_preview()
                && c.used
                    .iter()
                    .any(|&u| matches!(self.items[u], Item::Part { .. }));
            if !preview_answer && c.used.iter().all(|&u| self.drawn_whole(entry, u)) {
                self.place(&c.used, entry);
                self.gap_paired.extend(c.used.iter().copied());
            }
            for u in &c.used {
                self.gap_texts.entry(*u).or_default().push(GapText {
                    block: entry.block(),
                    text: collapse(entry.text().unwrap_or_default()),
                    preview: entry.is_queue_preview(),
                    position_only: entry.is_position_only(),
                    id: self.gaps_seen,
                    time_ms: entry.time_ms(),
                    seq: entry.seq(),
                    running: entry.is_running_version(),
                });
            }
        }
    }

    /// A run drawn as group rows must be drawn whole: a call that is folded into a group and in no
    /// row is a turn the screen never showed, or a row that counted too few calls.
    fn uncovered_runs(&mut self) {
        let mut runs: Vec<usize> = self.group_runs.iter().copied().collect();
        runs.sort_unstable();
        for r in runs {
            let open: Vec<usize> = self.runs[r]
                .iter()
                .copied()
                .filter(|i| kind_of(&self.items[*i]) != Kind::Own && !self.turn_paired.contains(i))
                .collect();
            let left: Vec<String> = open
                .iter()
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
                let text = format!(
                    "group rows leave calls of their run uncovered: {} {}",
                    left.join(", "),
                    self.after(open[0])
                );
                let ids = LineIds {
                    item: Some(open[0]),
                    ..LineIds::default()
                };
                self.push_problem(text, ids);
            }
        }
    }

    /// The calls of group runs, and the items some turn or unclassified gap holds.
    fn folded_and_covered(&self) -> (HashSet<usize>, HashSet<usize>) {
        let folded = self
            .group_runs
            .iter()
            .flat_map(|r| self.runs[*r].iter().copied())
            .collect();
        let covered = self
            .turn_paired
            .iter()
            .chain(self.gap_paired.iter())
            .copied()
            .collect();
        (folded, covered)
    }

    fn span(&self) -> Span<'_> {
        Span {
            start_ms: self.start_ms,
            end: self.end().0,
            screen: &self.screen,
        }
    }

    fn missing(&mut self) {
        let (folded, covered) = self.folded_and_covered();
        let pos = |at: usize| self.after(at);
        let found = missing(self.items, &covered, &folded, &self.span(), &ts_of, &pos);
        self.report.missing += found.lines.len() as u64;
        for (text, at) in found.lines {
            let ids = LineIds {
                item: Some(at),
                ..LineIds::default()
            };
            self.push_problem(text, ids);
        }
        for (text, at) in found.listed {
            let ids = LineIds {
                item: Some(at),
                ..LineIds::default()
            };
            self.push_listed(text, ids);
        }
        self.report.missing_excluded = found.excluded;
        self.report.pre_start_unproven = found.unproven;
        self.report.after_recording_unproven = found.after_unproven;
    }

    /// One listed line per item a row was drawn too early for, with the row that holds it at the
    /// end, and its count for the `refused` line (PLAN P1d part 2).
    fn refusals(&mut self) {
        let refused = self.refused.take();
        for &at in &refused {
            let item = &self.items[at];
            let line = match item {
                Item::Thinking { words, .. } => {
                    let head: String = collapse(&words.join(" ")).chars().take(70).collect();
                    format!("thinking {head}")
                }
                other => {
                    describe(other).map_or(String::new(), |l| l["missing: ".len()..].to_string())
                }
            };
            let mut state = if self.turn_paired.contains(&at) || self.gap_paired.contains(&at) {
                let seq = self
                    .placed
                    .get(&at)
                    .map_or("none".to_string(), |p| p.0.to_string());
                format!("held by seq {seq}")
            } else {
                "not held".to_string()
            };
            let past = ts_of(item) - self.end_ms;
            if past > 0 {
                state += &format!(", stamp after end, margin {:.3}", past as f64 / 1000.0);
            }
            let text = format!(
                "listed: refused-before-session: {line} [{state}] {}",
                self.after(at)
            );
            let ids = LineIds {
                item: Some(at),
                ..LineIds::default()
            };
            self.push_listed(text, ids);
        }
        self.report.refused_before_session = refused.len() as u64;
    }

    /// For the loss gauge: one JSON line per prompt, answer part, call, notice and thinking block, whether a turn, a gap
    /// or nothing holds it. `fold` marks a call of a run whose group rows paired, its command
    /// text can never be on screen, only its count.
    fn coverage(&mut self) {
        let (folded, covered) = self.folded_and_covered();
        let fates = fates(self.items, &covered, &folded, &self.span(), &ts_of);
        let mut lines = Vec::new();
        for (at, item) in self.items.iter().enumerate() {
            let (kind, name, text) = match item {
                Item::Typed { text, .. } => ("prompt", String::new(), text.clone()),
                Item::Part { words, .. } => ("answer", String::new(), words.join(" ")),
                Item::ToolUse { name, values, .. } => (
                    "call",
                    name.clone(),
                    values.first().cloned().unwrap_or_default(),
                ),
                Item::Notice { summary, .. } => ("notice", String::new(), summary.clone()),
                Item::Thinking { words, .. } => ("thinking", String::new(), words.join(" ")),
                Item::Result { .. } => continue,
            };
            let how = if self.turn_paired.contains(&at) {
                "turn"
            } else if self.gap_paired.contains(&at) {
                "gap"
            } else {
                "none"
            };
            let text: String = text.chars().take(200).collect();
            // The output position of the turn or gap that holds it, else the nearest paired one before.
            let placed = self.placed.get(&at);
            let after = if placed.is_some() {
                None
            } else {
                self.placed.range(..at).next_back().map(|(_, p)| p.0)
            };
            // Why an item in no turn and no gap is not counted as missing, or that it is.
            // A thinking block is in no count of the check line, so it is never missing there.
            let reason = match item {
                Item::Thinking { .. } if how == "none" => "unheld-in-no-count",
                _ => fates[at].map_or("", Fate::coverage_reason),
            };
            lines.push(
                serde_json::json!({
                    "at": at, "kind": kind, "name": name, "text": text, "how": how,
                    "reason": reason, "fold": folded.contains(&at),
                    "seq": placed.map(|p| p.0), "after": after,
                    "block": self.placed_block.get(&at),
                    "time": (ts_of(item) - self.start_ms) as f64 / 1000.0,
                    "session_start": self.session_start[at].map(|s| (s - self.start_ms) as f64 / 1000.0),
                })
                .to_string(),
            );
        }
        self.report.coverage = lines;
    }

    fn totals(&mut self) {
        let mut total = [0u64; 3];
        let mut matched = [0u64; 3];
        for (i, item) in self.items.iter().enumerate() {
            let kind = match item {
                Item::Typed { .. } => 0,
                Item::Part { .. } => 1,
                Item::ToolUse { .. } | Item::Notice { .. } => 2,
                Item::Result { .. } | Item::Thinking { .. } => continue,
            };
            total[kind] += 1;
            matched[kind] += u64::from(self.turn_paired.contains(&i));
        }
        self.report.prompts = (matched[0], total[0]);
        self.report.answers = (matched[1], total[1]);
        self.report.tools = (matched[2], total[2]);
    }
}

/// An unclassified gap that paired a call: its text and the marks the converter set on it.
#[derive(Clone)]
struct GapText {
    /// The gap's window block, its output entry is `seq`.
    block: Option<u64>,
    text: String,
    preview: bool,
    /// The converter took the gap for a queued message by its position alone (decision 48).
    position_only: bool,
    /// The gap entry, one number for every item it holds.
    id: usize,
    /// When the gap was drawn, a queue preview is drawn before its message is delivered.
    time_ms: u64,
    seq: u64,
    running: bool,
}

/// Match `entries` against the Claude Code transcript `jsonl`. `start_ms` and `end_ms` are the
/// wall clock of the recording, from its header.
pub fn check_against(
    entries: &[Entry],
    jsonl: &str,
    start_ms: i64,
    end_ms: i64,
) -> Result<CheckReport, String> {
    check_against_full(entries, jsonl, start_ms, end_ms, &[], "")
}

/// The same, with the terminal widths of the recording (a word the terminal broke at one of them
/// is found in its pieces) and `screen`, every distinct row the recording drew, one per line (an
/// item from before the recording that was on screen is told from one that never was).
pub fn check_against_full(
    entries: &[Entry],
    jsonl: &str,
    start_ms: i64,
    end_ms: i64,
    widths: &[usize],
    screen: &str,
) -> Result<CheckReport, String> {
    let clock = crate::transcript::Clock {
        start_ms,
        end_ms,
        ..Default::default()
    };
    check_against_clock(entries, jsonl, &clock, widths, screen)
}

/// The same, with the clock of the recording (`Clock`): on a clamped cast the recording end is
/// only known from below (PLAN TRUE END).
pub fn check_against_clock(
    entries: &[Entry],
    jsonl: &str,
    clock: &crate::transcript::Clock,
    widths: &[usize],
    screen: &str,
) -> Result<CheckReport, String> {
    let (start_ms, end_ms) = (clock.start_ms, clock.end_ms);
    let read = read_with_sessions(jsonl);
    let items = read.items;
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
        session_start: &read.session_start,
        refused: RefCell::new(BTreeSet::new()),
        results,
        start_ms,
        end_ms,
        clamped: clock.clamped,
        mark: clock.mark,
        file_end_ms: clock.file_end_ms,
        last_ms: start_ms + entries.iter().map(Entry::time_ms).max().unwrap_or(0) as i64,
        late_running: Vec::new(),
        cursor: 0,
        turn_paired: HashSet::new(),
        group_runs: HashSet::new(),
        planned_at: HashSet::new(),
        gap_paired: HashSet::new(),
        placed: BTreeMap::new(),
        placed_block: HashMap::new(),
        resume_at: String::new(),
        label_claimed: HashSet::new(),
        gap_texts: HashMap::new(),
        gaps_seen: 0,
        repeats: repeats(&items),
        widths,
        screen: Screen::new(screen, entries.iter().filter_map(Entry::text)),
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
    for (at, entry) in entries.iter().enumerate() {
        let cut_follows = entries
            .get(at + 1)
            .is_some_and(|e| e.role() == Role::Gap && e.reason() == Some(GapReason::Cut));
        match (entry.role(), entry.reason()) {
            (Role::Gap, Some(reason)) => {
                *m.report.gaps.entry(gap_name(reason)).or_default() += 1;
                if reason == GapReason::Unclassified {
                    if is_old_prompt_text(entry, entries.get(at + 1)) {
                        m.report.earlier_version_gaps += 1;
                        m.list_entry("earlier-version-gaps", entry);
                    } else {
                        m.gap(entry);
                    }
                }
            }
            _ => {
                // The next planned turn bounds the positions a cut row may be unverified against.
                let next_at = (k + 1..all.len())
                    .find_map(plan_of)
                    .map_or(items.len(), |c| c.at);
                m.turn(entry, plan_of(k), cut_follows, next_at);
                k += 1;
            }
        }
    }
    m.uncovered_runs();
    m.previews_found();
    m.gap_copies_no_turn();
    m.judge_age_doubts();
    m.judge_late_running();
    m.end_note();
    m.missing();
    m.refusals();
    if m.resume_pending {
        m.report.wrong += 1;
        let at = std::mem::take(&mut m.resume_at);
        m.push_problem(
            format!("end of run, /resume was not followed by a turn: {at}"),
            LineIds::default(),
        );
    }
    m.totals();
    m.coverage();
    let (problems, listed) = (m.report.problems.len(), m.report.listed.len());
    let problem_ids = m.report.line_ids.iter().filter(|l| l.problem).count();
    if problem_ids != problems || m.report.line_ids.len() - problem_ids != listed {
        return Err(format!(
            "check line ids out of step: {problem_ids} of {problems} problems, {} of {listed} listed",
            m.report.line_ids.len() - problem_ids
        ));
    }
    m.report.sessions = sessions(&read.starts, &read.session_start, start_ms);
    Ok(m.report)
}

/// `session start <first 8 of the id> <secs on the cast clock>` per session, for the gate to
/// compare with the cut, and how many items carry no session id. Nothing for a transcript
/// without any session id.
fn sessions(starts: &BTreeMap<String, i64>, of: &[Option<i64>], start_ms: i64) -> Vec<String> {
    if starts.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = starts
        .iter()
        .map(|(id, ms)| {
            let id: String = id.chars().take(8).collect();
            format!("session start {id} {:.3}", (ms - start_ms) as f64 / 1000.0)
        })
        .collect();
    let without = of.iter().filter(|s| s.is_none()).count();
    if without > 0 {
        lines.push(format!("items without a session id: {without}"));
    }
    lines
}
