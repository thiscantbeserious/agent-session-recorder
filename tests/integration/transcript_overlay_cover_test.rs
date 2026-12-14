//! Integration tests for rows the agent draws over (the pill inside a row) in the scroll strip
//! (ADR 6.3, decision 40): such a row is compared on the words it still shows, and a row with
//! other words at the same place never overwrites the earlier one.

use super::transcript_overlay_scroll_test::{pill, run};
use super::transcript_overlay_test::{cast, page, shaded};
use crate::helpers::claude_cast::*;

fn over(words: &str) -> String {
    format!("{words} {}\r\n", shaded("1 new message (click) ↓"))
}

#[test]
fn a_drawn_over_row_with_other_text_at_the_same_place_keeps_the_earlier_text() {
    // Both frames draw the pill into the bottom row, each over other words: the second frame
    // must not overwrite the first frame's words in the strip.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            over("first words"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            over("other words"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains("first words")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("other words")), "{texts:?}");
}

#[test]
fn a_plain_row_over_an_earlier_drawn_over_row_with_other_words_keeps_the_earlier_words() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            over("first words"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("b"),
            "other words\r\n".to_string(),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains("first words")), "{texts:?}");
}

#[test]
fn a_drawn_over_row_over_an_earlier_plain_row_with_other_words_keeps_its_words() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            "first words\r\n".to_string(),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("oldest"),
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            over("other words"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains("other words")), "{texts:?}");
}

const GREY: &str = "\x1b[38;2;153;153;153m";

/// A running call: its label row, then the command it runs.
fn running(label: &str) -> String {
    format!("{GREY}⏺{RESET} {label}\r\n  ⎿  $ lsof -i :8080\r\n")
}

#[test]
fn a_new_label_over_a_placed_label_with_the_same_command_is_never_dropped() {
    // The placed page runs `Finding the config entries`. The user scrolls up (the pill hides the
    // command) and back down: the same command now runs under another label.
    let new_label = "Checking which process holds the port";
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            running("Finding the config entries"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            format!("{GREY}⏺{RESET} Finding the config entries\r\n"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), running(new_label), pill()],
    );
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("done")]);
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains(new_label)), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Finding the config entries")),
        "{texts:?}"
    );
}

#[test]
fn a_new_label_in_the_first_frame_over_a_placed_label_is_never_dropped() {
    let new_label = "Checking which process holds the port";
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            running("Finding the config entries"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            running(new_label),
            pill(),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("done")]);
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains(new_label)), "{texts:?}");
}

#[test]
fn a_pill_the_row_text_does_not_hold_as_shaded_compares_the_whole_row() {
    // The shaded cells say the pill, but the row text spells it otherwise: nothing says which
    // words are the row's own, so all of them are compared, never none.
    use agr::transcript::claude::Claude;
    use agr::transcript::{Agent, Row};
    let mut row = Row::new("first words 1 new  message (click) ↓", Default::default());
    row.shaded = "1 new message (click) ↓".to_string();
    assert_eq!(
        Claude.drawn_over(&row),
        Some((row.text.clone(), String::new()))
    );
}

#[test]
fn a_pill_inside_a_row_keeps_the_words_after_it() {
    // The pill can sit inside a row (`0to8p4v` at 5512.2 s), the words after it are the row's
    // too: a later row that only begins like it must not overwrite them.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            format!("first words {} tail\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("b"),
            "first words other\r\n".to_string(),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    assert!(texts.iter().any(|t| t.contains("tail")), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("first words other")),
        "{texts:?}"
    );
}

#[test]
fn a_pill_inside_a_row_fits_the_row_it_was_drawn_over() {
    // The same row with and without the pill inside it is one row: no restart, no second gap.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            format!("first {} tail\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("b"),
            "first words in the tail\r\n".to_string(),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    let older = texts.iter().filter(|t| t.starts_with("Gap:older@")).count();
    assert_eq!(older, 1, "{texts:?}");
    assert!(
        texts
            .iter()
            .all(|t| !t.contains("first ") || t.contains("first words in the tail")),
        "{texts:?}"
    );
}

/// The words only the other row showed at a place must be in the output.
fn keeps(frames: &[Vec<String>], words: &str) {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("a"), answer("b")]);
    for f in frames {
        page(&mut c, 1.0, f);
    }
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("ok")],
    );
    let texts = run(&c);
    assert!(
        texts.iter().any(|t| t.contains(words)),
        "{words}: {texts:?}"
    );
}

fn above() -> Vec<String> {
    vec![answer("older"), user("hello"), answer("a"), answer("b")]
}

#[test]
fn a_drawn_over_row_with_more_words_before_the_pill_does_not_hide_the_words_after_it() {
    let tail = format!("first {} tail\r\n", shaded("1 new message (click) ↓"));
    keeps(
        &[
            [above(), vec![over("first words here")]].concat(),
            [above(), vec![tail]].concat(),
        ],
        "tail",
    );
}

#[test]
fn a_drawn_over_row_that_shows_more_than_an_earlier_plain_row_keeps_its_words() {
    let first = [above(), vec!["first\r\n".to_string(), pill()]].concat();
    let next = [vec![answer("oldest")], above(), vec![over("first words")]].concat();
    keeps(&[first, next], "first words");
}

#[test]
fn a_plain_row_that_shows_less_than_an_earlier_drawn_over_row_keeps_its_words() {
    let first = [above(), vec![over("first words")]].concat();
    let next = [above()[1..].to_vec(), vec!["first\r\n".to_string(), pill()]].concat();
    keeps(&[first, next], "first words");
}
