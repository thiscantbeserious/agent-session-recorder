//! Integration tests for scroll continuity (ADR 6.3, decision 40): overlay frames that share rows
//! chain into a strip, which is placed by the placed page's own rows.

use super::transcript_overlay_test::{cast, page, shaded};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

pub fn pill() -> String {
    format!("{}\r\n", shaded("1 new message (click) ↓"))
}

fn call_a() -> String {
    tool("Bash(git status)", "clean")
}

pub fn run(c: &Cast) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    shape(
        &convert_report(&c.write(dir.path(), "scroll.cast"))
            .unwrap()
            .entries,
    )
}

fn gap_texts(texts: &[String]) -> Vec<&str> {
    texts
        .iter()
        .filter_map(|t| t.strip_prefix("Gap:"))
        .map(|t| t.split('@').next().unwrap())
        .collect()
}

#[test]
fn older_rows_above_the_placed_page_are_a_gap_before_its_first_block() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[answer("older reply"), user("hello"), call_a(), pill()],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(gap_texts(&texts), ["older reply"], "{texts:?}");
    assert!(texts[0].starts_with("Gap:older reply"), "{texts:?}");
}

#[test]
fn frames_that_scroll_on_chain_and_keep_their_order() {
    // The second frame is the first one moved down by one block, it shares rows with it only.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[answer("older reply"), user("hello"), call_a(), pill()],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("oldest reply"),
            answer("older reply"),
            user("hello"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(
        gap_texts(&texts),
        ["oldest reply", "older reply"],
        "{texts:?}"
    );
}

#[test]
fn a_frame_that_shares_no_rows_is_a_gap_per_block() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[answer("somewhere else"), answer("and more"), pill()],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(
        gap_texts(&texts),
        ["somewhere else", "and more"],
        "{texts:?}"
    );
}

#[test]
fn older_rows_the_ledger_already_holds_at_their_place_are_covered() {
    // The first page showed `before`, then the conversation moved on and the ledger kept it as a
    // gap. The user scrolls up to it: the gap is the ledger's, the frame adds no second one.
    let mut c = cast();
    page(&mut c, 1.0, &[answer("before"), user("hello")]);
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[answer("before"), user("hello"), call_a(), pill()],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(gap_texts(&texts), ["before"], "{texts:?}");
}

/// The last page before the user scrolls up: `hello`, then the call and an answer.
fn placed(c: &mut Cast) {
    page(c, 1.0, &[user("hello"), call_a()]);
    page(c, 1.0, &[user("hello"), call_a(), answer("ok")]);
}

/// The page the user scrolls back down to.
fn back_down(c: &mut Cast) {
    page(
        c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
}

#[test]
fn a_frame_with_one_overlapping_row_that_differs_does_not_chain() {
    // `older reply` and `hello` fit one shift, the row under `hello` says `other` where the frame
    // before showed the call: no real scroll does that, the frame has no place.
    let mut c = cast();
    placed(&mut c);
    page(
        &mut c,
        1.0,
        &[answer("older reply"), user("hello"), call_a(), pill()],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("oldest reply"),
            answer("older reply"),
            user("hello"),
            answer("other"),
            pill(),
        ],
    );
    back_down(&mut c);
    let texts = run(&c);
    let gaps = gap_texts(&texts);
    assert!(gaps.contains(&"hello"), "{texts:?}");
    assert!(gaps.contains(&"other"), "{texts:?}");
}

#[test]
fn a_shift_without_a_row_unique_on_both_pages_does_not_chain() {
    // The two equal rows are the same text twice: they fit more than one place.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[answer("same"), answer("same"), user("hello")],
    );
    page(
        &mut c,
        1.0,
        &[answer("top"), answer("same"), answer("same"), pill()],
    );
    page(
        &mut c,
        1.0,
        &[answer("same"), answer("same"), user("hello"), answer("ok")],
    );
    let texts = run(&c);
    assert!(gap_texts(&texts).contains(&"same"), "{texts:?}");
}

#[test]
fn rows_that_differ_in_a_number_are_not_equal() {
    // Only a counter of a running call is left out, `step 1` and `step 2` are two texts.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("first"), answer("step 1")],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("first"),
            answer("step 2"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("first"),
            answer("step 1"),
            answer("ok"),
        ],
    );
    let texts = run(&c);
    assert!(gap_texts(&texts).contains(&"hello"), "{texts:?}");
}

const GREY: &str = "\x1b[38;2;153;153;153m";

#[test]
fn a_running_call_whose_counter_ticks_and_marker_blinks_still_chains() {
    let running = |n: u32, marker: bool| match marker {
        true => format!("{GREY}⏺{RESET} Bash(make) · {n}s\r\n"),
        false => format!("  Bash(make) · {n}s\r\n"),
    };
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("first"), running(3, true)],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("first"),
            running(4, false),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("first"),
            running(5, true),
            answer("ok"),
        ],
    );
    let texts = run(&c);
    assert_eq!(gap_texts(&texts), ["older"], "{texts:?}");
}

