//! `--check` never lets a row hold a transcript item that was drawn before the item's session
//! started (PLAN P1d): the session start is the earliest stamped line of its `sessionId`, a
//! candidate any of whose items starts later than the row's draw time is dropped.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, check_against_clock, CheckReport};
use agr::transcript::{Clock, Entry, TurnRole};
use serde_json::{json, Value};

/// An earlier session, started before the recording.
const OLD: &str = "aaaaaaaa-1111-4111-8111-111111111111";
/// A later session, started three days into the recording.
const NEW: &str = "bbbbbbbb-2222-4222-8222-222222222222";
const DAY: i64 = 86_400;
const D: i64 = 3 * DAY;

fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
    check_against(
        entries,
        &lines.concat(),
        START_MS,
        START_MS + 4 * DAY * 1000,
    )
    .unwrap()
}

/// The line with `sessionId` set.
fn of(session: &str, line: String) -> String {
    let mut v: Value = serde_json::from_str(line.trim()).unwrap();
    v["sessionId"] = json!(session);
    format!("{v}\n")
}

fn thinking_block(text: &str, secs: i64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "assistant", "stop_reason": "end_turn",
        "content": [{"type": "thinking", "thinking": text, "signature": "x"}]}})
    )
}

fn at(seq: u64, secs: i64, role: TurnRole, text: &str) -> Entry {
    Entry::turn(seq, (secs * 1000 + 500) as u64, role, text)
}

fn gap_at(seq: u64, secs: i64, text: &str) -> Entry {
    Entry::unclassified(seq, (secs * 1000 + 500) as u64, text)
}

/// The coverage line of the item whose text holds `what`.
fn cover(r: &CheckReport, what: &str) -> Value {
    let line = r
        .coverage
        .iter()
        .find(|l| l.contains(what))
        .unwrap_or_else(|| panic!("no coverage line for {what}: {:?}", r.coverage));
    serde_json::from_str(line).unwrap()
}

const PLAN: &str = "Stage 57 next, pattern delete is risky, so a pair review follows it.";
const NOTE: &str = "Background command \"Build it\" completed (exit code 0)";
const NOTE_ROW: &str = "Background command \"Build it\"\ncompleted (exit code 0)";

#[test]
fn a_group_row_drawn_days_before_the_session_holds_nothing_the_real_gap_row_inside_does() {
    let lines = [
        of(NEW, bash("b1", "make build", D)),
        of(NEW, tool_result("b1", D + 1)),
        of(NEW, assistant_text("Done.", D + 2)),
    ];
    let rows = [
        at(1, 0, TurnRole::Tool, "Ran 1 shell command"),
        gap_at(2, D, "Bash(make build)"),
        at(3, D + 2, TurnRole::Assistant, "Done."),
    ];
    let r = check(&rows, &lines);
    let call = cover(&r, "make build");
    assert_eq!(call["how"], "gap", "{call}");
    assert_eq!(call["seq"], 2, "{call}");
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.tools, (0, 1), "{}", r.line());
}

#[test]
fn a_row_drawn_inside_its_session_still_holds_its_item() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, bash("b1", "make build", D)),
        of(NEW, tool_result("b1", D + 1)),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, D, TurnRole::Tool, "Ran 1 shell command"),
    ];
    let r = check(&rows, &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(cover(&r, "make build")["how"], "turn");
}

#[test]
fn a_group_window_with_one_item_of_a_later_session_is_dropped_whole() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(OLD, bash("b1", "make one", 2)),
        of(NEW, bash("b2", "make two", D)),
        of(NEW, tool_result("b1", D + 1)),
        of(NEW, tool_result("b2", D + 1)),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 10, TurnRole::Tool, "Ran 2 shell commands"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(cover(&r, "make one")["how"], "none", "{:?}", r.coverage);
    assert_eq!(cover(&r, "make two")["how"], "none", "{:?}", r.coverage);
    assert_eq!(r.tools.0, 0, "{}", r.line());
}

#[test]
fn a_queue_preview_drawn_after_its_session_started_but_before_delivery_is_kept() {
    let lines = [
        of(NEW, typed("go", D)),
        of(NEW, typed("also run the whole suite once more", D + 50)),
    ];
    let rows = [
        at(1, D, TurnRole::User, "go"),
        gap_at(2, D + 10, "also run the whole suite once more").queue_preview(),
        at(
            3,
            D + 50,
            TurnRole::User,
            "also run the whole suite once more",
        ),
    ];
    let r = check(&rows, &lines);
    assert_eq!(r.queued_preview_gaps, 1, "{:?}", r.problems);
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
}

