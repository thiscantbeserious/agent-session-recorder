//! Integration tests for tool and unknown blocks that only overlay pages or pages without a footer
//! show (ADR 6.3, decision 40): the same call, a second call, a call that finished.

use super::transcript_overlay_test::{cast, page, shaded};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

const ROWS: usize = 16;

fn overlay_run(over: &[String]) -> Vec<String> {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    let mut rows = vec![user("hello"), answer("one")];
    rows.extend(over.iter().cloned());
    rows.push(format!("{}\r\n", shaded("1 new message (click) ↓")));
    page(&mut c, 1.0, &rows);
    page(&mut c, 1.0, &[user("hello"), answer("one"), answer("two")]);
    let dir = TempDir::new().unwrap();
    shape(
        &convert_report(&c.write(dir.path(), "kinds.cast"))
            .unwrap()
            .entries,
    )
}

/// A running call with a command row under it.
fn running_command(label: &str, command: &str) -> String {
    format!("\x1b[38;2;153;153;153m⏺\x1b[39m {label}\r\n  ⎿  $ {command}\r\n")
}

#[test]
fn a_tool_seen_only_on_an_overlay_page_ends_as_a_gap() {
    let texts = overlay_run(&[tool("Read(zz)", "Read 1 file")]);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:Read(zz)")),
        "{texts:?}"
    );
}

#[test]
fn an_unknown_row_seen_only_on_an_overlay_page_ends_as_a_gap() {
    let texts = overlay_run(&["Some unmarked row\r\n".to_string()]);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:Some unmarked row")),
        "{texts:?}"
    );
}

#[test]
fn a_tool_in_another_state_than_the_windows_is_a_gap_when_in_doubt() {
    // Another result for the call: nothing says it is the same call, any doubt is a gap.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), tool("Read(a)", "Read 1 file")],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            tool("Read(a)", "Read 3 files"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            tool("Read(a)", "Read 1 file"),
            answer("done"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "state.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:Read(a)")),
        "{texts:?}"
    );
}

#[test]
fn a_second_identical_call_seen_only_on_overlay_pages_ends_as_a_gap() {
    // `Bash(git status)` ran twice with the same output, the second one only stands on the
    // overlay page. The ledger knows one of them.
    let call = || tool("Bash(git status)", "clean");
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call()]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            call(),
            call(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), call(), answer("done")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "twice.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:Bash(git status)")),
        "{texts:?}"
    );
}

/// A running call: the grey dot, no result yet.
fn running(call: &str) -> String {
    format!("\x1b[38;2;153;153;153m⏺\x1b[39m {call}\r\n")
}

#[test]
fn a_running_call_seen_finished_on_an_overlay_page_is_that_calls_finished_state() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), running("Read(a)")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            tool("Read(a)", "Read 1 file"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "finished.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Tool:Read(a)\n⎿  Read 1 file")),
        "{texts:?}"
    );
    assert!(!got.entries.iter().any(|e| e.is_running()), "{texts:?}");
}

#[test]
fn a_running_call_seen_finished_on_a_page_without_footer_is_that_calls_finished_state() {
    // The page ends with the /exit menu drawn over the screen: no input box.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), running("Read(a)")]);
    let menu = "\x1b[38;2;177;185;249m  ❯ /exit  Exit the REPL\x1b[39m".to_string();
    let rows_: Vec<String> = [user("hello"), tool("Read(a)", "Read 1 file"), menu]
        .iter()
        .flat_map(|p| rows(std::slice::from_ref(p)))
        .collect();
    let mut data = String::from("\x1b[H");
    for r in 1..=ROWS {
        data.push_str(&format!("\x1b[{r};1H\x1b[2K"));
        data.push_str(rows_.get(r - 1).map_or("", String::as_str));
    }
    data.push_str(&park(ROWS));
    c.out(1.0, data);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "menu.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Tool:Read(a)\n⎿  Read 1 file")),
        "{texts:?}"
    );
    assert!(!got.entries.iter().any(|e| e.is_running()), "{texts:?}");
}

#[test]
fn a_repeated_call_that_stands_only_on_an_overlay_page_is_a_gap_whatever_the_history_holds() {
    // `Read(a)` was placed and left the window long before, the same call again is only drawn
    // on an overlay page.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("first"), tool("Read(a)", "Read 1 file")],
    );
    page(
        &mut c,
        1.0,
        &[user("first"), tool("Read(a)", "Read 1 file"), answer("ok")],
    );
    page(&mut c, 1.0, &[user("second"), answer("a different page")]);
    page(
        &mut c,
        1.0,
        &[
            user("second"),
            answer("a different page"),
            tool("Read(a)", "Read 1 file"),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("second"), answer("a different page"), answer("later")],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "again.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts.iter().any(|t| t.starts_with("Gap:Read(a)")),
        "{texts:?}"
    );
}

