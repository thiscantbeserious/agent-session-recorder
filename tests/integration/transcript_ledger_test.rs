//! Integration tests for the ledger in follow mode (inline rows) and its counts.

use crate::helpers::ledger_blocks::*;
use agr::terminal::{CellStyle, Color};
use agr::transcript::{Block, Entry, Ledger, Row, ToolState};

#[test]
fn follow_appends_at_end() {
    let mut l = Ledger::new();
    l.follow(&[user("hi")], 1000).unwrap();
    l.follow(&[answer("hello")], 2500).unwrap();
    let e = l.finish();
    assert_eq!(shape(&e), vec!["User:hi", "Assistant:hello"]);
    assert_eq!(
        (e[0].time_ms(), e[1].time_ms(), e[1].seq()),
        (1000, 2500, 1)
    );
}

#[test]
fn reprint_is_followed_without_repeats() {
    let mut l = Ledger::new();
    l.follow(&[user("a"), answer("b"), user("c")], 1000)
        .unwrap();
    l.scrollback_cleared();
    l.follow(&[user("a"), answer("b"), user("c"), answer("d")], 9000)
        .unwrap();
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec!["User:a", "Assistant:b", "User:c", "Assistant:d"]
    );
    let times: Vec<u64> = e.iter().map(Entry::time_ms).collect();
    assert_eq!(times, vec![1000, 1000, 1000, 9000]);
}

#[test]
fn reprint_mismatch_gives_unclassified_gap() {
    let mut l = Ledger::new();
    l.follow(&[user("a"), answer("b")], 1000).unwrap();
    l.scrollback_cleared();
    l.follow(&[user("a"), answer("x")], 2000).unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "gap:Unclassified:x", "Assistant:b"]
    );
}

#[test]
fn collapsed_tool_emits_tool_then_gap() {
    let mut collapsed = tool(ToolState::Done, "Read(a)\n⎿  3 files (ctrl+o to expand)");
    collapsed.collapsed = true;
    let mut l = Ledger::new();
    l.follow(&[collapsed], 4000).unwrap();
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec![
            "Tool:Read(a)\n⎿  3 files (ctrl+o to expand)",
            "gap:Collapsed"
        ]
    );
    assert_eq!((e[0].time_ms(), e[1].time_ms()), (4000, 4000));
}

#[test]
fn redraw_burst_flags_turns() {
    let mut l = Ledger::new();
    l.trigger_redraw();
    l.follow(&[user("a")], 0).unwrap();
    l.follow(&[answer("b")], 500).unwrap();
    l.end_burst(500);
    l.follow(&[user("c")], 2500).unwrap();
    l.follow(&[answer("d")], 2600).unwrap();
    let flags: Vec<bool> = l.finish().iter().map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![true, true, false, false]);
}

#[test]
fn a_later_trigger_starts_a_new_burst() {
    let mut l = Ledger::new();
    l.follow(&[user("/resume")], 0).unwrap();
    l.trigger_redraw();
    l.follow(&[user("old")], 5000).unwrap();
    l.follow(&[answer("older")], 5200).unwrap();
    l.end_burst(5200);
    l.follow(&[user("new")], 9000).unwrap();
    let flags: Vec<bool> = l.finish().iter().map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![false, true, true, false]);
}

#[test]
fn gaps_in_burst_have_no_flag() {
    let mut l = Ledger::new();
    l.trigger_redraw();
    l.follow(&[unknown("odd"), answer("b")], 0).unwrap();
    let e = l.finish();
    assert_eq!(shape(&e), vec!["gap:Unclassified:odd", "Assistant:b"]);
    assert_eq!((e[0].is_redrawn(), e[1].is_redrawn()), (false, true));
}

#[test]
fn new_blocks_are_reported_once() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    assert_eq!(l.take_new_blocks().len(), 2);
    l.align(&[user("a"), answer("b"), user("c")], 2000).unwrap();
    let fresh = l.take_new_blocks();
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].text, "c");
    assert!(l.take_new_blocks().is_empty());
}
#[test]
fn a_long_conversation_slides_through_the_window() {
    let blocks: Vec<Block> = (0..1500)
        .map(|i| {
            if i % 2 == 0 {
                user(&format!("question {i}"))
            } else {
                answer(&format!("answer {i} with some words"))
            }
        })
        .collect();
    let mut l = Ledger::new();
    for (i, page) in blocks.windows(30).enumerate() {
        l.align(page, 1000 + i as u64).unwrap();
    }
    let c = *l.counts();
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
    assert_eq!(l.finish().len(), 1500);
}