#[test]
fn a_queue_preview_drawn_before_its_session_holds_nothing() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, typed("also run the whole suite once more", D)),
    ];
    // The whole text through the user candidates, and the cut one through the preview candidates.
    for preview in ["also run the whole suite once more", "also run the whole…"] {
        let rows = [
            at(1, 1, TurnRole::User, "go"),
            gap_at(2, 2, preview).queue_preview(),
        ];
        let r = check(&rows, &lines);
        assert_eq!(r.queued_preview_found, 0, "{preview}: {:?}", r.listed);
        assert_eq!(cover(&r, "suite once more")["how"], "none", "{preview}");
    }
}

#[test]
fn thinking_and_notice_rows_drawn_before_their_session_hold_nothing_and_both_kinds_are_dumped() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, thinking_block(PLAN, D)),
        of(NEW, notification(NOTE, D + 1)),
    ];
    let before = check(
        &[
            at(1, 1, TurnRole::User, "go"),
            at(2, 2, TurnRole::Thinking, PLAN),
            at(3, 3, TurnRole::Tool, NOTE_ROW),
        ],
        &lines,
    );
    let thinking = cover(&before, "pattern delete is risky");
    assert_eq!(thinking["kind"], "thinking", "{thinking}");
    assert_eq!(thinking["how"], "none", "{thinking}");
    let notice = cover(&before, "Build it");
    assert_eq!(notice["kind"], "notice", "{notice}");
    assert_eq!(notice["how"], "none", "{notice}");
    assert_eq!(before.tools, (0, 1), "{}", before.line());
    let inside = check(
        &[
            at(1, 1, TurnRole::User, "go"),
            at(2, D, TurnRole::Thinking, PLAN),
            at(3, D + 1, TurnRole::Tool, NOTE_ROW),
        ],
        &lines,
    );
    assert_eq!(cover(&inside, "pattern delete is risky")["how"], "turn");
    assert_eq!(cover(&inside, "Build it")["how"], "turn");
    assert_eq!(inside.tools, (1, 1), "{}", inside.line());
}

#[test]
fn an_answer_drawn_before_the_session_of_a_thinking_block_is_no_answer_from_thinking() {
    let lines = [of(OLD, typed("go", 1)), of(NEW, thinking_block(PLAN, D))];
    let r = check(
        &[
            at(1, 1, TurnRole::User, "go"),
            at(2, 2, TurnRole::Assistant, PLAN),
        ],
        &lines,
    );
    assert_eq!(r.answers_from_thinking, 0, "{:?}", r.listed);
    assert_eq!(cover(&r, "pattern delete is risky")["how"], "none");
}

#[test]
fn a_redrawn_prompt_of_a_session_from_before_the_recording_still_pairs() {
    let lines = [
        of(OLD, typed("an old prompt the resume drew again", -100)),
        of(NEW, typed("go", D)),
    ];
    let rows = [
        Entry::redrawn_turn(
            1,
            5_000,
            TurnRole::User,
            "an old prompt the resume drew again",
        ),
        at(2, D, TurnRole::User, "go"),
    ];
    let r = check(&rows, &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.prompts, (2, 2));
}

