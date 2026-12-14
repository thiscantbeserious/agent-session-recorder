//! The sticky header of an inline recording: when a tall frame is scrolled inside an answer,
//! Claude Code draws the first row of the prompt of that answer on the top row, in the dimmed
//! style (grey 80 on the prompt background) that no submitted prompt has. It is the same prompt
//! shown again, never a second turn.

use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert;
use tempfile::TempDir;

const STICKY: &str = "\x1b[38;2;80;80;80m\x1b[48;2;55;55;55m";

fn run(cast: &Cast) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    shape(&convert(&cast.write(dir.path(), "t.cast")).unwrap())
}

/// A prompt of two rows, the answer, and later the header of that prompt on the top row.
fn with_header(header: &str, style: &str) -> Cast {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("first line of it"));
    cast.out(0.1, "  second line of it\r\n");
    cast.out(1.0, answer("Done."));
    cast.out(1.0, lines(10));
    cast.out(1.0, format!("{style}❯ {header}{RESET}\r\n"));
    cast.out(1.0, answer("More."));
    cast.out(1.0, lines(10));
    cast
}

#[test]
fn a_sticky_header_with_the_first_row_of_a_kept_prompt_is_no_second_turn() {
    let got = run(&with_header("first line of it", STICKY));
    let users: Vec<&String> = got.iter().filter(|s| s.starts_with("User:")).collect();
    assert_eq!(users.len(), 1, "{got:?}");
    assert!(
        users[0].contains("first line of it\nsecond line of it"),
        "{got:?}"
    );
}

#[test]
fn a_sticky_header_that_is_no_start_of_a_kept_prompt_stays_a_turn() {
    let got = run(&with_header("something else entirely", STICKY));
    assert_eq!(
        got.iter().filter(|s| s.starts_with("User:")).count(),
        2,
        "{got:?}"
    );
}

#[test]
fn a_prompt_typed_again_in_the_submitted_style_stays_a_turn() {
    let got = run(&with_header(
        "first line of it",
        "\x1b[38;2;153;153;153m\x1b[48;2;55;55;55m",
    ));
    assert_eq!(
        got.iter().filter(|s| s.starts_with("User:")).count(),
        2,
        "{got:?}"
    );
}

#[test]
fn a_header_equal_to_the_first_row_of_an_older_prompt_stays_a_turn() {
    // The header pins the latest kept prompt, `second prompt`, and `first line of it` is the
    // first row of an older one.
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("first line of it"));
    cast.out(0.1, "  second line of it\r\n");
    cast.out(1.0, answer("Done."));
    cast.out(1.0, user("second prompt"));
    cast.out(1.0, answer("More."));
    cast.out(1.0, lines(10));
    cast.out(1.0, format!("{STICKY}❯ first line of it{RESET}\r\n"));
    cast.out(1.0, answer("Again."));
    cast.out(1.0, lines(10));
    let got = run(&cast);
    assert_eq!(
        got.iter().filter(|s| s.starts_with("User:")).count(),
        3,
        "{got:?}"
    );
}