#[test]
fn every_follow_block_ends_in_one_outcome() {
    let mut l = Ledger::new();
    l.follow(&[user("a"), answer("b")], 1000).unwrap();
    l.scrollback_cleared();
    l.follow(&[user("a"), answer("x"), user("c")], 2000)
        .unwrap();
    let c = *l.counts();
    assert_eq!(c.blocks_in, 5);
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
}

#[test]
fn cut_block_covered_by_turn_adds_nothing() {
    let mut l = Ledger::new();
    l.follow(&[user("go"), answer("l1\nl2\nl3"), cut("l2\nl3")], 1000)
        .unwrap();
    assert_eq!(shape(&l.finish()), vec!["User:go", "Assistant:l1\nl2\nl3"]);
}

#[test]
fn uncovered_cut_block_is_unclassified_gap_with_text() {
    let mut l = Ledger::new();
    l.follow(&[user("go"), cut("Read 1 file\nmore")], 1000)
        .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec!["User:go", "gap:Unclassified:Read 1 file\nmore"]
    );
}

#[test]
fn cut_without_rows_is_plain_cut_gap() {
    let mut l = Ledger::new();
    l.follow(&[user("go"), cut("")], 1000).unwrap();
    assert_eq!(shape(&l.finish()), vec!["User:go", "gap:Cut"]);
}

#[test]
fn queued_with_delivered_copy_is_dropped() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.hold(&queued("later text and more"), 2000);
    l.align(&[user("a"), answer("b"), user("c"), answer("d")], 3000)
        .unwrap();
    l.align(
        &[
            user("a"),
            answer("b"),
            user("c"),
            answer("d"),
            user("later text and more"),
        ],
        4000,
    )
    .unwrap();
    l.align(
        &[
            answer("b"),
            user("c"),
            answer("d"),
            user("later text and more"),
            answer("e"),
        ],
        5000,
    )
    .unwrap();
    let shape = shape(&l.finish());
    assert_eq!(
        shape.iter().filter(|s| s.starts_with("User:later")).count(),
        1
    );
}

#[test]
fn queued_without_copy_is_a_gap_with_text() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.hold(&queued("never delivered"), 2000);
    let got = shape(&l.finish());
    assert!(
        got.contains(&"gap:Unclassified:never delivered".to_string()),
        "{got:?}"
    );
}

#[test]
fn same_block_is_not_its_own_copy() {
    // The submitted prompt is the window block that later gets its answer, the preview with the
    // same text stays as a gap.
    let mut l = Ledger::new();
    l.align(&[user("q")], 1000).unwrap();
    l.hold(&queued("q"), 1500);
    l.align(&[user("q"), answer("r")], 2000).unwrap();
    let got = shape(&l.finish());
    assert_eq!(
        got.iter().filter(|s| s.as_str() == "User:q").count(),
        1,
        "{got:?}"
    );
    assert!(got.contains(&"gap:Unclassified:q".to_string()), "{got:?}");
}

#[test]
fn sticky_row_with_a_kept_user_turn_is_dropped() {
    let mut l = Ledger::new();
    l.align(
        &[user("first line of a long prompt\nand more"), answer("x")],
        1000,
    )
    .unwrap();
    l.align(
        &[user("first line of a long prompt\nand more"), answer("x")],
        1100,
    )
    .unwrap();
    l.hold(&sticky("first line of a long prompt and…"), 2000);
    let got = shape(&l.finish());
    assert_eq!(
        got.iter().filter(|s| s.starts_with("User:")).count(),
        1,
        "{got:?}"
    );
}

#[test]
fn row_one_prompt_without_kept_copy_stays_user() {
    let mut l = Ledger::new();
    l.align(&[answer("x")], 1000).unwrap();
    l.hold(&sticky("a prompt nobody kept"), 2000);
    let got = shape(&l.finish());
    assert!(
        got.iter()
            .any(|s| s.starts_with("User:a prompt nobody kept")),
        "{got:?}"
    );
}

#[test]
fn a_sticky_row_cut_with_dots_and_no_copy_is_a_gap_not_a_turn() {
    let mut l = Ledger::new();
    l.align(&[answer("x")], 1000).unwrap();
    l.hold(&sticky("a long prompt cut at the width…"), 2000);
    let got = shape(&l.finish());
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:Unclassified:a long prompt cut")),
        "{got:?}"
    );
    assert!(!got.iter().any(|s| s.starts_with("User:")), "{got:?}");
}

