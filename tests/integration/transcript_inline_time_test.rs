//! Integration tests for inline row times (ADR 6.6) and scrolls that are not rows.

use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::{convert, convert_report};
use tempfile::TempDir;

fn run(cast: &Cast) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    shape(&convert(&cast.write(dir.path(), "t.cast")).unwrap())
}

#[test]
fn inline_time_is_final_text_not_scroll_off() {
    let mut cast = Cast::new(40, 6);
    cast.out(1.0, user("q"));
    cast.out(4.0, lines(8));
    assert_eq!(run(&cast), vec!["User:q@1000"]);
}

#[test]
fn inline_row_rewritten_takes_last_change() {
    let mut cast = Cast::new(40, 6);
    cast.out(1.0, "\x1b[38;2;80;80;80m\x1b[48;2;55;55;55m❯ draft");
    cast.out(1.0, format!("\r\x1b[2K{}", user("final")));
    cast.out(3.0, lines(8));
    assert_eq!(run(&cast), vec!["User:final@2000"]);
}

#[test]
fn inline_row_written_and_scrolled_in_one_event() {
    let mut cast = Cast::new(40, 6);
    cast.out(3.0, format!("{}{}{}", user("a"), answer("b"), lines(8)));
    assert_eq!(run(&cast), vec!["User:a@3000", "Assistant:b@3000"]);
}

#[test]
fn inline_rows_on_screen_at_end_take_the_time_of_their_final_text() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("q"));
    cast.out(8.0, footer(40));
    assert_eq!(run(&cast), vec!["User:q@1000"]);
}

#[test]
fn partial_region_scroll_is_not_a_row() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("keep"));
    cast.out(
        1.0,
        format!(
            "\x1b[3;5r\x1b[5;1H{}{}\x1b[r\x1b[6;1H",
            answer("hidden"),
            lines(4)
        ),
    );
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let got = convert_report(&cast.write(dir.path(), "p.cast")).unwrap();
    let texts: Vec<&str> = got.entries.iter().map(|e| e.text().unwrap()).collect();
    assert_eq!(texts, vec!["keep"]);
    assert!(got.report.scrolled_partial > 0);
}