#[test]
fn an_item_without_a_session_id_is_never_refused() {
    let lines = [typed("go", D), of(NEW, assistant_text("Done.", D + 1))];
    let rows = [
        at(1, 2, TurnRole::User, "go"),
        at(2, D + 1, TurnRole::Assistant, "Done."),
    ];
    let r = check(&rows, &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn the_dump_gives_each_item_the_start_of_its_session() {
    let lines = [typed("go", D), of(NEW, assistant_text("Done.", D + 1))];
    let rows = [
        at(1, D, TurnRole::User, "go"),
        at(2, D + 1, TurnRole::Assistant, "Done."),
    ];
    let r = check(&rows, &lines);
    assert_eq!(
        cover(&r, "done")["session_start"],
        json!((D + 1) as f64),
        "{:?}",
        r.coverage
    );
    assert_eq!(
        cover(&r, "go")["session_start"],
        Value::Null,
        "{:?}",
        r.coverage
    );
}

#[test]
fn a_twin_of_a_later_session_does_not_change_how_a_row_before_it_pairs() {
    // The session filter runs before the age rule: the twin typed on day 3 is no candidate of a
    // live row at 5 s, so the row pairs the old copy as it would without the twin.
    let lines = [
        of(OLD, typed("the same prompt twice", -100)),
        of(NEW, typed("the same prompt twice", D)),
    ];
    let rows = [
        at(1, 5, TurnRole::User, "the same prompt twice"),
        at(2, D, TurnRole::User, "the same prompt twice"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(
        (r.wrong, r.missing_flags),
        (0, 1),
        "{} {:?}",
        r.line(),
        r.problems
    );
}

#[test]
fn a_thinking_block_no_row_holds_is_dumped_as_unheld_in_no_count() {
    // The check line counts no thinking as missing, so the dump does not name it missing either.
    let lines = [
        of(NEW, typed("go", D)),
        of(NEW, thinking_block(PLAN, D + 1)),
        of(NEW, assistant_text("Done.", D + 2)),
    ];
    let rows = [
        at(1, D, TurnRole::User, "go"),
        at(2, D + 2, TurnRole::Assistant, "Done."),
    ];
    let r = check(&rows, &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    let thinking = cover(&r, "pattern delete is risky");
    assert_eq!(thinking["how"], "none", "{thinking}");
    assert_eq!(thinking["reason"], "unheld-in-no-count", "{thinking}");
}

/// The `refused-before-session` lines (PLAN P1d part 2): one per item a row was drawn too early
/// for, however often a candidate with it was refused.
fn refused(r: &CheckReport) -> Vec<&String> {
    r.listed
        .iter()
        .filter(|l| l.starts_with("listed: refused-before-session: "))
        .collect()
}

#[test]
fn an_item_refused_in_every_pass_is_listed_once_with_the_row_that_holds_it_at_the_end() {
    let lines = [
        of(NEW, bash("b1", "make build", D)),
        of(NEW, tool_result("b1", D + 1)),
        of(NEW, assistant_text("Done.", D + 2)),
    ];
    let rows = [
        at(1, 0, TurnRole::Tool, "Ran 1 shell command"),
        gap_at(2, D, "Bash(make build)"),
        at(3, D + 2, TurnRole::Assistant, "Done."),
    ];
    let r = check(&rows, &lines);
    let got = refused(&r);
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].starts_with(
            "listed: refused-before-session: call Bash(make build) [held by seq 2] [after seq "
        ),
        "{}",
        got[0]
    );
}

#[test]
fn a_refused_group_window_lists_only_its_item_of_the_later_session_as_not_held() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(OLD, bash("b1", "make one", 2)),
        of(NEW, bash("b2", "make two", D)),
        of(NEW, tool_result("b1", D + 1)),
        of(NEW, tool_result("b2", D + 1)),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 10, TurnRole::Tool, "Ran 2 shell commands"),
    ];
    let r = check(&rows, &lines);
    let got = refused(&r);
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].starts_with(
            "listed: refused-before-session: call Bash(make two) [not held] [after seq 1, time "
        ),
        "{}",
        got[0]
    );
}

#[test]
fn a_preview_refused_through_the_user_and_the_preview_candidates_is_listed_once() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, typed("also run the whole suite once more", D)),
    ];
    for preview in ["also run the whole suite once more", "also run the whole…"] {
        let rows = [
            at(1, 1, TurnRole::User, "go"),
            gap_at(2, 2, preview).queue_preview(),
        ];
        let r = check(&rows, &lines);
        let got = refused(&r);
        assert_eq!(got.len(), 1, "{preview}: {:?}", r.listed);
        assert!(
            got[0].starts_with(
                "listed: refused-before-session: prompt also run the whole suite once more [not held] "
            ),
            "{preview}: {}",
            got[0]
        );
    }
}

