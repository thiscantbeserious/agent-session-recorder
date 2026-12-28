//! Integration tests for `--check` of drawn thinking (ADR 8, decision 41): a white `⏺` text stays
//! an `assistant` turn. When no text part holds it, one contiguous word run of ONE thinking block
//! between the same two prompts does, counted apart as `answers-from-thinking`.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, CheckReport};
use agr::transcript::{Entry, TurnRole};
use serde_json::json;

const END_MS: i64 = START_MS + 600_000;

fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
    check_against(entries, &lines.concat(), START_MS, END_MS).unwrap()
}

fn thinking_block(text: &str, secs: i64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "assistant", "stop_reason": "end_turn",
        "content": [{"type": "thinking", "thinking": text, "signature": "x"}]}})
    )
}

fn user(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::User, text)
}

fn answer(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::Assistant, text)
}

fn thinking(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::Thinking, text)
}

const PLAN: &str = "Stage 57 next, pattern delete is risky, so a pair review follows it.";

#[test]
fn assistant_turn_matches_thinking_run_counted_separately() {
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let r = check(&[user("go"), answer(PLAN)], &lines);
    assert_eq!(r.wrong, 0, "{} {:?}", r.line(), r.problems);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 1);
}

#[test]
fn a_run_with_cut_first_and_last_words_matches() {
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let drawn = "ge 57 next, pattern delete is risky, so a pair rev";
    let r = check(&[user("go"), answer(drawn)], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 1);
}

