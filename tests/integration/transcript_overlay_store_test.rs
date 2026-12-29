//! Integration tests for the overlay store (ADR 6.3, decision 40): blocks of overlay pages are kept
//! once per key (block above, block, block below), covered by the ledger or a gap, never lost.

use super::transcript_overlay_test::{cast, page, shaded};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::convert_report;
use tempfile::TempDir;

fn pill() -> String {
    format!("{}\r\n", shaded("1 new message (click) ↓"))
}

fn call_a() -> String {
    tool("Bash(git status)", "clean")
}

fn call_b() -> String {
    tool("Bash(git log)", "history")
}

fn gaps(texts: &[String], what: &str) -> usize {
    texts
        .iter()
        .filter(|t| t.starts_with(&format!("Gap:{what}")))
        .count()
}

fn run(c: &Cast) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    shape(
        &convert_report(&c.write(dir.path(), "store.cast"))
            .unwrap()
            .entries,
    )
}

#[test]
fn a_covered_overlay_page_adds_nothing() {
    // The page is a stretch of the ledger with the same neighbours, its edges are the ledger's
    // edges too: nothing to add.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a(), call_b()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), call_b(), pill()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), call_b()]);
    let texts = run(&c);
    assert!(!texts.iter().any(|t| t.starts_with("Gap:")), "{texts:?}");
}

#[test]
fn a_page_that_flips_a_thousand_times_costs_one_gap_per_key() {
    let over = || {
        vec![
            user("hello"),
            answer("one"),
            user("typed while scrolled up"),
            pill(),
        ]
    };
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    for _ in 0..6 {
        page(&mut c, 0.01, &over());
        page(&mut c, 0.01, &[user("hello"), answer("one"), answer("two")]);
        page(&mut c, 0.01, &[user("hello"), answer("one")]);
    }
    let texts = run(&c);
    assert_eq!(gaps(&texts, "typed while scrolled up"), 1, "{texts:?}");
}

#[test]
fn a_page_that_draws_other_text_on_a_placed_row_is_a_gap_per_block() {
    // The ledger holds [hello, A]. The overlay page draws other text where `hello` stood: no real
    // scroll does that, so A on its rows is no proof either, every block is a gap.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(&mut c, 1.0, &[user("other"), call_a(), pill()]);
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(gaps(&texts, "Bash(git status)"), 1, "{texts:?}");
    assert_eq!(gaps(&texts, "other"), 1, "{texts:?}");
}

#[test]
fn a_second_identical_call_on_rows_the_placed_page_does_not_have_is_a_gap() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a()]);
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), call_a(), pill()],
    );
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("later")],
    );
    let texts = run(&c);
    assert_eq!(gaps(&texts, "Bash(git status)"), 1, "{texts:?}");
}

#[test]
fn two_identical_calls_in_a_row_the_ledger_lacks_leave_a_gap_each() {
    // The page shows [A, A]: each copy has the other as neighbour, the ledger holds neither with
    // those neighbours, so each is one gap.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a(), answer("ok")]);
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), answer("ok"), answer("more")],
    );
    page(&mut c, 1.0, &[call_a(), call_a(), pill()]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            call_a(),
            answer("ok"),
            answer("more"),
            answer("end"),
        ],
    );
    let texts = run(&c);
    assert_eq!(gaps(&texts, "Bash(git status)"), 2, "{texts:?}");
}

#[test]
fn the_top_of_a_tall_answer_only_on_an_overlay_page_is_stitched_into_the_turn() {
    // The answer is taller than the screen: its start scrolled above the view, an overlay page
    // shows the rows before it. Two rows of overlap with the known end make it one answer.
    let rows_known =
        "line three of the answer\r\n  line four of the answer\r\n  line five of the answer";
    let mut c = cast();
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            format!("\x1b[38;2;255;255;255m⏺\x1b[0m {rows_known}\r\n"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            format!("\x1b[38;2;255;255;255m⏺\x1b[0m {rows_known}\r\n"),
            answer("end"),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            format!("  line one of the answer\r\n  line two of the answer\r\n  {rows_known}\r\n")
                .replace("  line three", "  line three"),
            pill(),
        ],
    );
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            format!("\x1b[38;2;255;255;255m⏺\x1b[0m {rows_known}\r\n"),
            answer("end"),
            answer("later"),
        ],
    );
    let texts = run(&c);
    // Never lost: the first rows are in an entry (stitched or a gap), not dropped.
    assert!(
        texts.iter().any(|t| t.contains("line one of the answer")),
        "{texts:?}"
    );
}