#[test]
fn refused_thinking_and_notice_items_are_listed_under_their_own_kind() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, thinking_block(PLAN, D)),
        of(NEW, notification(NOTE, D + 1)),
    ];
    let r = check(
        &[
            at(1, 1, TurnRole::User, "go"),
            at(2, 2, TurnRole::Thinking, PLAN),
            at(3, 3, TurnRole::Tool, NOTE_ROW),
        ],
        &lines,
    );
    let kinds: Vec<&str> = refused(&r)
        .iter()
        .map(|l| {
            l["listed: refused-before-session: ".len()..]
                .split(' ')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(kinds, ["thinking", "notice"], "{:?}", r.listed);
}

#[test]
fn no_item_is_listed_refused_when_every_row_is_inside_its_session() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, bash("b1", "make build", D)),
        of(NEW, tool_result("b1", D + 1)),
        typed("no session id here", 5),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 2, TurnRole::User, "no session id here"),
        at(3, D, TurnRole::Tool, "Ran 1 shell command"),
    ];
    let r = check(&rows, &lines);
    assert!(refused(&r).is_empty(), "{:?}", r.listed);
}

#[test]
fn a_refused_item_stamped_after_the_recording_end_is_marked_with_its_margin() {
    // The check runs to four days after the start, the item of the later session is stamped a day after that.
    let lines = [
        of(OLD, typed("go", 1)),
        of(
            NEW,
            assistant_text("Late words of a later session.", 5 * DAY),
        ),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 2, TurnRole::Assistant, "Late words of a later session."),
    ];
    let r = check(&rows, &lines);
    let got = refused(&r);
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].contains(" [not held, stamp after end, margin 86400.000] [after seq "),
        "{}",
        got[0]
    );
}

/// The `refused-after-recording` lines (PLAN P1d after-end half): one per item stamped more than
/// 600 s past the upper end of the recording, which no row may hold.
fn refused_late(r: &CheckReport) -> Vec<&String> {
    r.listed
        .iter()
        .filter(|l| l.starts_with("listed: refused-after-recording: "))
        .collect()
}

/// The check runs to four days after the start: an answer stamped `past` seconds after that end.
fn late_answer(past: i64) -> (Vec<Entry>, Vec<String>) {
    let lines = vec![
        typed("go", 1),
        assistant_text("The harbour lights came on late.", 4 * DAY + past),
    ];
    let rows = vec![
        at(1, 1, TurnRole::User, "go"),
        at(
            2,
            4 * DAY - 5,
            TurnRole::Assistant,
            "The harbour lights came on late.",
        ),
    ];
    (rows, lines)
}

#[test]
fn a_row_holding_an_item_stamped_601_s_past_the_end_holds_nothing_and_the_item_is_refused() {
    let (rows, lines) = late_answer(601);
    let r = check(&rows, &lines);
    // Two rows, one per entry: the item leaves held-after-file-end, its turn enters wrong.
    assert!(
        r.listed
            .iter()
            .any(|l| l.starts_with("listed: refused-after-recording: ")
                && l.ends_with(" fields held-after-file-end to missing-left-out/after-recording")),
        "{:?}",
        r.listed
    );
    assert!(
        r.listed.iter().any(|l| l
            == "listed: changed-fate: Assistant cause refused item 1 [seq 2, time 345595.500] fields answers to wrong"),
        "{:?}",
        r.listed
    );
    // The row that showed it has nothing left to hold: an honest no match.
    assert!(
        r.problems
            .iter()
            .any(|p| p.starts_with("no match: Assistant The harbour lights came on late. [seq 2,")),
        "{:?}",
        r.problems
    );
    let answer = cover(&r, "harbour lights");
    assert_eq!(answer["how"], "none", "{answer}");
    assert_eq!(answer["reason"], "after_recording", "{answer}");
    let got = refused_late(&r);
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].starts_with("listed: refused-after-recording: answer ")
            && got[0].contains(" [held by seq 2 in pass 1, margin 601.000] [after seq "),
        "{}",
        got[0]
    );
    assert_eq!(
        r.refused_line(),
        "refused before-session 0 after-recording 1"
    );
}

#[test]
fn a_row_holding_an_item_stamped_599_s_past_the_end_keeps_it() {
    let (rows, lines) = late_answer(599);
    let r = check(&rows, &lines);
    assert_eq!(
        cover(&r, "harbour lights")["how"],
        "turn",
        "{:?}",
        r.coverage
    );
    assert!(refused_late(&r).is_empty(), "{:?}", r.listed);
    assert_eq!(
        r.refused_line(),
        "refused before-session 0 after-recording 0"
    );
}

/// A clamped cast: the floor runs from the time the file was last written, here one day in.
fn clamped(rows: &[Entry], lines: &[String], file_end: Option<i64>) -> CheckReport {
    let clock = Clock {
        start_ms: START_MS,
        end_ms: START_MS + 4 * DAY * 1000,
        clamped: true,
        file_end_ms: file_end.map(|s| START_MS + s * 1000),
        ..Clock::default()
    };
    check_against_clock(rows, &lines.concat(), &clock, &[], "").unwrap()
}