#[test]
fn send_hint_prompt_without_copy_is_a_gap() {
    use agr::transcript::claude::parse_accounted;
    let rows = [user_row("❯ typed while it works"), hint_row()];
    let blocks = parse_accounted(&rows).unwrap().blocks;
    assert_eq!(blocks.len(), 1);
    let mut l = Ledger::new();
    l.align(&[answer("x")], 1000).unwrap();
    l.hold(&blocks[0], 2000);
    let got = shape(&l.finish());
    assert!(
        got.contains(&"gap:Unclassified:typed while it works".to_string()),
        "{got:?}"
    );
}

#[test]
fn a_queued_prompt_is_not_the_copy_of_a_later_real_prompt_with_the_same_text() {
    let mut l = two_real_continues();
    // The preview of a message that is never delivered, typed again for real later on.
    l.hold(&queued("continue"), 2000);
    let entries = l.finish();
    assert_eq!(count_of(&entries, "continue"), 2, "{:?}", shape(&entries));
}

#[test]
fn a_sticky_row_pins_the_latest_prompt_not_any_with_the_same_text() {
    let mut l = two_real_continues();
    // Latest kept prompt before 4000 is `other`, so this row is no copy of it.
    l.hold(&sticky("continue"), 4000);
    let entries = l.finish();
    assert_eq!(count_of(&entries, "continue"), 3, "{:?}", shape(&entries));
}

#[test]
fn every_held_prompt_ends_as_one_outcome_and_the_counts_close() {
    let mut l = two_real_continues();
    l.hold(&queued("continue"), 2000);
    l.hold(&queued("continue"), 2100);
    l.hold(&sticky("other…"), 3500);
    l.hold(&sticky("gone and…"), 3600);
    l.close().unwrap();
    let c = l.counts();
    assert_eq!(c.held, 0);
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
}

#[test]
fn continue_typed_twice_keeps_both() {
    let entries = two_real_continues().finish();
    assert_eq!(count_of(&entries, "continue"), 2, "{:?}", shape(&entries));
}

#[test]
fn queued_preview_right_before_copy_is_dropped() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("x")], 1000).unwrap();
    l.hold(&queued("b"), 2000);
    l.align(&[user("a"), answer("x"), user("b"), answer("y")], 2500)
        .unwrap();
    let entries = l.finish();
    assert_eq!(count_of(&entries, "b"), 1, "{:?}", shape(&entries));
}

#[test]
fn queued_copy_must_be_next_user_turn() {
    let mut l = two_real_continues();
    // The next kept prompt after 2000 is `other`, the later `continue` is a different one.
    l.hold(&queued("continue"), 2000);
    let entries = l.finish();
    assert_eq!(count_of(&entries, "continue"), 2, "{:?}", shape(&entries));
}

#[test]
fn sticky_copy_is_latest_turn_before_page() {
    let mut l = two_real_continues();
    // Latest kept prompt before 6000 is the second `continue`.
    l.hold(&sticky("continue"), 6000);
    let entries = l.finish();
    assert_eq!(count_of(&entries, "continue"), 2, "{:?}", shape(&entries));
}

#[test]
fn sticky_with_older_equal_turn_only_stays() {
    let mut l = two_real_continues();
    l.hold(&sticky("continue"), 4000);
    let entries = l.finish();
    assert_eq!(count_of(&entries, "continue"), 3, "{:?}", shape(&entries));
}

#[test]
fn held_block_left_at_end_fails_closure() {
    let mut l = two_real_continues();
    l.hold(&queued("x"), 2000);
    l.hold(&sticky("y"), 2100);
    assert_eq!(l.counts().held, 2);
    l.close().unwrap();
    // Nothing is held after the end and every block has one outcome.
    let c = l.counts();
    assert_eq!(c.held, 0);
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
}

fn user_row(text: &str) -> Row {
    let style = CellStyle {
        fg: Color::Rgb(153, 153, 153),
        bg: Color::Rgb(55, 55, 55),
        ..CellStyle::default()
    };
    Row::new(text, style)
}

fn hint_row() -> Row {
    let style = CellStyle {
        fg: Color::Rgb(153, 153, 153),
        ..CellStyle::default()
    };
    Row::new("  ctrl+x ctrl+s to send now", style)
}

fn count_of(entries: &[Entry], text: &str) -> usize {
    shape(entries)
        .iter()
        .filter(|s| s.as_str() == format!("User:{text}"))
        .count()
}

