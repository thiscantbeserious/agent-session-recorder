//! Integration tests for the pre-start proof of `missing` by a shared head (ADR decision 59).

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against_full, CheckReport};
use agr::transcript::{Entry, TurnRole};

const END_MS: i64 = START_MS + 600_000;

fn check(entries: &[Entry], lines: &[String], screen: &str) -> CheckReport {
    check_against_full(entries, &lines.concat(), START_MS, END_MS, &[], screen).unwrap()
}

fn user(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::User, text)
}

/// Three old messages that start alike, then one typed in the recording.
fn three_alike() -> Vec<String> {
    vec![
        typed("a message from the team lead\nfirst body", -300),
        typed("a message from the team lead\nsecond body", -200),
        typed("a message from the team lead\nthird body", -100),
        typed("go", 1),
    ]
}

#[test]
fn a_drawn_head_that_three_items_share_proves_one_of_them() {
    // Running and finished forms of one row are still one drawn head.
    let screen = "❯ a message from the team lead\n> a message from the team lead (2s)\n❯ go";
    let r = check(&[user("go")], &three_alike(), screen);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert_eq!(r.pre_start_unproven, 2);
}

#[test]
fn a_shared_head_held_by_an_output_line_proves_nothing() {
    let lines = [
        typed("the same old message, sent three times", -300),
        typed("the same old message, sent three times", -200),
        typed("the same old message, sent three times", -100),
        typed("go", 1),
    ];
    let screen = "❯ the same old message, sent three times\n❯ go";
    // A gap holds the row as one of its lines, and pairs with none of the three items.
    let held = Entry::unclassified(0, 0, "a row above\nthe same old message, sent three times");
    let r = check(&[held, user("go")], &lines, screen);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.pre_start_unproven, 3);
}

#[test]
fn a_call_head_is_the_tool_and_its_whole_first_argument() {
    // The first 30 characters of two paths are equal, the whole paths are not.
    let lines = [
        bash(
            "t1",
            "cat /home/me/projects/some-long-folder/alpha.txt",
            -200,
        ),
        bash(
            "t2",
            "cat /home/me/projects/some-long-folder/beta.txt",
            -100,
        ),
        typed("go", 1),
    ];
    let screen = "⏺ Bash(cat /home/me/projects/some-long-folder/alpha.txt)\n❯ go";
    let r = check(&[user("go")], &lines, screen);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert_eq!(r.pre_start_unproven, 1);
    assert!(
        r.problems.iter().any(|p| p.contains("alpha")),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_prompt_wrapped_on_screen_stays_unproven_until_the_check_has_widths() {
    let lines = [
        typed(
            "an old prompt whose first line the screen wrapped onto two rows",
            -100,
        ),
        typed("go", 1),
    ];
    let screen = "❯ an old prompt whose first line the screen\n  wrapped onto two rows\n❯ go";
    let r = check(&[user("go")], &lines, screen);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.pre_start_unproven, 1);
}

const CONTINUED: &str =
    "This session is being continued from a previous conversation that ran out of context.";

/// A run, then a continued session that repeats it after its continuation prompt.
fn repeated_run() -> Vec<String> {
    vec![
        typed("start the work", 1),
        assistant_text("All tests pass and every test name is present.", 2),
        typed("should we trigger another review round", 3),
        typed(CONTINUED, 10),
        assistant_text("All tests pass and every test name is present.", 11),
        typed("should we trigger another review round", 12),
    ]
}

fn missing_of(r: &CheckReport, what: &str) -> usize {
    r.problems
        .iter()
        .filter(|p| p.starts_with("missing:") && p.to_lowercase().contains(what))
        .count()
}

#[test]
fn a_repeated_run_drawn_twice_pairs_each_copy_in_order() {
    // The output holds the answer as a turn and, once a turn is past the continuation, again
    // as a gap: the gap is the repeat, not a duplicate.
    let entries = [
        user("start the work"),
        Entry::turn(
            0,
            0,
            TurnRole::Assistant,
            "All tests pass and every test name is present.",
        ),
        user("should we trigger another review round"),
        user(CONTINUED),
        user("should we trigger another review round"),
        Entry::unclassified(0, 0, "All tests pass and every test name is present."),
    ];
    let r = check(&entries, &repeated_run(), "");
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.continued_repeat, 1, "{:?}", r.problems);
    assert_eq!(missing_of(&r, "all tests pass"), 0, "{:?}", r.problems);
    assert_eq!(
        missing_of(&r, "another review round"),
        0,
        "{:?}",
        r.problems
    );
}

