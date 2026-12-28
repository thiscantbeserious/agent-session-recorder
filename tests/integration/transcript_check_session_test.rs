//! `--check` never lets a row hold a transcript item that was drawn before the item's session
//! started (PLAN P1d): the session start is the earliest stamped line of its `sessionId`, a
//! candidate any of whose items starts later than the row's draw time is dropped.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, CheckReport};
use agr::transcript::{Entry, TurnRole};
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