/// `continue` is typed for real at 1000 and at 5000, `other` in between.
fn two_real_continues() -> Ledger {
    let mut l = Ledger::new();
    let first = [user("continue"), answer("a")];
    l.align(&first, 1000).unwrap();
    l.align(&first, 1100).unwrap();
    let second = [user("continue"), answer("a"), user("other"), answer("b")];
    l.align(&second, 3000).unwrap();
    l.align(&second, 3100).unwrap();
    let third = [
        user("continue"),
        answer("a"),
        user("other"),
        answer("b"),
        user("continue"),
        answer("c"),
    ];
    l.align(&third, 5000).unwrap();
    l.align(&third, 5100).unwrap();
    l
}

/// A ledger whose kept prompts are the given texts at the given times (inline rows).
fn kept_prompts(turns: &[(&str, u64)]) -> Ledger {
    let mut l = Ledger::new();
    for (text, time) in turns {
        l.follow(&[user(text)], *time).unwrap();
        l.follow(&[answer("ok")], *time + 1).unwrap();
    }
    l
}

fn users(entries: &[Entry]) -> Vec<String> {
    shape(entries)
        .into_iter()
        .filter(|s| s.starts_with("User:"))
        .collect()
}

#[test]
fn three_queued_previews_pair_in_order() {
    let mut l = kept_prompts(&[("a", 3000), ("b", 4000), ("c", 5000)]);
    for (t, time) in [("a", 2000), ("b", 2100), ("c", 2200)] {
        l.hold(&queued(t), time);
    }
    assert_eq!(users(&l.finish()), vec!["User:a", "User:b", "User:c"]);
}

#[test]
fn cancelled_middle_preview_stays_a_gap_and_later_ones_pair() {
    let mut l = kept_prompts(&[("a", 3000), ("c", 5000)]);
    for (t, time) in [("a", 2000), ("b", 2100), ("c", 2200)] {
        l.hold(&queued(t), time);
    }
    let entries = l.finish();
    assert_eq!(users(&entries), vec!["User:a", "User:c"]);
    assert_eq!(gap_texts(&entries), vec!["b"]);
}

#[test]
fn real_repeat_after_run_is_kept() {
    let mut l = kept_prompts(&[("a", 3000), ("b", 4000), ("a", 9000)]);
    for (t, time) in [("a", 2000), ("b", 2100)] {
        l.hold(&queued(t), time);
    }
    assert_eq!(users(&l.finish()), vec!["User:a", "User:b", "User:a"]);
}

const TEAM: &str = "Another Claude session sent a message: <teammate-message teammate_id=";

#[test]
fn cut_sticky_with_shared_prefix_is_gap() {
    let one = format!("{TEAM}\"a\"> idle");
    let two = format!("{TEAM}\"b\"> idle");
    let mut l = kept_prompts(&[(&one, 1000), (&two, 2000)]);
    l.hold(&sticky(&format!("{TEAM}…")), 3000);
    let got = shape(&l.finish());
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:Unclassified:Another Claude")),
        "{got:?}"
    );
}

#[test]
fn cut_sticky_with_unique_prefix_is_dropped() {
    let one = format!("{TEAM}\"a\"> idle");
    let mut l = kept_prompts(&[(&one, 1000), ("other prompt", 2000)]);
    l.hold(&sticky(&format!("{TEAM}…")), 1500);
    let got = shape(&l.finish());
    assert!(!got.iter().any(|s| s.starts_with("gap:")), "{got:?}");
}

#[test]
fn cut_queued_preview_with_shared_prefix_stays() {
    let one = format!("{TEAM}\"a\"> idle");
    let two = format!("{TEAM}\"b\"> idle");
    let mut l = kept_prompts(&[(&one, 3000), (&two, 4000)]);
    l.hold(&queued(&format!("{TEAM}…")), 2000);
    let got = shape(&l.finish());
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:Unclassified:Another Claude")),
        "{got:?}"
    );
}

#[test]
fn a_preview_is_no_copy_of_a_longer_unrelated_prompt() {
    let mut l = kept_prompts(&[("fix the test", 3000)]);
    l.hold(&queued("fix"), 2000);
    let entries = l.finish();
    assert_eq!(users(&entries), vec!["User:fix the test"]);
    assert_eq!(gap_texts(&entries), vec!["fix"]);
}