#[test]
fn two_running_calls_with_one_label_are_told_apart_by_their_command() {
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            running_command("Running checks", "cargo fmt"),
            running_command("Running checks", "cargo test"),
        ],
    );
    // An overlay page shows the second call finished.
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            running_command("Running checks", "cargo fmt"),
            format!(
                "\x1b[38;2;78;186;101m⏺{RESET} Running checks\r\n  ⎿  $ cargo test\r\n     ok\r\n"
            ),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "two.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(texts.iter().any(|t| t.contains("cargo fmt")), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("cargo test") && t.contains("ok")),
        "{texts:?}"
    );
}

#[test]
fn an_identical_call_below_the_placed_pages_rows_is_a_gap() {
    // The placed page holds call A once. The overlay page shows the rows of the placed page and
    // then a second identical call: those rows are not the placed page's, so it is a gap.
    let call = || tool("Bash(git status)", "clean");
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call()]);
    page(&mut c, 1.0, &[user("hello"), call(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            call(),
            answer("ok"),
            call(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call(), answer("ok"), answer("later")],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "inline.cast")).unwrap();
    let texts = shape(&got.entries);
    let gaps = texts
        .iter()
        .filter(|t| t.starts_with("Gap:Bash(git status)"))
        .count();
    assert_eq!(gaps, 1, "{texts:?}");
}

#[test]
fn a_page_with_two_identical_copies_that_the_ledger_lacks_leaves_a_gap_per_copy() {
    let call = || tool("Bash(date)", "now");
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("one"),
            call(),
            call(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(&mut c, 1.0, &[user("hello"), answer("one"), answer("two")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "copies.cast")).unwrap();
    let gaps = shape(&got.entries)
        .into_iter()
        .filter(|t| t.starts_with("Gap:Bash(date)"))
        .count();
    assert_eq!(gaps, 2);
}

fn a_call() -> String {
    tool("Bash(git status)", "clean")
}

fn b_call() -> String {
    tool("Bash(git log)", "history")
}

#[test]
fn a_page_that_repeats_the_windows_pair_leaves_the_second_pair_as_gaps() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), a_call(), b_call()]);
    page(
        &mut c,
        1.0,
        &[user("hello"), a_call(), b_call(), answer("ok")],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            a_call(),
            b_call(),
            a_call(),
            b_call(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            a_call(),
            b_call(),
            answer("ok"),
            answer("later"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "repeat.cast")).unwrap();
    let texts = shape(&got.entries);
    for call in ["Gap:Bash(git status)", "Gap:Bash(git log)"] {
        assert!(
            texts.iter().any(|t| t.starts_with(call)),
            "{call} {texts:?}"
        );
    }
}

#[test]
fn a_label_only_running_row_is_never_taken_by_a_finished_row_of_the_same_label() {
    let mut c = cast();
    let label_only = "\x1b[38;2;153;153;153m⏺\x1b[39m Running checks\r\n".to_string();
    page(&mut c, 1.0, &[user("hello"), label_only.clone()]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            "\x1b[38;2;78;186;101m⏺\x1b[0m Running checks\r\n  ⎿  $ cargo test\r\n     ok\r\n"
                .to_string(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "lone.cast")).unwrap();
    let texts = shape(&got.entries);
    assert!(
        texts.iter().any(|t| t.starts_with("Tool:Running checks@")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Gap:Running checks\n⎿  $ cargo test")),
        "{texts:?}"
    );
}

#[test]
fn a_page_that_draws_another_call_on_a_placed_row_has_no_place_and_is_a_gap_per_block() {
    // The placed page holds [A, B, ok]. The overlay page shows A again where `ok` stood: no real
    // scroll does that, the page goes to the store and every block is a gap.
    let a = || tool("Bash(git status)", "clean");
    let b = || tool("Bash(git diff)", "nothing");
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), a(), b()]);
    page(&mut c, 1.0, &[user("hello"), a(), b(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            a(),
            b(),
            a(),
            format!("{}\r\n", shaded("1 new message (click) ↓")),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), a(), b(), answer("ok"), answer("later")],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "suffix.cast")).unwrap();
    let texts = shape(&got.entries);
    let n = |call: &str| texts.iter().filter(|t| t.starts_with(call)).count();
    assert_eq!(n("Gap:Bash(git status)"), 2, "{texts:?}");
    assert_eq!(n("Gap:Bash(git diff)"), 1, "{texts:?}");
}
