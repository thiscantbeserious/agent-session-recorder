//! Integration tests for `--check` of answers whose long words the terminal broke at the width:
//! the pieces are drawn as words on two rows, the first as wide as the terminal, and join to the
//! one word of the transcript. Two real words never join.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against_full, CheckReport};
use agr::transcript::{Entry, TurnRole};

const END_MS: i64 = START_MS + 600_000;

/// `widths` are the terminal widths of the recording, the rows hold the text without its 2 columns.
fn check(drawn: &str, part: &str, widths: &[usize]) -> CheckReport {
    let lines = [typed("go", 1), assistant_text(part, 2)].concat();
    let entries = [
        Entry::turn(0, 0, TurnRole::User, "go"),
        Entry::turn(0, 0, TurnRole::Assistant, drawn),
    ];
    check_against_full(&entries, &lines, START_MS, END_MS, widths, "").unwrap()
}

#[test]
fn a_word_broken_at_the_width_matches() {
    let r = check(
        "see https://git.example.com/my-platf\norm/tools here",
        "see https://git.example.com/my-platform/tools here",
        &[38],
    );
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_word_broken_in_three_pieces_matches() {
    let r = check(
        "aaaaaaaaaa\nbbbbbbbbbb\ncccccccccc\ntail",
        "aaaaaaaaaabbbbbbbbbbcccccccccc tail",
        &[12],
    );
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn two_real_words_on_rows_that_are_not_at_the_width_never_join() {
    // `in` and `to` are two words, the text says `into`.
    let r = check("so in\nto the house", "so into the house", &[80]);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn two_real_words_on_a_row_at_the_width_join_only_when_the_text_has_the_one_word() {
    // The row is at the width, the text has `in to` as two words, nothing to join.
    let r = check("so in\nto the house", "so in to the house", &[7]);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_blank_row_between_the_pieces_stops_the_join() {
    let r = check("so in\n\nto the house", "so into the house", &[7]);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn pieces_that_do_not_join_to_a_word_are_wrong() {
    let r = check(
        "see https://git.example.com/my-platf\norm/tools there",
        "see https://git.example.com/my-platform/tools here",
        &[38],
    );
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn without_the_widths_nothing_joins() {
    let r = check(
        "see https://git.example.com/my-platf\norm/tools here",
        "see https://git.example.com/my-platform/tools here",
        &[],
    );
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}