#[test]
fn an_answer_text_that_a_part_holds_is_not_counted_from_thinking() {
    let lines = [
        typed("go", 1),
        thinking_block(PLAN, 2),
        assistant_text(PLAN, 3),
    ];
    let r = check(&[user("go"), answer(PLAN)], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn thinking_run_across_two_blocks_is_wrong() {
    let lines = [
        typed("go", 1),
        thinking_block("alpha beta gamma", 2),
        thinking_block("delta epsilon zeta", 3),
    ];
    let r = check(&[user("go"), answer("beta gamma delta epsilon")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn thinking_words_out_of_order_is_wrong() {
    let lines = [typed("go", 1), thinking_block("alpha beta gamma delta", 2)];
    let r = check(&[user("go"), answer("gamma beta alpha")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn a_word_skipped_inside_the_run_is_wrong() {
    let lines = [typed("go", 1), thinking_block("alpha beta gamma delta", 2)];
    let r = check(&[user("go"), answer("alpha gamma delta")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn thinking_block_of_other_prompt_span_is_wrong() {
    let lines = [
        typed("first", 1),
        assistant_text("done with the first", 2),
        typed("second", 3),
        thinking_block(PLAN, 4),
    ];
    let r = check(&[user("first"), answer(PLAN), user("second")], &lines);
    assert!(r.wrong >= 1, "{:?}", r.problems);
    assert!(r.problems.iter().any(|p| p.contains("another prompt span")));
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn second_turn_on_same_thinking_block_is_duplicate() {
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let r = check(&[user("go"), answer(PLAN), answer(PLAN)], &lines);
    assert_eq!(r.wrong + r.duplicates, 1, "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 1);
}

#[test]
fn made_up_text_is_still_wrong() {
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let r = check(
        &[user("go"), answer("Stage 99 is next and it is safe.")],
        &lines,
    );
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn a_thinking_turn_matches_its_block_like_before() {
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let r = check(&[user("go"), thinking(PLAN)], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn a_thinking_block_that_is_not_drawn_is_not_missing() {
    let lines = [
        typed("go", 1),
        thinking_block(PLAN, 2),
        assistant_text("done here", 3),
    ];
    let r = check(&[user("go"), answer("done here")], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn thinking_between_two_calls_keeps_them_one_run() {
    let lines = [
        typed("go", 1),
        bash("t1", "make a", 2),
        tool_result("t1", 3),
        thinking_block(PLAN, 4),
        bash("t2", "make b", 5),
        tool_result("t2", 6),
    ];
    let group = Entry::turn(0, 0, TurnRole::Tool, "Ran 2 shell commands");
    let r = check(&[user("go"), group], &lines);
    assert_eq!(r.wrong, 0, "{} {:?}", r.line(), r.problems);
}

#[test]
fn white_dot_thinking_text_stays_assistant() {
    use crate::helpers::claude_rows::{kinds, parse, plain, white};
    use agr::transcript::BlockKind;
    // The screen draws thinking text like an answer, with a spinner row under it.
    let rows = [
        white("⏺ Stage 57 next."),
        plain(""),
        plain("· Pontificating… (1m 11s · ↓ 389 tokens)"),
    ];
    assert_eq!(
        kinds(&parse(&rows)),
        vec![(BlockKind::Assistant, "Stage 57 next.")]
    );
}

#[test]
fn an_invented_one_word_answer_in_a_thinking_block_is_wrong() {
    let lines = [typed("go", 1), thinking_block("this is done for now", 2)];
    for drawn in ["done", "Done."] {
        let r = check(&[user("go"), answer(drawn)], &lines);
        assert_eq!(r.wrong, 1, "{drawn}: {:?}", r.problems);
        assert_eq!(r.answers_from_thinking, 0);
    }
}

#[test]
fn an_invented_two_word_answer_that_is_only_fragments_of_a_block_is_wrong() {
    // `is it` is the end of `this` and the start of `item`.
    let lines = [typed("go", 1), thinking_block("check this item now", 2)];
    let r = check(&[user("go"), answer("is it")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn a_run_of_two_whole_words_is_too_short_for_an_answer_from_thinking() {
    let lines = [typed("go", 1), thinking_block("check this item now", 2)];
    let r = check(&[user("go"), answer("this item")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn a_short_thinking_turn_still_matches_its_block() {
    // The screen proved it is thinking, only the answer rule needs length.
    let lines = [typed("go", 1), thinking_block("check this item now", 2)];
    let r = check(&[user("go"), thinking("this item")], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_prompt_queued_while_the_agent_worked_does_not_end_the_span_of_a_thinking_block() {
    // The user typed a prompt while the agent worked, the transcript records it when the turn
    // absorbs it, before the thinking block the screen drew earlier.
    let lines = [
        typed("go", 1),
        queued("one more thing", 2),
        thinking_block(PLAN, 3),
    ];
    let r = check(&[user("go"), answer(PLAN)], &lines);
    assert_eq!(r.wrong, 0, "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 1);
}

#[test]
fn a_typed_prompt_between_is_still_another_span() {
    let lines = [
        typed("go", 1),
        typed("a second prompt", 2),
        thinking_block(PLAN, 3),
    ];
    let r = check(&[user("go"), answer(PLAN)], &lines);
    assert_eq!(r.answers_from_thinking, 0);
    assert!(r.wrong >= 1, "{:?}", r.problems);
}

#[test]
fn an_answer_with_one_whole_word_between_two_cut_ones_is_wrong() {
    let lines = [typed("go", 1), thinking_block("we run the tests now", 2)];
    let r = check(&[user("go"), answer("n the t")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
    assert_eq!(r.answers_from_thinking, 0);
}

#[test]
fn an_answer_of_whole_words_at_the_edges_of_its_run_is_from_thinking() {
    let lines = [typed("go", 1), thinking_block("we run the tests now", 2)];
    let r = check(&[user("go"), answer("we run the tests")], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 1);
}

#[test]
fn a_thinking_block_before_the_last_prompt_is_of_another_span() {
    // The cursor is past `next`, the drawn answer is only in the thinking block of `go`: no
    // plan takes it, so it is out of order, which counts as wrong.
    let lines = [typed("go", 1), thinking_block(PLAN, 2), typed("next", 3)];
    let r = check(&[user("go"), user("next"), answer(PLAN)], &lines);
    assert_eq!(r.wrong, 1, "{} {:?}", r.line(), r.problems);
    assert_eq!(r.answers_from_thinking, 0, "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_gap_with_part_of_a_thinking_run_leaves_the_block_to_the_turn() {
    // R.10.1a RED i: the gap draws a share of the block, so it holds nothing, and the later
    // answer turn with the whole run pairs the block through the thinking fallback.
    let lines = [typed("go", 1), thinking_block(PLAN, 2)];
    let gap = Entry::unclassified(0, 0, "pattern delete is risky, so a pair");
    let r = check(&[user("go"), gap, answer(PLAN)], &lines);
    assert_eq!(r.answers_from_thinking, 1, "{} {:?}", r.line(), r.problems);
    assert_eq!(r.wrong, 0, "{:?}", r.problems);
}
