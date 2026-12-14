//! Integration tests for the rows the scroll strip does not keep (ADR 7.3, decision 16): a row
//! the strip overwrites or leaves out ends under a named drop rule, so the loss gauge sees it.

use super::transcript_overlay_scroll_test::pill;
use super::transcript_overlay_test::{cast, page, shaded};
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

/// The rows each strip drop rule holds and the texts the output shows nowhere under it.
fn dropped(frames: &[Vec<String>]) -> (u64, u64, Vec<String>) {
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
    let dir = TempDir::new().unwrap();
    let r = convert_report(&c.write(dir.path(), "drop.cast"))
        .unwrap()
        .report;
    let rows = |rule: &str| r.lossy.get(rule).copied().unwrap_or(0);
    let unshown = r
        .unshown_texts
        .values()
        .flatten()
        .map(|u| u.text.clone())
        .collect();
    (rows("strip-overwritten"), rows("strip-held"), unshown)
}

fn above() -> Vec<String> {
    vec![answer("older"), user("hello"), answer("a"), answer("b")]
}

#[test]
fn a_strip_row_a_longer_row_overwrites_is_a_named_drop() {
    let first = [above(), vec!["partial\r\n".to_string(), pill()]].concat();
    let next = [
        above()[1..].to_vec(),
        vec!["partial text\r\n".to_string(), pill()],
    ]
    .concat();
    let next = [vec![answer("older")], next].concat();
    let (overwritten, _, _) = dropped(&[first, next]);
    assert_eq!(overwritten, 1);
}

#[test]
fn a_new_row_the_strip_row_holds_is_a_named_drop_the_gauge_sees() {
    let over = format!("first words {}\r\n", shaded("1 new message (click) ↓"));
    let first = [above(), vec!["first words here\r\n".to_string(), pill()]].concat();
    let next = [vec![answer("oldest")], above(), vec![over]].concat();
    let (_, held, unshown) = dropped(&[first, next]);
    assert_eq!(held, 1);
    assert!(
        unshown
            .iter()
            .any(|t| t.starts_with("first words 1 new message")),
        "{unshown:?}"
    );
}
