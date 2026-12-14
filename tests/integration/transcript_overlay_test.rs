//! Integration tests for overlay pages (ADR 6.3): the pill, the page that is skipped, and the rows
//! that must not vanish with it.

use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::{convert_report, Role};
use tempfile::TempDir;

const COLS: usize = 40;
const ROWS: usize = 16;

pub fn cast() -> Cast {
    let mut cast = Cast::new(COLS as u32, ROWS as u32);
    cast.out(0.1, "\x1b[?1049h");
    cast
}

pub fn page(cast: &mut Cast, delay: f64, parts: &[String]) {
    cast.out(delay, frame(COLS, ROWS, &rows(parts)));
}

/// The pill is drawn white on the dark prompt background (55,55,55), measured on 0tp7s8a.
pub fn shaded(pill: &str) -> String {
    format!("\x1b[48;2;55;55;55m{pill}\x1b[49m")
}

#[test]
fn overlay_page_is_skipped() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older rows"),
            format!("{}\r\n", shaded("Jump to bottom (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "overlay.cast")).unwrap();
    // The two turns stay, the rows of the last page, an overlay, are kept as gaps (decision 40).
    let turns = got.entries.iter().filter(|e| e.role() != Role::Gap).count();
    assert_eq!(turns, 2);
    assert_eq!(got.entries.len(), 3);
    assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1));
}

#[test]
fn an_answer_that_says_jump_to_bottom_is_not_an_overlay() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("Press Jump to bottom to go down."),
            answer("Next."),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "say.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), None);
    assert_eq!(got.entries.len(), 3);
}

#[test]
fn a_page_with_the_new_messages_pill_is_skipped() {
    // The user scrolled up, the pill lies over the bottom row and hides part of its text.
    for pill in ["1 new message (click) ↓", "3 new messages (click) ↓"] {
        let mut c = cast();
        page(&mut c, 1.0, &[user("hello"), answer("one")]);
        page(
            &mut c,
            1.0,
            &[
                answer("older rows"),
                format!("text before {} text after\r\n", shaded(pill)),
            ],
        );
        let dir = TempDir::new().unwrap();
        let got = convert_report(&c.write(dir.path(), "pill.cast")).unwrap();
        let turns = got.entries.iter().filter(|e| e.role() != Role::Gap).count();
        assert_eq!(turns, 2, "{pill}");
        // The answer and the row the pill lies over lost text, both are kept as gaps.
        assert_eq!(got.entries.len(), 4, "{pill}");
        assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1), "{pill}");
    }
}

#[test]
fn a_hint_row_under_the_pill_does_not_hide_it() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older rows"),
            format!("text {} more\r\n", shaded("1 new message (click) ↓")),
            "                      2% until auto-compact\r\n".to_string(),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "hint.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1));
}

#[test]
fn a_pill_inside_a_row_that_is_dark_as_a_whole_is_a_pill() {
    // Over a prompt or a table row the shaded cells hold the text around the pill too.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    let row = shaded("table cell 1 new message (click) ↓ next cell");
    page(&mut c, 1.0, &[answer("older rows"), format!("{row}\r\n")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "dark.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1));
}

#[test]
fn a_last_overlay_page_leaves_its_rows_as_a_gap() {
    // A shaded prompt that quotes the pill makes the page an overlay, its rows are not lost.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("one"),
            user("say 1 new message (click) ↓ please"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "last.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1));
    let texts: Vec<String> = shape(&got.entries);
    assert_eq!(
        texts.last().map(String::as_str),
        Some("Gap:say 1 new message (click) ↓ please@2100"),
        "{texts:?}"
    );
}

#[test]
fn an_overlay_page_of_old_content_leaves_no_gap() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("one"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "old.cast")).unwrap();
    assert_eq!(got.entries.len(), 2, "{:?}", shape(&got.entries));
}

#[test]
fn an_overlay_page_cut_short_below_a_block_that_has_a_neighbour_is_a_gap() {
    // Doubt is a gap: the page ends at `hello`, the ledger's `hello` has `one` below it, an edge
    // of the page covers only an edge of the ledger (the price is a duplicate).
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "short.cast")).unwrap();
    assert_eq!(got.entries.len(), 3, "{:?}", shape(&got.entries));
}

#[test]
fn content_that_scrolls_away_under_overlay_pages_is_an_unseen_gap() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            answer("older rows"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("later"), answer("two")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "unseen.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(texts.iter().any(|t| t.starts_with("Gap:@")), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.starts_with("User:later")),
        "{texts:?}"
    );
}

#[test]
fn a_prompt_seen_only_on_an_overlay_page_is_a_gap_when_the_page_moves_on() {
    // The prompt stands on the overlay page and is gone from the next page: no turn is made of
    // it, and it must not vanish either.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("one"),
            user("typed while scrolled up"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer("one"), answer("two")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "gone.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Gap:typed while scrolled up")),
        "{texts:?}"
    );
}

#[test]
fn the_same_rows_on_many_overlay_pages_make_one_gap() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    for _ in 0..3 {
        page(
            &mut c,
            1.0,
            &[
                user("hello"),
                answer("one"),
                user("typed while scrolled up"),
                format!("{}\r\n", shaded("1 new message (click) ↓")),
            ],
        );
    }
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "many.cast")).unwrap();
    let gaps = shape(&got.entries)
        .into_iter()
        .filter(|t| t.starts_with("Gap:typed"))
        .count();
    assert_eq!(gaps, 1);
}

#[test]
fn a_quoted_pill_in_the_second_last_row_is_not_skipped() {
    // Same words, default background: an answer, whatever row it is on.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("The pill says 1 new message (click) ↓ when you scrolled up."),
            answer("Second paragraph."),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "quote2.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), None);
    assert_eq!(got.entries.len(), 3);
}

#[test]
fn an_answer_that_quotes_the_pill_is_not_skipped() {
    // The pill lies over the last row of the conversation. Text that says the same words higher
    // up on the page is an answer.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("The pill says 1 new message (click) ↓ when you scrolled up."),
            answer("Second paragraph."),
            answer("Third paragraph."),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "quote.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), None);
    assert_eq!(got.entries.len(), 4);
}