#[test]
fn on_a_clamped_cast_the_floor_runs_from_the_file_time() {
    let lines = [
        typed("go", 1),
        assistant_text("The ferry left at noon.", DAY + 601),
        assistant_text("The gulls stayed on the roof.", DAY + 599),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 10, TurnRole::Assistant, "The ferry left at noon."),
        at(3, 20, TurnRole::Assistant, "The gulls stayed on the roof."),
    ];
    let r = clamped(&rows, &lines, Some(DAY));
    assert!(
        r.problems
            .iter()
            .any(|p| p.starts_with("no match: Assistant The ferry left at noon. [seq 2,")),
        "{:?}",
        r.problems
    );
    assert_eq!(cover(&r, "ferry left")["how"], "none", "{:?}", r.coverage);
    assert_eq!(cover(&r, "gulls stayed")["how"], "turn", "{:?}", r.coverage);
    let got = refused_late(&r);
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].starts_with("listed: refused-after-recording: answer ")
            && got[0].contains(" [held by seq 2 in pass 1, margin 601.000] [after seq "),
        "{}",
        got[0]
    );
    assert_eq!(r.held_after_file_end, 0, "{}", r.line());
}

#[test]
fn on_a_clamped_cast_without_a_file_time_nothing_is_refused_after_the_end() {
    let lines = [
        typed("go", 1),
        assistant_text("The ferry left at noon.", 9 * DAY),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 10, TurnRole::Assistant, "The ferry left at noon."),
    ];
    let r = clamped(&rows, &lines, None);
    assert_eq!(cover(&r, "ferry left")["how"], "turn", "{:?}", r.coverage);
    assert!(refused_late(&r).is_empty(), "{:?}", r.listed);
}

/// Item 840 of the measure in small: a row drawn before the session started is refused the item,
/// a later row inside the session holds it, but the item is stamped past the end + 600 s.
#[test]
fn an_item_refused_before_its_session_and_then_held_past_the_end_is_listed_once_in_each_part() {
    let lines = [
        of(OLD, typed("go", 1)),
        of(NEW, typed("one more pass", 2 * DAY)),
        of(
            NEW,
            assistant_text("Late words of a later session.", 5 * DAY),
        ),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        gap_at(2, DAY, "Late words of a later session."),
        at(3, 2 * DAY, TurnRole::User, "one more pass"),
        gap_at(4, 3 * DAY, "Late words of a later session."),
    ];
    let r = check(&rows, &lines);
    assert_eq!(refused(&r).len(), 1, "{:?}", r.listed);
    assert_eq!(refused_late(&r).len(), 1, "{:?}", r.listed);
    assert_eq!(
        cover(&r, "later session")["how"],
        "none",
        "{:?}",
        r.coverage
    );
    assert_eq!(
        r.refused_line(),
        "refused before-session 1 after-recording 1"
    );
}

#[test]
fn an_item_stamped_past_the_end_that_no_row_tried_to_hold_is_not_listed_refused() {
    let lines = [
        typed("go", 1),
        assistant_text("The harbour lights came on late.", 4 * DAY + 601),
    ];
    let r = check(&[at(1, 1, TurnRole::User, "go")], &lines);
    assert_eq!(
        cover(&r, "harbour lights")["reason"],
        "after_recording",
        "{:?}",
        r.coverage
    );
    assert!(refused_late(&r).is_empty(), "{:?}", r.listed);
    assert_eq!(
        r.refused_line(),
        "refused before-session 0 after-recording 0"
    );
}