#[test]
fn a_block_whose_ledger_neighbour_is_not_the_one_the_strip_shows_is_a_gap() {
    // The ledger holds `x`, `y`, `hello` (`x` and `y` as gaps). The strip shows `x` right above
    // `hello`: the place does not line up, so `x` is no proof of the ledger's `x`, a second gap.
    let mut c = cast();
    page(&mut c, 1.0, &[answer("x"), answer("y"), user("hello")]);
    placed(&mut c);
    page(&mut c, 1.0, &[answer("x"), user("hello"), call_a(), pill()]);
    back_down(&mut c);
    let texts = run(&c);
    assert_eq!(gap_texts(&texts), ["x", "y", "x"], "{texts:?}");
}

#[test]
fn a_running_call_whose_marker_blinked_off_in_the_frame_before_still_chains() {
    let running = |marker: bool| match marker {
        true => format!("{GREY}⏺{RESET} Bash(make)\r\n"),
        false => "  Bash(make)\r\n".to_string(),
    };
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("first"), running(false)],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("first"),
            running(true),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("first"), running(true), answer("ok")],
    );
    let texts = run(&c);
    assert_eq!(gap_texts(&texts), ["older"], "{texts:?}");
}

#[test]
fn a_placed_row_that_changes_in_a_later_frame_keeps_the_chain() {
    // The user scrolls up (the pill hides the last row) and back down: the last row now says
    // `step two` where the placed page had `step one`. The strip stays placed, the row is checked
    // against the ledger like any other.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("b"), answer("step one")],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("b"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("b"),
            answer("step two"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("b"),
            answer("step two"),
            answer("ok"),
        ],
    );
    let texts = run(&c);
    let gaps = gap_texts(&texts);
    assert!(gaps.contains(&"older"), "{texts:?}");
    assert!(!gaps.contains(&"hello"), "{texts:?}");
}

#[test]
fn a_row_that_grew_in_place_keeps_the_chain() {
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[user("hello"), answer("a"), answer("partial")],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("older"),
            user("hello"),
            answer("a"),
            answer("partial text"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("a"),
            answer("partial text"),
            answer("ok"),
        ],
    );
    let texts = run(&c);
    let gaps = gap_texts(&texts);
    assert!(gaps.contains(&"older"), "{texts:?}");
    assert!(!gaps.contains(&"hello"), "{texts:?}");
}

#[test]
fn a_second_copy_that_lines_up_with_the_ledger_but_not_with_the_placed_rows_is_a_gap() {
    // The ledger holds [a, b, c, q, hello, call, ok]. The strip shows a second [a, b, c] right
    // above `hello`: it lines up with the ledger's [a, b, c] among itself, but not with the placed
    // rows, so nothing proves it is the ledger's copy.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[answer("a"), answer("b"), answer("c"), user("q")],
    );
    placed(&mut c);
    page(
        &mut c,
        1.0,
        &[
            answer("a"),
            answer("b"),
            answer("c"),
            user("hello"),
            call_a(),
            pill(),
        ],
    );
    back_down(&mut c);
    let texts = run(&c);
    let gaps = gap_texts(&texts);
    for t in ["a", "b", "c"] {
        let ledger = usize::from(
            texts
                .iter()
                .any(|x| x.starts_with(&format!("Assistant:{t}@"))),
        );
        let n = gaps.iter().filter(|g| **g == t).count();
        assert_eq!(n + ledger, 2, "{t}: {texts:?}");
    }
}

#[test]
fn a_restarted_strip_takes_only_placed_rows_as_known() {
    // Frame 2 chains to frame 1 but draws `c2` where frame 1 drew `c`: the strip restarts with
    // frame 1 as its base. Its `a`, `b` are overlay rows, not the placed page's, so they never
    // place or cover the new strip by their text.
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[answer("a"), answer("b"), answer("c"), user("q")],
    );
    placed(&mut c);
    page(
        &mut c,
        1.0,
        &[
            answer("a"),
            answer("b"),
            answer("c"),
            user("hello"),
            call_a(),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            answer("z"),
            answer("a"),
            answer("b"),
            answer("c2"),
            user("hello"),
            pill(),
        ],
    );
    back_down(&mut c);
    let texts = run(&c);
    let gaps = gap_texts(&texts);
    for t in ["a", "b"] {
        let ledger = usize::from(
            texts
                .iter()
                .any(|x| x.starts_with(&format!("Assistant:{t}@"))),
        );
        let n = gaps.iter().filter(|g| **g == t).count();
        assert!(n + ledger >= 2, "{t}: {texts:?}");
    }
}