#[test]
fn a_page_edge_block_on_a_page_that_draws_other_text_on_a_placed_row_is_a_gap() {
    // Ledger [hello, A, B, done]. The overlay page [other, A, B] draws `other` where `hello`
    // stood: no real scroll does that, so B on its rows is no proof, every block is a gap.
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), call_a(), call_b()]);
    page(&mut c, 1.0, &[user("other"), call_a(), call_b(), pill()]);
    page(
        &mut c,
        1.0,
        &[user("hello"), call_a(), call_b(), answer("done")],
    );
    let texts = run(&c);
    assert_eq!(gaps(&texts, "Bash(git status)"), 1, "{texts:?}");
    assert_eq!(gaps(&texts, "Bash(git log)"), 1, "{texts:?}");
    assert_eq!(gaps(&texts, "other"), 1, "{texts:?}");
}

#[test]
fn a_page_without_a_place_is_a_gap_per_block_even_when_the_ledger_holds_the_text() {
    // The ledger holds the same block with the same neighbours twice, the overlay page shows it
    // once: one ledger block cannot say which copy that is, so the page's copy is a gap.
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape, user as usr};
    use agr::transcript::Ledger;
    let mut l = Ledger::new();
    let trio = || vec![usr("hello"), ans("ok"), usr("again")];
    let mut both = trio();
    both.extend(trio());
    l.align(&both, 1000).unwrap();
    l.skipped_page(&[usr("hello"), ans("ok"), usr("again")], 2000);
    let e = lshape(&l.finish());
    // A page that no frames chain to has no place: text and neighbours cannot say which
    // occurrence it shows, every block is a gap.
    let gaps: Vec<_> = e.iter().filter(|t| t.starts_with("gap:")).collect();
    assert_eq!(gaps.len(), 3, "{e:?}");
}

#[test]
fn a_dialog_text_is_a_gap_even_when_one_ledger_block_holds_it() {
    // Equal text is no cover, a dialog page has no rows to chain.
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape, unknown, user as usr};
    use agr::transcript::Ledger;
    let mut l = Ledger::new();
    l.align(
        &[usr("a"), ans("ok"), usr("b"), ans("ok"), ans("single")],
        1000,
    )
    .unwrap();
    l.skipped_page(&[unknown("ok")], 2000);
    l.skipped_page(&[unknown("single")], 3000);
    let e = lshape(&l.finish());
    let gaps: Vec<_> = e.iter().filter(|t| t.starts_with("gap:")).collect();
    assert_eq!(
        gaps,
        ["gap:Unclassified:ok", "gap:Unclassified:single"],
        "{e:?}"
    );
}

/// Pages through the ledger, the gaps it ends with.
fn dialog_gaps(pages: &[Vec<agr::transcript::Block>]) -> Vec<String> {
    use crate::helpers::ledger_blocks::shape as lshape;
    let mut l = agr::transcript::Ledger::new();
    // The last page is placed: a skipped last page gives its blocks as gaps on its own.
    let last = pages[0].clone();
    for (i, p) in pages.iter().chain(std::iter::once(&last)).enumerate() {
        l.align(p, 1000 * (i as u64 + 1)).unwrap();
    }
    let all = lshape(&l.finish());
    all.into_iter().filter(|t| t.starts_with("gap:")).collect()
}

#[test]
fn one_dialog_text_at_two_places_with_a_placed_page_between_is_two_gaps() {
    use crate::helpers::ledger_blocks::{answer as ans, unknown, user as usr};
    let gaps = dialog_gaps(&[
        vec![usr("a"), ans("b")],
        vec![unknown("Allow this?")],
        vec![usr("a"), ans("b"), usr("c")],
        vec![unknown("Allow this?")],
    ]);
    assert_eq!(gaps, ["gap:Unclassified:Allow this?"; 2], "{gaps:?}");
}

#[test]
fn one_dialog_text_twice_around_an_unchanged_placed_page_is_two_gaps() {
    use crate::helpers::ledger_blocks::{answer as ans, unknown, user as usr};
    let gaps = dialog_gaps(&[
        vec![usr("a"), ans("b")],
        vec![unknown("Allow this?")],
        vec![usr("a"), ans("b")],
        vec![unknown("Allow this?")],
    ]);
    assert_eq!(gaps, ["gap:Unclassified:Allow this?"; 2], "{gaps:?}");
}

#[test]
fn one_dialog_redrawn_on_three_frames_is_one_gap() {
    use crate::helpers::ledger_blocks::{answer as ans, unknown, user as usr};
    let gaps = dialog_gaps(&[
        vec![usr("a"), ans("b")],
        vec![unknown("Allow this?")],
        vec![unknown("Allow this?")],
        vec![unknown("Allow this?")],
    ]);
    assert_eq!(gaps, ["gap:Unclassified:Allow this?"], "{gaps:?}");
}