#[test]
fn a_hold_that_would_move_to_another_late_item_is_refused_unlisted_in_a_final_second_pass() {
    // Two equal answers, both stamped past the end + 600 s: pass 1 holds the first, which is
    // listed. Pass 2 refuses every item past the end + 600 s, so the row never holds the second,
    // the second is not listed, and no third pass runs.
    let lines = [
        typed("go", 1),
        assistant_text("The tide is out again.", 4 * DAY + 700),
        assistant_text("The tide is out again.", 4 * DAY + 800),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(
            2,
            4 * DAY - 5,
            TurnRole::Assistant,
            "The tide is out again.",
        ),
    ];
    let r = check(&rows, &lines);
    let late = refused_late(&r);
    assert_eq!(late.len(), 1, "{:?}", r.listed);
    assert!(
        late[0].contains("[held by seq 2 in pass 1, margin 700.000]")
            && late[0].ends_with(" fields held-after-file-end to missing-left-out/after-recording"),
        "{}",
        late[0]
    );
    let changed: Vec<&String> = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: changed-fate: "))
        .collect();
    assert_eq!(
        changed,
        ["listed: changed-fate: Assistant cause refused item 1 [seq 2, time 345595.500] fields answers to wrong"],
        "{:?}",
        r.listed
    );
    assert!(
        r.coverage
            .iter()
            .filter(|l| l.contains("tide is out"))
            .all(|l| l.contains("\"how\":\"none\"")),
        "{:?}",
        r.coverage
    );
    assert_eq!(
        r.refused_line(),
        "refused before-session 0 after-recording 1"
    );
    assert_eq!(
        r.moved_line(),
        "moved pairings 0 changed fates 1 changed items 0 passes 2"
    );
}

#[test]
fn a_gap_freed_from_a_refused_late_item_that_pairs_with_an_earlier_one_is_a_moved_pairing() {
    // The first pass gives the gap the late answer, the rematch the earlier equal one.
    let lines = [
        typed("go", 1),
        assistant_text("The tide is out again.", 10),
        typed("next", 20),
        assistant_text("The tide is out again.", 4 * DAY + 700),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 20, TurnRole::User, "next"),
        gap_at(3, 30, "The tide is out again."),
    ];
    let r = check(&rows, &lines);
    let moved: Vec<&String> = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: moved-pairing: "))
        .collect();
    assert_eq!(
        moved,
        ["listed: moved-pairing: Gap from 3 to 1, cause refused item 3 [seq 3, time 30.500] fields none to none"],
        "{:?}",
        r.listed
    );
    assert_eq!(refused_late(&r).len(), 1, "{:?}", r.listed);
}

#[test]
fn an_item_whose_own_column_changes_after_the_rematch_gets_a_changed_item_row() {
    // The earlier equal answer is missing in pass 1 and held by the gap in pass 2. The refused
    // late answer gets no changed-item row, its refused row carries it.
    let lines = [
        typed("go", 1),
        assistant_text("The tide is out again.", 10),
        typed("next", 20),
        assistant_text("The tide is out again.", 4 * DAY + 700),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 20, TurnRole::User, "next"),
        gap_at(3, 30, "The tide is out again."),
    ];
    let r = check(&rows, &lines);
    let changed: Vec<&String> = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: changed-item: "))
        .collect();
    assert_eq!(changed.len(), 1, "{:?}", r.listed);
    assert!(
        changed[0].starts_with("listed: changed-item: answer ")
            && changed[0].contains(" [item 1] [after seq ")
            && changed[0].ends_with(" fields missing to none"),
        "{}",
        changed[0]
    );
    assert!(
        r.moved_line().ends_with(" changed items 1 passes 2"),
        "{}",
        r.moved_line()
    );
}

#[test]
fn without_a_refused_late_hold_no_pairing_moves() {
    let (rows, lines) = late_answer(599);
    let r = check(&rows, &lines);
    assert!(
        !r.listed
            .iter()
            .any(|l| l.starts_with("listed: moved-pairing: ")),
        "{:?}",
        r.listed
    );
}

#[test]
fn a_gap_whose_items_stay_but_whose_fate_changes_after_the_rematch_is_listed() {
    // In the first pass the gap duplicates the turn that holds the late answer, after the rematch
    // nothing holds it: same items (none), another fate.
    let (mut rows, lines) = late_answer(601);
    rows.push(gap_at(3, 4 * DAY - 3, "The harbour lights came on late."));
    let r = check(&rows, &lines);
    let changed: Vec<&String> = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: changed-fate: "))
        .collect();
    assert_eq!(
        changed,
        [
            "listed: changed-fate: Assistant cause refused item 1 [seq 2, time 345595.500] fields answers to wrong",
            "listed: changed-fate: Gap cause dropped late candidate 1 [seq 3, time 345597.500] fields duplicates to none"
        ],
        "{:?}",
        r.listed
    );
}