#[test]
fn a_gap_after_the_cursor_pairs_the_repeat_and_not_the_earlier_copy() {
    // The earlier answer is in no turn, the gap comes after the repeat's place: in order it is
    // the repeat, so the earlier copy is the one missing.
    let entries = [
        user("start the work"),
        user("should we trigger another review round"),
        user("should we trigger another review round"),
        Entry::unclassified(0, 0, "All tests pass and every test name is present."),
    ];
    let r = check(&entries, &repeated_run(), "");
    let at = |what: &str| {
        r.coverage
            .iter()
            .find(|l| l.contains(what) && l.contains("\"how\":\"gap\""))
            .cloned()
    };
    let gap = at("all tests pass").unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&gap).unwrap_or_default();
    assert_eq!(v["at"], 4, "{:?}", r.coverage);
}

#[test]
fn a_repeat_the_output_does_not_hold_stays_missing() {
    let entries = [
        user("start the work"),
        Entry::turn(
            0,
            0,
            TurnRole::Assistant,
            "All tests pass and every test name is present.",
        ),
        user("should we trigger another review round"),
    ];
    let r = check(&entries, &repeated_run(), "");
    assert_eq!(missing_of(&r, "all tests pass"), 1, "{:?}", r.problems);
    assert_eq!(
        missing_of(&r, "another review round"),
        1,
        "{:?}",
        r.problems
    );
}

#[test]
fn a_copy_after_a_continuation_that_mirrors_no_run_is_no_repeat() {
    // Same answer text later, but nothing around it repeats the earlier run: no evidence.
    let lines = [
        typed("start the work", 1),
        assistant_text("All tests pass and every test name is present.", 2),
        typed("should we trigger another review round", 3),
        typed(CONTINUED, 10),
        typed("something new entirely", 11),
        assistant_text("All tests pass and every test name is present.", 12),
        typed("and another new thing", 13),
    ];
    let entries = [
        user("start the work"),
        user("should we trigger another review round"),
        user("something new entirely"),
        user("and another new thing"),
        Entry::unclassified(0, 0, "All tests pass and every test name is present."),
    ];
    let r = check(&entries, &lines, "");
    let gap = r
        .coverage
        .iter()
        .find(|l| l.contains("all tests pass") && l.contains("\"how\":\"gap\""))
        .cloned()
        .unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&gap).unwrap_or_default();
    assert_eq!(v["at"], 1, "{:?}", r.coverage);
}

const ANSWER: &str = "All tests pass and every test name is present.";
const ASK: &str = "should we trigger another review round";

/// The output after its cursor passed every copy, then one gap per text of `gaps`.
fn with_gaps(turns: &[Entry], gaps: &[&str]) -> Vec<Entry> {
    let mut out = turns.to_vec();
    out.extend(gaps.iter().map(|g| Entry::unclassified(0, 0, g)));
    out
}

fn answer() -> Entry {
    Entry::turn(0, 0, TurnRole::Assistant, ANSWER)
}

#[test]
fn without_a_continuation_an_item_drawn_twice_stays_a_duplicate() {
    // The run is in the transcript twice, mirrored, but no continuation prompt sits between.
    let lines = [
        typed("start the work", 1),
        assistant_text(ANSWER, 2),
        typed(ASK, 3),
        typed("something else", 4),
        assistant_text(ANSWER, 5),
        typed(ASK, 6),
    ];
    let turns = [
        user("start the work"),
        answer(),
        user(ASK),
        user("something else"),
        user(ASK),
    ];
    let r = check(&with_gaps(&turns, &[ANSWER]), &lines, "");
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
    assert_eq!(r.continued_repeat, 0, "{:?}", r.problems);
}