#[test]
fn a_cut_preview_may_be_the_start_of_one_prompt() {
    let mut l = kept_prompts(&[("fix the test in the parser", 3000)]);
    l.hold(&queued("fix the test…"), 2000);
    assert_eq!(users(&l.finish()), vec!["User:fix the test in the parser"]);
}

#[test]
fn held_copy_and_gaps_close_in_one_recording() {
    let mut l = kept_prompts(&[("a", 3000), ("c", 5000)]);
    l.hold(&queued("a"), 2000);
    l.hold(&queued("b"), 2100);
    l.hold(&sticky("a very long header cut…"), 6000);
    l.close().unwrap();
    let c = *l.counts();
    // `a` is a copy, `b` and the cut header are gaps, the four follow blocks are new.
    assert_eq!((c.held, c.matched, c.new, c.gapped), (0, 1, 4, 2));
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
}

fn gap_texts(entries: &[Entry]) -> Vec<String> {
    shape(entries)
        .into_iter()
        .filter_map(|s| s.strip_prefix("gap:Unclassified:").map(str::to_string))
        .collect()
}

#[test]
fn position_only_preview_is_gap_with_text() {
    let mut l = kept_prompts(&[("go on", 3000)]);
    l.hold(&inferred("go on"), 2000);
    let entries = l.finish();
    assert_eq!(gap_texts(&entries), vec!["go on"]);
    assert_eq!(users(&entries), vec!["User:go on"]);
}

#[test]
fn prompt_typed_twice_above_queue_box_keeps_both() {
    // The first is a real submitted prompt that looks like a preview, the second is typed again.
    let mut l = kept_prompts(&[("go on", 3000)]);
    l.hold(&inferred("go on"), 2000);
    let entries = l.finish();
    assert_eq!(users(&entries).len() + gap_texts(&entries).len(), 2);
}

#[test]
fn queued_preview_gap_with_later_equal_turn_reported_separately() {
    let mut l = kept_prompts(&[("go on", 3000)]);
    l.hold(&inferred("go on"), 2000);
    let entries = l.finish();
    let gap = entries
        .iter()
        .find(|e| e.reason().is_some() && e.text() == Some("go on"))
        .expect("gap");
    assert!(gap.is_queue_preview());
}

#[test]
fn send_hint_preview_with_copy_is_dropped() {
    let mut l = kept_prompts(&[("go on", 3000)]);
    l.hold(&queued("go on"), 2000);
    let entries = l.finish();
    assert_eq!(users(&entries), vec!["User:go on"]);
    assert!(gap_texts(&entries).is_empty());
}

#[test]
fn combined_delivery_leaves_previews_as_gaps() {
    let mut l = kept_prompts(&[("a and b", 3000)]);
    for (t, time) in [("a", 2000), ("b", 2100)] {
        l.hold(&inferred(t), time);
    }
    let entries = l.finish();
    assert_eq!(gap_texts(&entries), vec!["a", "b"]);
    assert_eq!(users(&entries), vec!["User:a and b"]);
}

#[test]
fn two_real_identical_sticky_prompts_with_one_kept_turn_keep_the_second() {
    // Pair review of 08531a71: the second sticky row is another prompt (a page without it lies
    // between), one kept turn covers at most one copy.
    let mut l = kept_prompts(&[("continue", 1000)]);
    l.hold(&sticky("continue"), 2000);
    l.follow(&[answer("x")], 2100).unwrap();
    l.follow(&[answer("y")], 2200).unwrap();
    l.hold(&sticky("continue"), 3000);
    let got = users(&l.finish());
    assert_eq!(got, vec!["User:continue", "User:continue"]);
}

#[test]
fn two_identical_queued_previews_with_one_delivery_keep_the_second_as_a_gap() {
    let mut l = kept_prompts(&[("go", 3000)]);
    l.hold(&queued("go"), 2000);
    l.follow(&[answer("x")], 2100).unwrap();
    l.follow(&[answer("y")], 2200).unwrap();
    l.hold(&queued("go"), 2500);
    let entries = l.finish();
    assert_eq!(users(&entries), vec!["User:go"]);
    assert_eq!(gap_texts(&entries), vec!["go"]);
}