#[test]
fn a_rematch_starts_fresh_only_the_refused_hold_and_its_row_differ_from_one_pass() {
    // An unrelated unmatched prompt is in both runs: it must show once, and every counter the
    // refusal does not touch equals the run where nothing is refused (599 s).
    let (mut rows, mut lines) = late_answer(601);
    rows.insert(1, at(9, 2, TurnRole::User, "a prompt nobody typed"));
    lines.push(typed("unrelated words", 3));
    let late = check(&rows, &lines);
    let (mut rows, mut lines) = late_answer(599);
    rows.insert(1, at(9, 2, TurnRole::User, "a prompt nobody typed"));
    lines.push(typed("unrelated words", 3));
    let single = check(&rows, &lines);
    // The check line without the two counters the refusal moves: answers matched and wrong.
    let counts = |line: &str| -> Vec<String> {
        let words: Vec<&str> = line.split(' ').collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < words.len() {
            if words[i] == "answers" || words[i] == "wrong" {
                i += 2;
            } else {
                out.push(words[i].to_string());
                i += 1;
            }
        }
        out
    };
    assert_eq!(counts(&late.line()), counts(&single.line()));
    let unrelated = |r: &CheckReport| {
        r.problems
            .iter()
            .filter(|p| p.contains("a prompt nobody typed"))
            .count()
    };
    assert_eq!(
        (unrelated(&late), unrelated(&single)),
        (1, 1),
        "{:?}",
        late.problems
    );
    assert_eq!(
        late.problems.len(),
        single.problems.len() + 1,
        "{:?}",
        late.problems
    );
}

/// The check-line columns of a report, the missing-left-out reasons as `missing-left-out/<reason>`.
fn columns(r: &CheckReport) -> std::collections::BTreeMap<String, i64> {
    let line = r.line();
    let words: Vec<&str> = line.split(' ').collect();
    let mut out = std::collections::BTreeMap::new();
    for pair in words.windows(2) {
        // `answers 3/4`: the matched part is the field, the total does not move.
        let matched = pair[1].split('/').next().unwrap_or_default();
        if let Ok(n) = matched.parse::<i64>() {
            out.insert(pair[0].to_string(), n);
        }
    }
    for (reason, n) in &r.missing_excluded {
        out.insert(format!("missing-left-out/{reason}"), *n as i64);
    }
    out
}

/// Every column change between the run without the refusal (`single`, the late item at 599 s,
/// plus one held-after-file-end per refused row) and the run with it (`late`) is carried by the
/// fields of the refused, moved-pairing, changed-fate and changed-item rows, nothing left over.
fn assert_carried(single: &CheckReport, late: &CheckReport) {
    let mut want = std::collections::BTreeMap::new();
    let (a, b) = (columns(single), columns(late));
    for k in a.keys().chain(b.keys()) {
        let d = b.get(k).unwrap_or(&0) - a.get(k).unwrap_or(&0);
        want.insert(k.clone(), d);
    }
    *want.entry("held-after-file-end".to_string()).or_default() -= refused_late(late).len() as i64;
    let mut got: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for l in &late.listed {
        let Some((_, tail)) = l.rsplit_once(" fields ") else {
            continue;
        };
        let (from, to) = tail.split_once(" to ").unwrap();
        for (side, sign) in [(from, -1), (to, 1)] {
            for k in side.split(',').filter(|k| *k != "none") {
                *got.entry(k.to_string()).or_default() += sign;
            }
        }
    }
    want.retain(|_, v| *v != 0);
    got.retain(|_, v| *v != 0);
    assert_eq!(got, want, "{:?}", late.listed);
}