#[test]
fn neighbours_that_match_two_earlier_copies_give_no_repeat() {
    let lines = [
        typed("start the work", 1),
        assistant_text(ANSWER, 2),
        typed(ASK, 3),
        typed("something else", 4),
        assistant_text(ANSWER, 5),
        typed(ASK, 6),
        typed(CONTINUED, 10),
        assistant_text(ANSWER, 11),
        typed(ASK, 12),
    ];
    let turns = [
        user("start the work"),
        answer(),
        user(ASK),
        user("something else"),
        answer(),
        user(ASK),
        user(CONTINUED),
        user(ASK),
    ];
    let r = check(&with_gaps(&turns, &[ANSWER]), &lines, "");
    assert_eq!(r.continued_repeat, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn a_repeat_drawn_twice_is_one_repeat_and_one_duplicate() {
    let turns = [
        user("start the work"),
        answer(),
        user(ASK),
        user(CONTINUED),
        user(ASK),
    ];
    let once = check(&with_gaps(&turns, &[ANSWER]), &repeated_run(), "");
    assert_eq!(once.continued_repeat, 1, "{:?}", once.problems);
    assert_eq!(once.duplicates, 0, "{:?}", once.problems);
    assert!(
        once.line().ends_with("continued-repeat 1"),
        "{}",
        once.line()
    );
    let twice = check(&with_gaps(&turns, &[ANSWER, ANSWER]), &repeated_run(), "");
    assert_eq!(twice.continued_repeat, 1, "{:?}", twice.problems);
    assert_eq!(twice.duplicates, 1, "{:?}", twice.problems);
}

#[test]
fn a_copy_whose_neighbours_differ_from_the_earlier_copy_is_no_repeat() {
    let lines = [
        typed("start the work", 1),
        assistant_text(ANSWER, 2),
        typed(ASK, 3),
        typed(CONTINUED, 10),
        typed("something new entirely", 11),
        assistant_text(ANSWER, 12),
        typed("and another new thing", 13),
    ];
    let turns = [
        user("start the work"),
        answer(),
        user(ASK),
        user(CONTINUED),
        user("something new entirely"),
        user("and another new thing"),
    ];
    let r = check(&with_gaps(&turns, &[ANSWER]), &lines, "");
    assert_eq!(r.continued_repeat, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn a_duplicate_gap_before_the_continuation_stays_a_duplicate() {
    // Converter redraws the earlier answer as a gap right after its turn: a real duplicate.
    let entries = [
        user("start the work"),
        answer(),
        Entry::unclassified(0, 0, ANSWER),
        user(ASK),
        user(CONTINUED),
        answer(),
        user(ASK),
    ];
    let r = check(&entries, &repeated_run(), "");
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn a_duplicate_gap_before_the_continuation_never_hides_a_lost_repeat() {
    // Same duplicate, and the repeat after the continuation was never emitted: a real loss.
    let entries = [
        user("start the work"),
        answer(),
        Entry::unclassified(0, 0, ANSWER),
        user(ASK),
        user(CONTINUED),
        user(ASK),
    ];
    let r = check(&entries, &repeated_run(), "");
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
    assert_eq!(missing_of(&r, "all tests pass"), 1, "{:?}", r.problems);
}

#[test]
fn without_a_continuation_a_redrawn_answer_is_a_duplicate() {
    // Control: no continuation prompt, the same output counts one duplicate.
    let lines = vec![
        typed("start the work", 1),
        assistant_text(ANSWER, 2),
        typed(ASK, 3),
        typed("plain new prompt here", 10),
        assistant_text(ANSWER, 11),
        typed(ASK, 12),
    ];
    let entries = [
        user("start the work"),
        answer(),
        Entry::unclassified(0, 0, ANSWER),
        user(ASK),
        user("plain new prompt here"),
        answer(),
        user(ASK),
    ];
    let r = check(&entries, &lines, "");
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn without_a_continuation_a_lost_second_answer_is_missing() {
    let lines = vec![
        typed("start the work", 1),
        assistant_text(ANSWER, 2),
        typed(ASK, 3),
        typed("plain new prompt here", 10),
        assistant_text(ANSWER, 11),
        typed(ASK, 12),
    ];
    let entries = [
        user("start the work"),
        answer(),
        Entry::unclassified(0, 0, ANSWER),
        user(ASK),
        user("plain new prompt here"),
        user(ASK),
    ];
    let r = check(&entries, &lines, "");
    assert_eq!(r.duplicates, 1);
    assert_eq!(missing_of(&r, "all tests pass"), 1, "{:?}", r.problems);
}

#[test]
fn a_gap_past_the_continuation_takes_the_repeat() {
    // The 4d shape: a turn after the continuation moves the cursor past it, then the gap.
    let entries = [
        user("start the work"),
        answer(),
        user(ASK),
        user(ASK),
        Entry::unclassified(0, 0, ANSWER),
    ];
    let r = check(&entries, &repeated_run(), "");
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(missing_of(&r, "all tests pass"), 0, "{:?}", r.problems);
    assert_eq!(r.continued_repeat, 1);
}
