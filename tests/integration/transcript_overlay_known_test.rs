//! Integration tests for what counts as known on an overlay page (ADR 6.3, decision 40): equal
//! text, a provable cut, a new prompt that only starts a known text, a text on a later run.

use super::transcript_overlay_test::{cast, page, shaded};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

#[test]
fn a_short_new_prompt_that_a_known_answer_contains_is_still_a_gap() {
    // `re-auth ?` stands in the answer `you need to re-auth ? first`, it is not that answer.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("you need to re-auth ? first")],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("you need to re-auth ? first"),
            user("re-auth ?"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("you need to re-auth ? first"),
            answer("done"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "short.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:re-auth ?@")),
        "{texts:?}"
    );
}

#[test]
fn an_answer_cut_at_the_top_of_an_overlay_page_is_a_gap_until_pages_are_placed() {
    let long = "a long enough answer about re-auth ok";
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer(long)]);
    // The page scrolled up, only the end of the answer is still on it: rows without their marker.
    page(
        &mut c,
        1.0,
        &[
            "  enough answer about re-auth ok\r\n".to_string(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer(long)]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "cut.cast")).unwrap();
    assert_eq!(got.entries.len(), 3, "{:?}", shape(&got.entries));
}

#[test]
fn a_complete_new_prompt_that_is_a_prefix_of_a_known_answer_is_a_gap() {
    // 32 characters, in the middle of the page, the start of a known 36 character answer.
    let prompt = "please check the build log again";
    let known = "please check the build log again now";
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer(known)]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer(known),
            user(prompt),
            answer("a row below it"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer(known), answer("done")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "prefix.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(&format!("Gap:{prompt}@"))),
        "{texts:?}"
    );
}

#[test]
fn a_block_with_its_marker_row_is_complete_even_at_the_bottom_edge() {
    // The page ends in the start of a known answer. Nothing proves the rest is below the edge,
    // so it is new and a gap (gaps are fine, drops are not).
    let known = "please check the build log again now";
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer(known)]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("please check the build log again"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer(known)]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "edge.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Gap:please check the build log again@")),
        "{texts:?}"
    );
}

#[test]
fn a_complete_new_prompt_as_the_first_block_of_an_overlay_page_is_a_gap() {
    // The marker row is on the page, so the block is not cut at the top, whatever it starts.
    let known = "please check the build log again now";
    let prompt = "please check the build log again";
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer(known)]);
    page(
        &mut c,
        1.0,
        &[
            user(prompt),
            answer("a row below it"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer(known)]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "first.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(&format!("Gap:{prompt}@"))),
        "{texts:?}"
    );
}