#[test]
fn identical_sticky_prompts_on_consecutive_pages_with_a_submit_between_both_survive() {
    // Screen evidence of a submit: another prompt block enters between the two pages.
    let mut l = Ledger::new();
    let page = [user("continue"), answer("x")];
    l.align(&page, 1000).unwrap();
    l.align(&page, 1100).unwrap();
    l.hold(&sticky("continue"), 2000);
    let next = [user("continue"), answer("x"), user("something else")];
    l.align(&next, 2100).unwrap();
    l.hold(&sticky("continue"), 2200);
    l.align(&next, 2300).unwrap();
    let got = users(&l.finish());
    assert_eq!(
        got,
        vec!["User:continue", "User:something else", "User:continue"]
    );
}

#[test]
fn answers_and_calls_of_one_turn_are_no_submit_sign() {
    let mut l = Ledger::new();
    let page = [user("continue"), answer("x")];
    l.align(&page, 1000).unwrap();
    l.align(&page, 1100).unwrap();
    l.hold(&sticky("continue"), 2000);
    let next = [
        user("continue"),
        answer("x"),
        done("Read(a)\n⎿  Read 1 file"),
    ];
    l.align(&next, 2100).unwrap();
    l.hold(&sticky("continue"), 2200);
    l.align(&next, 2300).unwrap();
    let got = users(&l.finish());
    assert_eq!(got, vec!["User:continue"]);
}

#[test]
fn identical_sticky_rows_while_nothing_new_starts_stay_one_prompt() {
    let mut l = Ledger::new();
    let page = [user("continue"), answer("x")];
    l.align(&page, 1000).unwrap();
    l.align(&page, 1100).unwrap();
    for (i, t) in [2000u64, 2200, 2400].into_iter().enumerate() {
        l.hold(&sticky("continue"), t);
        l.align(&page, t + 100 + i as u64).unwrap();
    }
    let got = users(&l.finish());
    assert_eq!(got, vec!["User:continue"]);
}

#[test]
fn identical_sticky_prompts_with_a_submit_seen_by_the_replay_between_both_survive() {
    // Nothing else enters the ledger between the two pages, the replay saw the input box hold
    // text and then clear.
    let mut l = Ledger::new();
    let page = [user("continue"), answer("x")];
    l.align(&page, 1000).unwrap();
    l.align(&page, 1100).unwrap();
    l.hold(&sticky("continue"), 2000);
    l.align(&page, 2100).unwrap();
    l.note_submit();
    l.hold(&sticky("continue"), 2200);
    l.align(&page, 2300).unwrap();
    let got = users(&l.finish());
    assert_eq!(got, vec!["User:continue", "User:continue"]);
}

#[test]
fn a_preview_gap_says_whether_its_position_alone_made_it_a_preview() {
    let preview_of = |entries: &[Entry]| {
        entries
            .iter()
            .find(|e| e.reason().is_some() && e.text() == Some("go on"))
            .map(|e| (e.is_queue_preview(), e.is_position_only()))
    };
    let mut l = kept_prompts(&[]);
    l.hold(&inferred("go on"), 2000);
    assert_eq!(preview_of(&l.finish()), Some((true, true)), "position only");
    let mut l = kept_prompts(&[]);
    l.hold(&queued("go on"), 2000);
    assert_eq!(
        preview_of(&l.finish()),
        Some((true, false)),
        "hint or grey mark"
    );
}

#[test]
fn a_queued_or_inferred_preview_is_no_copy_of_the_start_of_a_kept_prompt() {
    // `fix` was queued and never delivered as such, `fix the test please` is another prompt.
    for held in [queued("fix"), inferred("fix")] {
        let mut l = kept_prompts(&[("fix the test please", 3000)]);
        l.hold(&held, 2000);
        let entries = l.finish();
        let got = shape(&entries);
        assert!(
            got.iter().any(|s| s.ends_with(":fix")),
            "the short prompt was dropped: {got:?}"
        );
    }
}

#[test]
fn a_sticky_header_is_covered_only_by_the_first_drawn_row_of_a_kept_prompt() {
    // `fix the test please` fits on one row, its header would read the same, `fix` is another
    // prompt whose own turn was never kept.
    let mut l = kept_prompts(&[("fix the test please", 3000)]);
    l.hold(&sticky("fix"), 3500);
    let got = shape(&l.finish());
    assert!(got.iter().any(|s| s.ends_with(":fix")), "{got:?}");
}

#[test]
fn a_sticky_header_with_the_first_drawn_row_of_a_wrapped_prompt_is_its_copy() {
    let mut l = kept_prompts(&[("first row of it\nsecond row of it", 3000)]);
    l.hold(&sticky("first row of it"), 3500);
    let entries = l.finish();
    assert_eq!(users(&entries).len(), 1, "{:?}", shape(&entries));
}