#[test]
fn a_recording_that_ends_on_a_dialog_gives_its_text_one_gap() {
    // The store and the last skipped page both saw the dialog: one of them owns it.
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape, unknown, user as usr};
    let mut l = agr::transcript::Ledger::new();
    l.align(&[usr("a"), ans("b")], 1000).unwrap();
    l.align(&[unknown("Allow this?")], 2000).unwrap();
    let gaps: Vec<String> = lshape(&l.finish())
        .into_iter()
        .filter(|t| t.starts_with("gap:"))
        .collect();
    assert_eq!(gaps, ["gap:Unclassified:Allow this?"], "{gaps:?}");
}

/// Three placed pages: `alpha` at 1000, `beta` at 2000, `gamma` at 3000.
fn three_turns() -> agr::transcript::Ledger {
    use crate::helpers::ledger_blocks::{answer as ans, user as usr};
    let mut l = agr::transcript::Ledger::new();
    l.align(&[usr("alpha")], 1000).unwrap();
    l.align(&[usr("alpha"), ans("beta")], 2000).unwrap();
    l.align(&[usr("alpha"), ans("beta"), usr("gamma")], 3000)
        .unwrap();
    l
}

#[test]
fn a_page_without_a_neighbour_is_a_gap_at_its_time_not_at_the_end() {
    // RED (O1b): nothing above the block says where it lies, its page time does: after `alpha`
    // (1000), before `beta` (2000).
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape};
    let mut l = three_turns();
    l.skipped_page(&[ans("zeta")], 1500);
    let e = lshape(&l.finish());
    assert_eq!(
        e,
        [
            "User:alpha",
            "gap:Unclassified:zeta",
            "Assistant:beta",
            "User:gamma"
        ],
        "{e:?}"
    );
}

#[test]
fn a_page_drawn_before_every_item_is_a_gap_before_them() {
    // RED (O1b).
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape};
    let mut l = three_turns();
    l.skipped_page(&[ans("zeta")], 500);
    let e = lshape(&l.finish());
    assert_eq!(
        e,
        [
            "gap:Unclassified:zeta",
            "User:alpha",
            "Assistant:beta",
            "User:gamma"
        ],
        "{e:?}"
    );
}

#[test]
fn a_page_at_the_time_of_an_item_is_a_gap_after_that_item() {
    // RED (O1b): an item's time is the time of the first page that drew it, so a page at that
    // same millisecond is not earlier than the item: the gap follows it.
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape};
    let mut l = three_turns();
    l.skipped_page(&[ans("zeta")], 2000);
    let e = lshape(&l.finish());
    assert_eq!(
        e,
        [
            "User:alpha",
            "Assistant:beta",
            "gap:Unclassified:zeta",
            "User:gamma"
        ],
        "{e:?}"
    );
}

#[test]
fn two_pages_without_a_neighbour_keep_their_store_order_at_their_place() {
    // RED (O1b).
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape};
    let mut l = three_turns();
    l.skipped_page(&[ans("zeta")], 1500);
    l.skipped_page(&[ans("eta")], 1600);
    let e = lshape(&l.finish());
    assert_eq!(
        e,
        [
            "User:alpha",
            "gap:Unclassified:zeta",
            "gap:Unclassified:eta",
            "Assistant:beta",
            "User:gamma"
        ],
        "{e:?}"
    );
}

#[test]
fn a_page_with_a_unique_neighbour_above_keeps_its_place_not_its_time() {
    // Guard (passes on parent): the block above is `alpha`, it stands once in the ledger, the
    // gap goes after it whatever the page time says.
    use crate::helpers::ledger_blocks::{answer as ans, shape as lshape, user as usr};
    let mut l = three_turns();
    l.skipped_page(&[usr("alpha"), ans("zeta")], 2500);
    let e = lshape(&l.finish());
    assert_eq!(e[..2], ["User:alpha", "gap:Unclassified:zeta"], "{e:?}");
}

#[test]
fn a_dialog_over_the_conversation_keeps_its_place_under_the_last_window_block() {
    // Guard (passes on parent): a page of unknown blocks sits under the window's blocks, the
    // nearest one gives the place, the time is not used.
    use crate::helpers::ledger_blocks::{shape as lshape, unknown};
    let mut l = three_turns();
    l.skipped_page(&[unknown("Pick one")], 1500);
    let e = lshape(&l.finish());
    assert_eq!(
        e,
        [
            "User:alpha",
            "Assistant:beta",
            "User:gamma",
            "gap:Unclassified:Pick one"
        ],
        "{e:?}"
    );
}