#[test]
fn the_rows_carry_every_column_change_of_the_rematch_also_repeats_and_item_placed_lines() {
    // Three gaps on two equal answers: after the rematch all three hold the earlier one, its two
    // gap copies are lines at the item, not at an entry.
    let run = |past: i64| {
        let lines = [
            typed("go", 1),
            assistant_text("The tide is out again.", 10),
            typed("next", 20),
            assistant_text("The tide is out again.", 4 * DAY + past),
        ];
        let rows = [
            at(1, 1, TurnRole::User, "go"),
            at(2, 20, TurnRole::User, "next"),
            gap_at(3, 30, "The tide is out again."),
            gap_at(4, 31, "The tide is out again."),
            gap_at(5, 32, "The tide is out again."),
        ];
        check(&rows, &lines)
    };
    let late = run(700);
    assert_carried(&run(599), &late);
    // Each gap that held the late answer in pass 1 moved, not only the last one placed.
    let moved = late
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: moved-pairing: Gap from 3 to 1, cause refused item 3 "))
        .count();
    assert_eq!(moved, 3, "{:?}", late.listed);
    // The late answer held by a turn, two gaps that duplicate it.
    let run = |past: i64| {
        let (mut rows, lines) = late_answer(past);
        rows.push(gap_at(3, 4 * DAY - 3, "The harbour lights came on late."));
        rows.push(gap_at(4, 4 * DAY - 2, "The harbour lights came on late."));
        check(&rows, &lines)
    };
    assert_carried(&run(599), &run(601));
    // The late answer held by two gaps and no turn: its gap copy goes with the refusal.
    let run = |past: i64| {
        let lines = [
            typed("go", 1),
            assistant_text("The harbour lights came on late.", 4 * DAY + past),
        ];
        let rows = [
            at(1, 1, TurnRole::User, "go"),
            gap_at(2, 4 * DAY - 3, "The harbour lights came on late."),
            gap_at(3, 4 * DAY - 2, "The harbour lights came on late."),
        ];
        check(&rows, &lines)
    };
    let (single, late) = (run(599), run(601));
    assert_eq!(single.gap_copies_no_turn, 1, "{}", single.line());
    assert_carried(&single, &late);
}

/// The listed rows of one kind.
fn rows_of<'r>(r: &'r CheckReport, kind: &str) -> Vec<&'r String> {
    r.listed.iter().filter(|l| l.starts_with(kind)).collect()
}

#[test]
fn a_turn_that_loses_a_refused_call_or_prompt_names_tools_or_prompts_in_its_fields() {
    let lines = [
        typed("go", 1),
        bash("t1", "make lanterns", 4 * DAY + 700),
        tool_result("t1", 4 * DAY + 701),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 4 * DAY - 5, TurnRole::Tool, "Bash(make lanterns)"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(
        rows_of(&r, "listed: changed-fate: "),
        ["listed: changed-fate: Tool cause refused item 1 [seq 2, time 345595.500] fields tools to wrong"],
        "{:?}",
        r.listed
    );
    let lines = [typed("go", 1), typed("one more pass", 4 * DAY + 700)];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 4 * DAY - 5, TurnRole::User, "one more pass"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(
        rows_of(&r, "listed: changed-fate: "),
        ["listed: changed-fate: User cause refused item 1 [seq 2, time 345595.500] fields prompts to wrong"],
        "{:?}",
        r.listed
    );
}

#[test]
fn a_group_row_that_loses_two_refused_calls_names_tools_twice() {
    let lines = [
        typed("go", 1),
        bash("t1", "make lanterns", 4 * DAY + 700),
        tool_result("t1", 4 * DAY + 701),
        bash("t2", "make kites", 4 * DAY + 702),
        tool_result("t2", 4 * DAY + 703),
    ];
    let rows = [
        at(1, 1, TurnRole::User, "go"),
        at(2, 4 * DAY - 5, TurnRole::Tool, "Ran 2 shell commands"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(
        rows_of(&r, "listed: changed-fate: "),
        ["listed: changed-fate: Tool cause refused item 1,3 [seq 2, time 345595.500] fields tools,tools to wrong"],
        "{:?}",
        r.listed
    );
}

#[test]
fn a_gap_that_carries_the_text_of_an_item_without_holding_it_is_no_pairing() {
    // Gap 4 draws only the end of the answer: it keeps the text, it holds nothing.
    let run = |past: i64| {
        let text = "The tide is out again and the boats lie on the sand.";
        let lines = [
            typed("go", 1),
            assistant_text(text, 10),
            typed("next", 20),
            assistant_text(text, 4 * DAY + past),
        ];
        let rows = [
            at(1, 1, TurnRole::User, "go"),
            at(2, 20, TurnRole::User, "next"),
            gap_at(3, 30, text),
            gap_at(4, 31, "the boats lie on the sand."),
        ];
        check(&rows, &lines)
    };
    let late = run(700);
    assert_eq!(
        rows_of(&late, "listed: moved-pairing: "),
        ["listed: moved-pairing: Gap from 3 to 1, cause refused item 3 [seq 3, time 30.500] fields none to none"],
        "{:?}",
        late.listed
    );
    assert_carried(&run(599), &late);
}
