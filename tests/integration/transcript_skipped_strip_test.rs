//! Integration tests for pages the ledger does not place (decision 47, ADR 6.3): a tied page and
//! a page judged scrolled up go to the scroll strip like an overlay frame, so every block they
//! show comes out as a turn or a gap, whatever its kind.

use super::transcript_overlay_test::{cast, page};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

fn run(c: &Cast) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    shape(
        &convert_report(&c.write(dir.path(), "skipped.cast"))
            .unwrap()
            .entries,
    )
}

fn count(texts: &[String], needle: &str) -> usize {
    texts.iter().filter(|t| t.contains(needle)).count()
}

/// A running call: the grey dot, its label and the command row.
fn running(label: &str, command: &str) -> String {
    format!("\x1b[38;2;153;153;153m⏺{RESET} {label}\r\n  ⎿  {command}\r\n")
}

fn ran() -> String {
    tool("Bash(true)", "ok")
}

/// The window holds `ran, one, ran, two`, then `tied` is drawn for 3 frames: it shares only
/// one call with the window, which shows two identical ones, two runs of one block tie. Then the
/// window grows.
fn after_tied(tied: &[String]) -> Vec<String> {
    let mut c = cast();
    let old = [ran(), answer("one"), ran(), answer("two")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    for _ in 0..3 {
        page(&mut c, 0.1, tied);
    }
    let grown = [ran(), answer("one"), ran(), answer("two"), answer("five")];
    page(&mut c, 1.0, &grown);
    page(&mut c, 1.0, &grown);
    run(&c)
}

#[test]
fn a_new_tool_on_a_tied_page_is_never_lost() {
    let texts = after_tied(&[
        answer("three"),
        ran(),
        tool("Update(x.rs)", "Added 2 lines"),
    ]);
    assert_eq!(count(&texts, "Update(x.rs)"), 1, "{texts:?}");
}

#[test]
fn a_wrapped_notice_row_on_a_tied_page_is_never_lost() {
    let texts = after_tied(&[
        answer("three"),
        ran(),
        tool("Notice", "You reached a limit"),
        "      (Some/Zone)\r\n".to_string(),
    ]);
    assert_eq!(count(&texts, "(Some/Zone)"), 1, "{texts:?}");
}

#[test]
fn a_new_tool_above_a_scrolled_up_page_is_never_lost() {
    let mut c = cast();
    let old = [user("a"), answer("b"), answer("c")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    let up = [
        tool("Update(y.rs)", "Removed 1 line"),
        user("a"),
        answer("b"),
        answer("c"),
    ];
    page(&mut c, 1.0, &up);
    page(&mut c, 0.1, &up);
    let grown = [user("a"), answer("b"), answer("c"), answer("d")];
    page(&mut c, 1.0, &grown);
    page(&mut c, 1.0, &grown);
    let texts = run(&c);
    assert_eq!(count(&texts, "Update(y.rs)"), 1, "{texts:?}");
    assert!(
        texts.iter().position(|t| t.contains("Update(y.rs)"))
            < texts.iter().position(|t| t.starts_with("User:a")),
        "{texts:?}"
    );
}

/// The window holds `ran, one, ran, two`, then each page of `tied` is drawn `frames` times, then
/// the window grows by `grown` when it is given.
fn tied_then(tied: &[Vec<String>], frames: usize, grown: Option<&str>) -> Vec<String> {
    let mut c = cast();
    let old = [ran(), answer("one"), ran(), answer("two")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    for p in tied {
        for _ in 0..frames {
            page(&mut c, 0.1, p);
        }
    }
    if let Some(text) = grown {
        let grown = [ran(), answer("one"), ran(), answer("two"), answer(text)];
        page(&mut c, 1.0, &grown);
        page(&mut c, 1.0, &grown);
    }
    run(&c)
}

#[test]
fn news_of_tied_pages_is_one_gap_each_however_long_it_stays() {
    let first = vec![answer("three"), ran(), answer("four")];
    let second = vec![answer("five"), ran(), answer("six")];
    let texts = tied_then(&[first, second], 40, None);
    for t in ["three", "four", "five", "six"] {
        assert_eq!(count(&texts, t), 1, "{t} {texts:?}");
        assert!(
            texts.iter().any(|s| s.starts_with(&format!("Gap:{t}"))),
            "{t} {texts:?}"
        );
    }
}

#[test]
fn short_news_inside_a_longer_later_turn_is_still_a_gap() {
    let tied = vec![answer("ok"), ran(), answer("four")];
    let texts = tied_then(&[tied], 3, Some("ok but not yet"));
    assert!(texts.iter().any(|s| s.starts_with("Gap:ok@")), "{texts:?}");
}

#[test]
fn a_prefix_that_never_grew_on_screen_is_no_streaming_state() {
    let tied = vec![answer("four"), ran(), answer("ok")];
    let texts = tied_then(&[tied], 3, Some("ok but not yet"));
    assert!(texts.iter().any(|s| s.starts_with("Gap:ok@")), "{texts:?}");
}

#[test]
fn a_bottom_block_still_on_the_page_is_not_superseded_by_a_longer_one() {
    let first = vec![answer("p"), ran(), answer("Yes")];
    let second = vec![answer("Yes"), ran(), answer("Yes, do it")];
    let texts = tied_then(&[first, second], 2, None);
    assert!(texts.iter().any(|s| s.starts_with("Gap:Yes@")), "{texts:?}");
}

#[test]
fn a_page_that_grows_while_it_ties_is_one_strip() {
    // The risk of the strip (team lead): a tied page streaming in place must not leave one gap
    // per state of its blocks.
    let states: Vec<Vec<String>> = ["Grow", "Grow more", "Grow more and more"]
        .iter()
        .map(|t| vec![answer("four"), ran(), answer(t)])
        .collect();
    let texts = tied_then(&states, 2, None);
    assert_eq!(count(&texts, "four"), 1, "{texts:?}");
    assert_eq!(count(&texts, "Grow"), 1, "{texts:?}");
}

#[test]
fn one_later_turn_covers_one_of_two_identical_tied_answers() {
    let mut c = cast();
    let old = [ran(), answer("one"), ran(), answer("two")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    for extra in ["first", "second"] {
        let tied = [answer("Done."), ran(), answer(extra)];
        page(&mut c, 0.1, &tied);
        page(&mut c, 0.1, &tied);
        // A placed page lies between, so the two are two sightings.
        page(&mut c, 1.0, &old);
        page(&mut c, 1.0, &old);
    }
    let grown = [ran(), answer("one"), ran(), answer("two"), answer("Done.")];
    page(&mut c, 1.0, &grown);
    page(&mut c, 1.0, &grown);
    let texts = run(&c);
    assert_eq!(count(&texts, "Done."), 2, "{texts:?}");
}

#[test]
fn an_answer_above_a_scrolled_up_page_is_a_gap() {
    let mut c = cast();
    let old = [user("a"), answer("b"), answer("c")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    let up = [
        answer("x older answer"),
        user("a"),
        answer("b"),
        answer("c"),
    ];
    page(&mut c, 1.0, &up);
    page(&mut c, 0.1, &up);
    let grown = [user("a"), answer("b"), answer("c"), answer("d")];
    page(&mut c, 1.0, &grown);
    page(&mut c, 1.0, &grown);
    let texts = run(&c);
    assert_eq!(count(&texts, "x older answer"), 1, "{texts:?}");
}

/// A tied page whose top rows are the end of a long answer, then the window grows by `last`.
fn tied_with_cut_top(cut_rows: &[&str], last: &str) -> Vec<String> {
    let mut parts: Vec<String> = cut_rows.iter().map(|r| format!("  {r}\r\n")).collect();
    parts.extend([answer("three"), ran(), answer("four")]);
    let mut c = cast();
    let old = [ran(), answer("one"), ran(), answer("two")];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    for _ in 0..3 {
        page(&mut c, 0.1, &parts);
    }
    let grown = [ran(), answer("one"), ran(), answer("two"), last.to_string()];
    page(&mut c, 1.0, &grown);
    page(&mut c, 1.0, &grown);
    run(&c)
}

#[test]
fn the_cut_top_of_a_tied_page_is_a_gap_when_no_turn_holds_it() {
    let texts = tied_with_cut_top(&["- a list item cut at the page top"], &answer("unrelated"));
    assert_eq!(count(&texts, "- a list item"), 1, "{texts:?}");
}

#[test]
fn the_cut_top_of_a_tied_page_that_continues_one_turn_is_that_turn() {
    let last = format!(
        "{}  - first item of the list\r\n  - second item of the list\r\n",
        answer("intro")
    );
    let texts = tied_with_cut_top(
        &["- first item of the list", "- second item of the list"],
        &last,
    );
    assert_eq!(count(&texts, "first item"), 1, "{texts:?}");
}

#[test]
fn a_cut_top_row_beyond_the_end_of_the_turn_is_kept() {
    let last = format!(
        "{}  - first item of the list\r\n  - second item of the list\r\n",
        answer("intro")
    );
    let texts = tied_with_cut_top(
        &[
            "- first item of the list",
            "- second item of the list",
            "- third item only on the page",
        ],
        &last,
    );
    assert_eq!(count(&texts, "third item only on the page"), 1, "{texts:?}");
}

#[test]
fn a_short_cut_top_inside_an_unrelated_turn_is_still_a_gap() {
    let texts = tied_with_cut_top(
        &["Let me check"],
        &answer("Sure. Let me check later today and answer"),
    );
    assert!(
        texts.iter().any(|s| s.starts_with("Gap:Let me check")),
        "{texts:?}"
    );
}

#[test]
fn a_label_that_animates_on_a_tied_page_keeps_every_label() {
    // A running call relabels itself while the page ties: the strip restarts on the changed label,
    // no label is overwritten. The rows that stayed are no placed rows, they may repeat as gaps.
    let states: Vec<Vec<String>> = ["Sizing the split", "Checking the coupling"]
        .iter()
        .map(|label| {
            vec![
                ran(),
                answer("four"),
                running(label, "$ grep -n Delegate App.swift"),
            ]
        })
        .collect();
    let texts = tied_then(&states, 2, None);
    assert!(count(&texts, "four") >= 1, "{texts:?}");
    assert!(count(&texts, "Sizing the split") >= 1, "{texts:?}");
    assert!(count(&texts, "Checking the coupling") >= 1, "{texts:?}");
}

#[test]
fn two_identical_calls_on_a_tied_page_never_swallow_a_new_one() {
    // Pair review: the page moved 3 blocks up, its top call is the window's last, the answer
    // and the bottom call are new. Equal text alone places nothing, and no row of the page is
    // unique on both screens, so every call of the page is a gap: a duplicate, never a loss.
    let t = || tool("Ran 1 shell command", "done");
    let mut c = cast();
    let old = [answer("A"), t(), answer("B"), t()];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    let tied = [t(), answer("C"), t()];
    page(&mut c, 1.0, &tied);
    page(&mut c, 1.0, &tied);
    let texts = run(&c);
    assert_eq!(count(&texts, "C@"), 1, "{texts:?}");
    assert!(count(&texts, "Ran 1 shell command") >= 3, "{texts:?}");
}

#[test]
fn a_new_running_call_drawn_over_an_old_one_on_a_scrolled_up_page_is_kept() {
    // Pair review: the head of a running call names the call, it is no animated label. A page
    // scrolled up draws a new call where the placed page had another one, then both fold into
    // a group row.
    let mut c = cast();
    let old = [
        user("go"),
        answer("first"),
        running("Bash(cargo build)", "Running…"),
    ];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    let up = [
        answer("older"),
        user("go"),
        answer("first"),
        running("Bash(cargo test)", "Running…"),
    ];
    page(&mut c, 1.0, &up);
    page(&mut c, 1.0, &up);
    let folded = [
        user("go"),
        answer("first"),
        tool("Ran 2 shell commands", "done"),
    ];
    page(&mut c, 1.0, &folded);
    page(&mut c, 1.0, &folded);
    let texts = run(&c);
    assert!(count(&texts, "cargo test") >= 1, "{texts:?}");
}

#[test]
fn a_new_label_over_the_same_command_on_a_placed_page_is_kept() {
    // Pair review: the label of a running call is its description, a second call may share the
    // command. This page is placed (the running call extends a run), not tied: a tie whose rows
    // chain needs every overlapping row to agree, and two labels never do, so no label row of a
    // tied or scrolled-up page is marked weak and such a page never chains over another label.
    let cmd = "$ lsof -iTCP:41737 -sTCP:LISTEN -n -P";
    let mut c = cast();
    let old = [
        ran(),
        answer("one"),
        ran(),
        running("Finding the config entries", cmd),
    ];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    let tied = [
        ran(),
        answer("four"),
        ran(),
        running("Checking which process holds the port", cmd),
    ];
    page(&mut c, 1.0, &tied);
    page(&mut c, 1.0, &tied);
    let texts = run(&c);
    assert!(count(&texts, "Checking which process") >= 1, "{texts:?}");
}
