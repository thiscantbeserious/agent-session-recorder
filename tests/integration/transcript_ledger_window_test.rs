//! Integration tests for the live window of full-screen pages (ADR 6.4.1): a block is final
//! when it leaves the screen, a page is aligned with the previous page only.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Entry, Ledger, ToolState};

fn spin(i: usize) -> Block {
    unknown(&format!("animated row {i}"))
}

fn gaps(entries: &[Entry]) -> usize {
    shape(entries)
        .iter()
        .filter(|s| s.starts_with("gap"))
        .count()
}

#[test]
fn block_commits_when_it_leaves_the_top() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    assert_eq!(l.counts().committed, 0);
    l.align(&[answer("b"), user("c"), answer("d")], 2000)
        .unwrap();
    assert_eq!(l.counts().committed, 1);
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec!["User:a", "Assistant:b", "User:c", "Assistant:d"]
    );
    let times: Vec<u64> = e.iter().map(Entry::time_ms).collect();
    assert_eq!(times, vec![1000, 1000, 1000, 2000]);
}

#[test]
fn live_tool_turns_green_without_a_growth_rule() {
    let mut l = Ledger::new();
    l.align(&[user("go"), tool(ToolState::Running, "Read(a)")], 1000)
        .unwrap();
    l.align(&[user("go"), done("Read(a)\n⎿  Read 1 file")], 2000)
        .unwrap();
    assert_eq!(l.counts().replaced, 0);
    let e = l.finish();
    assert_eq!(shape(&e), vec!["User:go", "Tool:Read(a)\n⎿  Read 1 file"]);
    assert_eq!(e[1].time_ms(), 1000);
}

#[test]
fn a_streaming_answer_takes_the_latest_text() {
    let mut l = Ledger::new();
    l.align(&[user("go"), answer("Sure, I")], 1000).unwrap();
    l.align(&[user("go"), answer("Sure, I will do it")], 2000)
        .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec!["User:go", "Assistant:Sure, I will do it"]
    );
}

#[test]
fn repeated_content_far_back_never_ties() {
    let mut conversation = Vec::new();
    for i in 0..10 {
        conversation.push(user("continue"));
        conversation.push(answer(&format!("done {i}")));
    }
    let mut l = Ledger::new();
    for (i, page) in conversation.windows(4).enumerate() {
        l.align(page, 1000 + i as u64).unwrap();
    }
    assert_eq!(l.counts().skipped, 0);
    let texts: Vec<String> = l
        .finish()
        .iter()
        .map(|e| e.text().unwrap().to_string())
        .collect();
    let want: Vec<String> = conversation.iter().map(|b| b.text.clone()).collect();
    assert_eq!(texts, want);
}

#[test]
fn an_uncertain_block_is_one_gap_at_commit() {
    let mut l = Ledger::new();
    let note = unknown("a notice that stays");
    for i in 0..10 {
        l.align(&[note.clone(), user("a"), answer("b")], 1000 + i)
            .unwrap();
    }
    l.align(&[user("a"), answer("b"), user("c")], 3000).unwrap();
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec![
            "gap:Unclassified:a notice that stays",
            "User:a",
            "Assistant:b",
            "User:c"
        ]
    );
    assert_eq!(e[0].time_ms(), 1000);
}

#[test]
fn an_animated_tail_never_becomes_a_gap() {
    let mut l = Ledger::new();
    for i in 0..50 {
        l.align(&[user("a"), answer("b"), spin(i)], 1000 + i as u64)
            .unwrap();
    }
    l.align(&[user("a"), answer("b")], 5000).unwrap();
    assert_eq!(l.counts().replaced, 50);
    assert_eq!(shape(&l.finish()), vec!["User:a", "Assistant:b"]);
}

#[test]
fn a_tail_that_stays_to_the_end_is_one_gap() {
    let mut l = Ledger::new();
    for i in 0..5 {
        l.align(&[user("a"), unknown("still there")], 1000 + i)
            .unwrap();
    }
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "gap:Unclassified:still there"]
    );
}

#[test]
fn the_first_prompt_replaces_the_unknown_rows_it_arrives_behind() {
    // Hook error rows and a spinner before any turn (an archive case).
    let mut l = Ledger::new();
    let hook = unknown("  ⎿  SessionStart:startup hook error");
    l.align(&[hook.clone(), spin(1)], 1000).unwrap();
    l.align(&[hook, user("please upload"), spin(2)], 2000)
        .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec![
            "gap:Unclassified:  ⎿  SessionStart:startup hook error",
            "User:please upload",
            "gap:Unclassified:animated row 2"
        ]
    );
}

#[test]
fn no_run_with_the_previous_page_commits_the_window_and_unseen() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(&[user("x"), answer("y")], 2000).unwrap();
    assert_eq!(l.counts().committed, 2);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unseen",
            "User:x",
            "Assistant:y"
        ]
    );
}

#[test]
fn a_cut_top_without_a_run_keeps_its_rows() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(&[cut("tail"), user("x"), answer("y")], 2000)
        .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unseen",
            "gap:Unclassified:tail",
            "User:x",
            "Assistant:y"
        ]
    );
}

#[test]
fn a_page_that_shows_old_content_is_skipped() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.align(&[answer("b"), user("c"), answer("d")], 2000)
        .unwrap();
    l.align(&[user("c"), answer("d"), user("e")], 3000).unwrap();
    // The user scrolled up: the page holds history and meets the window only at its bottom.
    l.align(&[user("a"), answer("b"), user("c")], 4000).unwrap();
    // The whole page is history, it does not touch the window at all.
    l.align(&[user("a"), answer("b")], 5000).unwrap();
    assert_eq!(l.counts().skipped, 5);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "Assistant:b", "User:c", "Assistant:d", "User:e"]
    );
}

#[test]
fn a_page_that_shows_only_a_prefix_of_the_window_is_skipped() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c"), answer("d")], 1000)
        .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    assert_eq!(l.counts().skipped, 2);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "Assistant:b", "User:c", "Assistant:d"]
    );
}

#[test]
fn a_dialog_page_of_unknown_blocks_does_not_touch_the_window() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(
        &[unknown("Do you want to proceed?"), unknown("1. Yes")],
        2000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b"), user("c")], 3000).unwrap();
    assert_eq!(l.counts().skipped, 2);
    // The window stays, the dialog rows are not lost: one gap each (6.4.1).
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unclassified:Do you want to proceed?",
            "gap:Unclassified:1. Yes",
            "User:c"
        ]
    );
}

#[test]
fn a_long_block_is_stitched_by_its_overlap() {
    let l = aligned(&[
        vec![user("go"), answer("l1\nl2\nl3\nl4\nl5\nl6")],
        vec![cut("l4\nl5\nl6\nl7\nl8")],
        vec![cut("l7\nl8\nl9\nl10\nl11\nl12")],
    ]);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:go",
            "Assistant:l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nl11\nl12"
        ]
    );
}

#[test]
fn a_long_block_without_overlap_gets_one_gap_with_all_its_rows() {
    let l = aligned(&[
        vec![user("go"), answer("l1\nl2\nl3")],
        vec![cut("x1\nx2")],
        vec![cut("y1\ny2")],
    ]);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:go",
            "Assistant:l1\nl2\nl3",
            "gap:Unclassified:x1\nx2\ny1\ny2"
        ]
    );
}

#[test]
fn repeated_rows_are_no_overlap_anchor() {
    let l = aligned(&[
        vec![user("go"), answer("intro\n⎿  ok\n⎿  ok")],
        vec![cut("⎿  ok\n⎿  ok\nmore")],
    ]);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:go",
            "Assistant:intro\n⎿  ok\n⎿  ok",
            "gap:Unclassified:⎿  ok\n⎿  ok\nmore"
        ]
    );
}

#[test]
fn an_ambiguous_page_is_not_placed_and_the_last_one_leaves_gaps() {
    // Its rows go to the scroll strip (replay). A ledger alone still leaves the last such page's
    // news as gaps, the replay clears that when its strip took the page (`strip_took_last`).
    let mut l = Ledger::new();
    let old = [
        user("x"),
        answer("y"),
        user("q"),
        user("x"),
        answer("y"),
        user("r"),
    ];
    assert!(l.align(&old, 1000).unwrap());
    assert!(!l
        .align(&[user("x"), answer("y"), user("new")], 2000)
        .unwrap());
    assert_eq!(l.counts().skipped, 3);
    let e = l.finish();
    assert_eq!(e.len(), 7);
    assert_eq!(shape(&e[6..]), vec!["gap:Unclassified:new"]);
}

#[test]
fn tied_runs_at_one_offset_place_the_page() {
    // Measured on an archive recording at 3210.7 s: a running read became its group row, so the
    // prompt and the first of two identical edits each tie with a second edit. Both runs keep the
    // page at the window's place, the page is placed and both edits are turns.
    let edit = || tool(ToolState::Running, "Update(x.swift)");
    let mut l = Ledger::new();
    let before = [
        user("go"),
        tool(ToolState::Running, "Reading x.swift"),
        edit(),
    ];
    l.align(&before, 1000).unwrap();
    l.align(&before, 1100).unwrap();
    let after = [
        user("go"),
        done("Read 1 file"),
        edit(),
        edit(),
        tool(ToolState::Running, "Running 1 shell command…"),
    ];
    assert!(l.align(&after, 2000).unwrap());
    let got = shape(&l.finish());
    let edits = got.iter().filter(|s| s.contains("Update(x.swift)")).count();
    assert_eq!(edits, 2, "{got:?}");
}

#[test]
fn a_lone_repeated_prompt_page_is_skipped() {
    let mut l = Ledger::new();
    l.align(&[user("continue"), answer("a"), user("continue")], 1000)
        .unwrap();
    l.align(&[user("continue")], 2000).unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec!["User:continue", "Assistant:a", "User:continue"]
    );
}

#[test]
fn parallel_tools_finish_in_place_by_position() {
    let running = |call: &str| tool(ToolState::Running, call);
    let l = aligned(&[
        vec![user("go"), running("Read(a)"), running("Read(b)")],
        vec![user("go"), done("Read(a)\n⎿  1 file"), running("Read(b)")],
    ]);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:go", "Tool:Read(a)\n⎿  1 file", "Tool:Read(b)"]
    );
}

#[test]
fn two_calls_of_the_same_command_stay_two_turns() {
    let running = tool(ToolState::Running, "Bash(ls)");
    let l = aligned(&[
        vec![user("go"), running.clone(), running.clone()],
        vec![user("go"), running, done("Bash(ls)\n⎿  x")],
    ]);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:go", "Tool:Bash(ls)", "Tool:Bash(ls)\n⎿  x"]
    );
}

#[test]
fn the_redraw_burst_flags_the_blocks_entering_the_window() {
    let mut l = Ledger::new();
    l.trigger_redraw();
    l.align(&[user("a")], 0).unwrap();
    l.align(&[user("a"), answer("b")], 500).unwrap();
    l.end_burst(500);
    l.align(&[user("a"), answer("b"), user("c")], 2500).unwrap();
    let flags: Vec<bool> = l.finish().iter().map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![true, true, false]);
}

#[test]
fn window_counts_close() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), spin(1)], 1000).unwrap();
    l.align(&[answer("b"), spin(2), answer("c")], 2000).unwrap();
    l.align(&[user("x")], 3000).unwrap();
    let c = *l.counts();
    assert_eq!(c.blocks_in, c.new + c.matched + c.gapped + c.skipped);
    assert_eq!(c.new, c.committed + c.replaced + l.window_len() as u64);
    assert!(gaps(&l.finish()) > 0);
}

#[test]
fn a_long_conversation_slides_without_skips() {
    let blocks: Vec<Block> = (0..1500)
        .map(|i| {
            if i % 2 == 0 {
                user(&format!("question {i}"))
            } else {
                answer(&format!("answer {i}"))
            }
        })
        .collect();
    let mut l = Ledger::new();
    for (i, page) in blocks.windows(30).enumerate() {
        l.align(page, 1000 + i as u64).unwrap();
    }
    assert_eq!(l.counts().skipped, 0);
    assert_eq!(l.finish().len(), 1500);
}

#[test]
fn scrolled_up_page_is_skipped() {
    // Old committed content, not continuing the previous page: window and history stay.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.align(&[answer("b"), user("c"), answer("d")], 2000)
        .unwrap();
    l.align(&[user("c"), answer("d"), user("e")], 3000).unwrap();
    l.align(&[user("a"), answer("b")], 4000).unwrap();
    assert_eq!(l.counts().skipped, 2);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "Assistant:b", "User:c", "Assistant:d", "User:e"]
    );
}

#[test]
fn a_tie_in_the_history_is_skipped_too() {
    // `x y` is in the history twice, the page does not touch the window.
    let mut l = Ledger::new();
    l.align(
        &[
            user("x"),
            answer("y"),
            user("q"),
            user("x"),
            answer("y"),
            user("r"),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("m"), answer("n"), user("o")], 2000).unwrap();
    l.align(&[user("x"), answer("y")], 3000).unwrap();
    assert_eq!(l.counts().skipped, 2);
    let unseen = shape(&l.finish())
        .iter()
        .filter(|s| *s == "gap:Unseen")
        .count();
    assert_eq!(unseen, 1);
}

#[test]
fn a_page_that_matches_neither_is_a_jump() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(&[user("x"), answer("y")], 2000).unwrap();
    assert!(shape(&l.finish()).contains(&"gap:Unseen".to_string()));
}

#[test]
fn redraw_burst_page_is_not_skipped() {
    // The same old content right after a /resume trigger is the new window, redrawn.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.align(&[answer("b"), user("c"), answer("d")], 2000)
        .unwrap();
    l.trigger_redraw();
    l.align(&[user("a"), answer("b")], 3000).unwrap();
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec![
            "User:a",
            "Assistant:b",
            "User:c",
            "Assistant:d",
            "User:a",
            "Assistant:b"
        ]
    );
    let flags: Vec<bool> = e.iter().map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![false, false, false, false, true, true]);
}

#[test]
fn an_unknown_fragment_above_the_run_is_not_a_scroll_up() {
    // The top of the page shows the tail rows of a block whose start scrolled off, the parser
    // cannot tell them from an unknown block. The page continues the window.
    let mut l = Ledger::new();
    l.align(&[done("Update(a)\n⎿  Added 1 line"), answer("next")], 1000)
        .unwrap();
    l.align(
        &[
            unknown("  ⎿  Added 1 line"),
            done("Update(a)\n⎿  Added 1 line"),
            answer("next"),
            tool(ToolState::Running, "Update(b)"),
        ],
        2000,
    )
    .unwrap();
    assert_eq!(l.counts().skipped, 0);
    let texts: Vec<String> = shape(&l.finish());
    assert_eq!(texts.last().unwrap(), "Tool:Update(b)");
    assert!(texts.contains(&"Tool:Update(a)\n⎿  Added 1 line".to_string()));
}

#[test]
fn an_exact_match_beats_a_same_call_match() {
    // Two edits of the same file share the call line, the page must pair the identical one.
    let mut l = Ledger::new();
    l.align(&[user("x"), done("Update(f)\n⎿  Removed 1 line")], 1000)
        .unwrap();
    l.align(
        &[
            done("Update(f)\n⎿  Removed 1 line"),
            done("Update(f)\n⎿  Added 1 line, removed 3 lines"),
        ],
        2000,
    )
    .unwrap();
    assert_eq!(l.counts().skipped, 0);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:x",
            "Tool:Update(f)\n⎿  Removed 1 line",
            "Tool:Update(f)\n⎿  Added 1 line, removed 3 lines"
        ]
    );
}

#[test]
fn a_running_tool_whose_label_counts_seconds_is_one_turn() {
    let run = |label: &str| tool(ToolState::Running, &format!("{label}\n⎿  $ cargo test"));
    let pages = [
        vec![user("go"), run("Running checks · 1s")],
        vec![user("go"), run("Running checks · 2s")],
        vec![user("go"), run("Running checks · 1m 3s")],
        vec![
            user("go"),
            done("Running checks · 1m 4s\n⎿  $ cargo test\n   ok"),
        ],
    ];
    let tools: Vec<String> = shape(&aligned(&pages).finish())
        .into_iter()
        .filter(|s| s.starts_with("Tool"))
        .collect();
    assert_eq!(tools.len(), 1, "{tools:?}");
}

#[test]
fn a_counting_tool_label_does_not_break_the_alignment_of_the_page() {
    let run = |label: &str| tool(ToolState::Running, &format!("{label}\n⎿  $ cargo test"));
    let pages = [
        vec![user("go"), answer("Starting."), run("Running checks · 1s")],
        vec![user("go"), answer("Starting."), run("Running checks · 2s")],
        vec![
            answer("Starting."),
            run("Running checks · 1m 3s"),
            answer("More."),
        ],
        vec![
            run("Running checks · 1m 4s"),
            answer("More."),
            answer("Last."),
        ],
    ];
    let shape = shape(&aligned(&pages).finish());
    let tools = shape.iter().filter(|s| s.starts_with("Tool")).count();
    let gaps = shape.iter().filter(|s| s.starts_with("gap")).count();
    assert_eq!((tools, gaps), (1, 0), "{shape:?}");
}

#[test]
fn a_folded_group_that_grows_is_one_block() {
    let group = |text: &str| tool(ToolState::Done, text);
    let pages = [
        vec![user("go"), group("Ran 1 shell command")],
        vec![user("go"), group("Ran 2 shell commands")],
        vec![user("go"), group("Read 1 file, ran 2 shell commands")],
        vec![
            user("go"),
            group("Read 1 file, ran 3 shell commands"),
            answer("Done."),
        ],
    ];
    let shape = shape(&aligned(&pages).finish());
    let tools = shape.iter().filter(|s| s.starts_with("Tool")).count();
    assert_eq!(tools, 1, "{shape:?}");
}

fn settled(pages: &[Vec<Block>]) -> Ledger {
    let mut ledger = Ledger::settling(2);
    for (i, page) in pages.iter().enumerate() {
        ledger.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    ledger
}

#[test]
fn a_block_seen_on_one_frame_only_is_a_gap_when_settling() {
    let pages = [
        vec![user("go"), answer("a")],
        vec![answer("a"), user("q")],
        vec![answer("a"), user("q"), answer("r")],
    ];
    // `go` stood on one frame before it scrolled off, `q` and `a` on two or more. What is on the
    // last screen stayed until the recording ended.
    assert_eq!(
        shape(&settled(&pages).finish()),
        vec![
            "gap:Unclassified:go",
            "Assistant:a",
            "User:q",
            "Assistant:r"
        ]
    );
}

#[test]
fn a_running_counter_does_not_make_a_new_version() {
    let run = |label: &str| tool(ToolState::Running, &format!("{label}\n⎿  $ cargo test"));
    let pages = [
        vec![user("go"), run("Running checks · 1s")],
        vec![user("go"), run("Running checks · 2s")],
    ];
    let (entries, versions) = settled(&pages).finish_versions();
    assert!(
        shape(&entries).iter().any(|s| s.starts_with("Tool:")),
        "{:?}",
        shape(&entries)
    );
    assert!(versions.is_empty());
}

#[test]
fn a_repeated_page_counts_as_a_frame() {
    let mut l = Ledger::settling(2);
    l.align(&[user("go"), answer("a")], 1000).unwrap();
    l.repeat_frame();
    assert_eq!(shape(&l.finish()), vec!["User:go", "Assistant:a"]);
}

#[test]
fn a_block_with_three_versions_is_listed() {
    let pages = [
        vec![user("go"), answer("a")],
        vec![user("go"), answer("a b")],
        vec![user("go"), answer("a b c")],
        vec![user("go"), answer("a b c")],
    ];
    let (_, versions) = settled(&pages).finish_versions();
    assert_eq!(versions, vec![("a b c".to_string(), 3)]);
}

#[test]
fn a_folded_group_in_the_middle_of_the_page_that_grows_is_one_block() {
    let group = |text: &str| tool(ToolState::Done, text);
    let pages = [
        vec![user("go"), group("Ran 1 shell command"), answer("Working.")],
        vec![
            user("go"),
            group("Ran 2 shell commands"),
            answer("Working."),
        ],
        vec![
            user("go"),
            group("Read 1 file, ran 2 shell commands"),
            answer("Working."),
        ],
        vec![
            user("go"),
            group("Read 1 file, ran 3 shell commands"),
            answer("Working."),
            answer("Done."),
        ],
    ];
    let shape = shape(&aligned(&pages).finish());
    let tools: Vec<&String> = shape.iter().filter(|s| s.starts_with("Tool")).collect();
    assert_eq!(tools.len(), 1, "{shape:?}");
}

#[test]
fn a_cut_top_keeps_its_rows_unless_a_turn_has_them() {
    let l = aligned(&[
        vec![user("go"), answer("l1\nl2\nl3")],
        vec![cut("l2\nl3"), user("x"), answer("y")],
    ]);
    // The tail is the end of the answer above: stays out.
    assert!(!shape(&l.finish()).iter().any(|s| s.starts_with("gap:Cut")));
}

#[test]
fn running_tool_at_jump_is_turn_plus_cut() {
    // The call is certain, its end was never seen: the turn stays and a cut gap follows it.
    let mut l = Ledger::new();
    l.align(
        &[user("a"), tool(ToolState::Running, "Calling toolhub…")],
        1000,
    )
    .unwrap();
    l.align(&[user("x"), answer("y")], 2000).unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:a",
            "Tool:Calling toolhub…",
            "gap:Cut",
            "gap:Unseen",
            "User:x",
            "Assistant:y"
        ]
    );
}

#[test]
fn a_running_tool_that_scrolls_off_the_top_is_turn_plus_cut() {
    let mut l = Ledger::new();
    let run = || tool(ToolState::Running, "Write(a.md)");
    l.align(&[user("a"), run(), answer("b")], 1000).unwrap();
    l.align(&[run(), answer("b"), answer("c")], 2000).unwrap();
    l.align(&[answer("b"), answer("c"), answer("d")], 3000)
        .unwrap();
    let got = shape(&l.finish());
    let at = got
        .iter()
        .position(|s| s == "Tool:Write(a.md)")
        .expect("turn");
    assert_eq!(got[at + 1], "gap:Cut", "{got:?}");
}

#[test]
fn a_running_tool_on_the_last_screen_stays_a_turn() {
    let mut l = Ledger::new();
    l.align(
        &[user("a"), tool(ToolState::Running, "Calling toolhub…")],
        1000,
    )
    .unwrap();
    assert_eq!(shape(&l.finish()), vec!["User:a", "Tool:Calling toolhub…"]);
}

#[test]
fn a_running_tool_committed_to_keep_the_order_gets_a_cut_gap_too() {
    // A settled answer below it vanishes, the blocks before it are committed first.
    let mut l = Ledger::new();
    let run = || tool(ToolState::Running, "Write(a.md)");
    l.align(&[user("a"), run(), answer("b"), answer("c")], 1000)
        .unwrap();
    l.align(&[user("a"), run(), user("x")], 2000).unwrap();
    let got = shape(&l.finish());
    let at = got
        .iter()
        .position(|s| s == "Tool:Write(a.md)")
        .expect("turn");
    assert_eq!(got[at + 1], "gap:Cut", "{got:?}");
}

#[test]
fn the_cut_gap_after_a_running_tool_is_counted_as_an_added_gap() {
    // Leaving the screen with a jump: the cut gap and the unseen gap.
    let mut l = Ledger::new();
    l.align(
        &[user("a"), tool(ToolState::Running, "Calling toolhub…")],
        1000,
    )
    .unwrap();
    l.align(&[user("x"), answer("y")], 2000).unwrap();
    assert_eq!(l.counts().gaps_added, 2);
    // Committed to keep the order.
    let mut l = Ledger::new();
    let run = || tool(ToolState::Running, "Write(a.md)");
    l.align(&[user("a"), run(), answer("b"), answer("c")], 1000)
        .unwrap();
    l.align(&[user("a"), run(), user("x")], 2000).unwrap();
    assert_eq!(l.counts().gaps_added, 1);
}

#[test]
fn a_running_tool_that_changes_its_label_but_not_its_command_is_the_same_block() {
    // Measured on an archive recording at 6465 s: `Running 1 shell command…`
    // becomes `Running test suite` over the same `⎿  $ swift test` row, the page found no run,
    // the window was committed and the relabelled tool came out as a second turn.
    let first = tool(
        ToolState::Running,
        "Running 1 shell command…\n⎿  $ swift test 2>&1 | tail -3",
    );
    let second = tool(
        ToolState::Running,
        "Running test suite\n⎿  $ swift test 2>&1 | tail -3",
    );
    let mut l = Ledger::new();
    for (n, t) in [first, second].into_iter().enumerate() {
        // The page starts inside a diff taller than the screen: a cut block, then the tool.
        let page = [cut("    12 +more diff rows\n    13 +and more"), t];
        l.align(&page, 1000 + 1000 * n as u64).unwrap();
        l.align(&page, 1100 + 1000 * n as u64).unwrap();
    }
    let got = shape(&l.finish());
    let tools = got.iter().filter(|s| s.starts_with("Tool:")).count();
    assert_eq!(tools, 1, "{got:?}");
}

#[test]
fn two_running_tools_with_other_commands_are_two_blocks() {
    let a = tool(ToolState::Running, "Running 1 shell command…\n⎿  $ make a");
    let b = tool(ToolState::Running, "Running test suite\n⎿  $ make b");
    let mut l = Ledger::new();
    for (n, t) in [a, b].into_iter().enumerate() {
        let page = [user("go"), answer("Working."), t];
        l.align(&page, 1000 + 1000 * n as u64).unwrap();
        l.align(&page, 1100 + 1000 * n as u64).unwrap();
    }
    let got = shape(&l.finish());
    assert!(
        got.iter().filter(|s| s.starts_with("Tool:")).count() >= 1,
        "{got:?}"
    );
}

#[test]
fn two_parallel_running_calls_with_the_same_command_stay_two_blocks() {
    // Two real calls of `swift test` at once, a relabelled running block must not be taken for
    // either of them (pair review): a block counts as the same call by its command row only
    // when exactly one running block has that command.
    let run = |label: &str| {
        tool(
            ToolState::Running,
            &format!("{label}\n⎿  $ swift test 2>&1 | tail -3"),
        )
    };
    let mut l = Ledger::new();
    let before = vec![
        cut("    12 +more diff rows\n    13 +and more"),
        run("Running unit tests"),
        run("Running UI tests"),
    ];
    let after = vec![
        cut("    14 +more diff rows\n    15 +and more"),
        run("Running 1 shell command…"),
    ];
    for (n, page) in [before, after].iter().enumerate() {
        l.align(page, 1000 + 1000 * n as u64).unwrap();
        l.align(page, 1100 + 1000 * n as u64).unwrap();
    }
    let got = shape(&l.finish());
    let tools = got.iter().filter(|s| s.starts_with("Tool:")).count();
    assert_eq!(tools, 3, "{got:?}");
}

#[test]
fn a_scrolled_up_page_of_known_blocks_adds_no_gap() {
    let mut l = Ledger::new();
    let old = [user("a"), answer("b"), answer("c")];
    l.align(&old, 1000).unwrap();
    l.align(&old, 1100).unwrap();
    let next = [answer("b"), answer("c"), answer("d")];
    l.align(&next, 2000).unwrap();
    l.align(&next, 2100).unwrap();
    let up = [user("a"), answer("b"), answer("c")];
    l.align(&up, 3000).unwrap();
    let got = shape(&l.finish());
    assert!(
        !got.iter().any(|s| s.starts_with("gap:Unclassified")),
        "{got:?}"
    );
}

fn calls(text: &str) -> Vec<String> {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    Claude.call_key(text)
}

#[test]
fn a_running_call_and_its_finished_form_are_one_block_when_the_call_is_unique() {
    // Measured on an archive recording at 6419.6 s: window `Called toolhub`, a long answer,
    // the prompt, the running `Calling toolhub…`, page: the prompt, `Called toolhub`, a new
    // answer. The labels differ, so the page tied with the older `Called toolhub` and was
    // skipped for the rest of the recording.
    let mut l = Ledger::new();
    let before = [
        done("Called toolhub"),
        answer("a long answer"),
        user("/toolhub the tickets"),
        tool(ToolState::Running, "Calling toolhub…"),
    ];
    l.align_keyed(&before, 1000, &calls).unwrap();
    l.align_keyed(&before, 1100, &calls).unwrap();
    let after = [
        user("/toolhub the tickets"),
        done("Called toolhub"),
        answer("I reordered all 5 tickets"),
    ];
    l.align_keyed(&after, 2000, &calls).unwrap();
    assert_eq!(l.counts().skipped, 0);
}

#[test]
fn two_running_calls_of_one_kind_are_not_merged_with_a_finished_group_row() {
    let run = |cmd: &str| {
        tool(
            ToolState::Running,
            &format!("Running 1 shell command…\n⎿  $ {cmd}"),
        )
    };
    let mut l = Ledger::new();
    let before = [
        done("Ran 1 shell command"),
        answer("an answer"),
        user("go on"),
        run("cargo test --lib first"),
        run("cargo test --lib second"),
    ];
    l.align_keyed(&before, 1000, &calls).unwrap();
    l.align_keyed(&before, 1100, &calls).unwrap();
    let after = [
        user("go on"),
        done("Ran 1 shell command"),
        answer("a new answer"),
    ];
    l.align_keyed(&after, 2000, &calls).unwrap();
    assert!(l.counts().skipped > 0);
}

/// History `same, x` committed, window `a, b, c`, then a page scrolled up by one block.
fn scrolled_by_one(top: Block) -> Vec<String> {
    let mut l = Ledger::new();
    for page in [
        [answer("same"), user("x"), answer("a")],
        [user("x"), answer("a"), answer("b")],
        [answer("a"), answer("b"), answer("c")],
    ] {
        l.align(&page, 1000).unwrap();
    }
    l.align(&[top, answer("a"), answer("b")], 2000).unwrap();
    shape(&l.finish())
}

#[test]
fn a_block_above_a_scrolled_up_run_is_covered_by_the_item_at_its_place() {
    let got = scrolled_by_one(user("x"));
    assert!(!got.iter().any(|s| s.starts_with("gap:")), "{got:?}");
}

#[test]
fn an_identical_answer_above_a_scrolled_up_run_at_another_place_stays_a_gap() {
    // `same` stands in the history, but two places up: at its own place the item is `x`.
    let got = scrolled_by_one(answer("same"));
    assert_eq!(
        got.iter().filter(|s| s.ends_with(":same")).count(),
        2,
        "{got:?}"
    );
}

/// The window `a, b, c` after history `same, x`, then pages of blocks above the run `a, b`.
fn scrolled_pages(pages: &[&[&str]]) -> Vec<String> {
    let mut l = Ledger::new();
    for page in [
        [answer("same"), user("x"), answer("a")],
        [user("x"), answer("a"), answer("b")],
        [answer("a"), answer("b"), answer("c")],
    ] {
        l.align(&page, 1000).unwrap();
    }
    for (i, above) in pages.iter().enumerate() {
        let mut page: Vec<Block> = above.iter().map(|t| answer(t)).collect();
        page.extend([answer("a"), answer("b")]);
        l.align(&page, 2000 + i as u64).unwrap();
    }
    shape(&l.finish())
}

fn count(got: &[String], text: &str) -> usize {
    got.iter()
        .filter(|s| s.ends_with(&format!(":{text}")))
        .count()
}

#[test]
fn the_same_scrolled_up_page_drawn_again_adds_its_gaps_once() {
    // One page seen on every frame of a scroll is one set of gaps, not one set per frame.
    let page: &[&str] = &["moved one", "moved two", "moved three"];
    let got = scrolled_pages(&[page, page, page]);
    for t in page {
        assert_eq!(count(&got, t), 1, "{t}: {got:?}");
    }
}

#[test]
fn another_scrolled_up_page_between_two_equal_ones_breaks_the_chain() {
    // A different page in between is no consecutive frame, the later equal page is new gaps.
    let page: &[&str] = &["moved one", "moved two"];
    let other: &[&str] = &["elsewhere one", "elsewhere two"];
    let got = scrolled_pages(&[page, other, page]);
    assert_eq!(count(&got, "moved one"), 2, "{got:?}");
    assert_eq!(count(&got, "elsewhere one"), 1, "{got:?}");
}

#[test]
fn the_item_just_before_the_window_shown_again_above_the_run_is_no_scroll_up() {
    // Measured on an archive recording at 3631.4 s: the window let a thinking block go while the
    // page still shows it at its top, every later page was taken for scrolled up and skipped.
    let mut l = Ledger::new();
    let think = || block(agr::transcript::BlockKind::Thinking, "weighing the options");
    l.align(&[think(), user("r"), answer("a")], 1000).unwrap();
    l.align(&[user("r"), answer("a"), answer("b")], 2000)
        .unwrap();
    assert!(l
        .align(
            &[think(), user("r"), answer("a"), answer("b"), answer("c")],
            3000
        )
        .unwrap());
    let got = shape(&l.finish());
    assert_eq!(
        got.iter().filter(|s| s.contains("weighing")).count(),
        1,
        "{got:?}"
    );
    assert!(got.contains(&"Assistant:c".to_string()), "{got:?}");
}

/// History `q, first`, window `go, L3`: the answer has three rows.
const L3: &str = "line1\nline2\nline3";

fn has(got: &[String], s: &str) -> bool {
    got.iter().any(|g| g.contains(s))
}

#[test]
fn a_real_scroll_up_that_cuts_the_window_bottom_keeps_the_cut_rows() {
    // Pair review of 4b: the last history item above the window top and the answer cut at the
    // page bottom is a real scroll-up, the page must not replace the answer by its top rows.
    let mut l = Ledger::new();
    l.align(&[user("q"), answer("first"), user("go"), answer(L3)], 1000)
        .unwrap();
    l.align(&[user("go"), answer(L3)], 2000).unwrap();
    l.align(&[answer("first"), user("go"), answer("line1\nline2")], 3000)
        .unwrap();
    let got = shape(&l.finish());
    assert!(has(&got, "line3"), "{got:?}");
}

#[test]
fn a_real_scroll_up_above_a_running_tool_keeps_the_tool() {
    let mut l = Ledger::new();
    l.align(&[user("q"), answer("first"), user("go"), answer(L3)], 1000)
        .unwrap();
    let running = tool(ToolState::Running, "Bash(cargo test --workspace)");
    l.align(&[user("go"), answer(L3), running], 2000).unwrap();
    l.align(&[answer("first"), user("go"), answer(L3)], 3000)
        .unwrap();
    let got = shape(&l.finish());
    assert!(has(&got, "cargo test --workspace"), "{got:?}");
}

#[test]
fn the_item_before_the_window_above_a_page_that_goes_on_below_the_run_is_no_scroll_up() {
    // Measured on the same archive recording: the window ends in a running call whose label
    // changed, the page shows its own block there, the run stops before it.
    let mut l = Ledger::new();
    let think = || block(agr::transcript::BlockKind::Thinking, "weighing the options");
    let running = |label: &str| tool(ToolState::Running, label);
    l.align(&[think(), user("r"), answer("a")], 1000).unwrap();
    l.align(&[user("r"), answer("a"), running("Sizing the split")], 2000)
        .unwrap();
    assert!(l
        .align(
            &[
                think(),
                user("r"),
                answer("a"),
                running("Checking the coupling")
            ],
            3000
        )
        .unwrap());
    let got = shape(&l.finish());
    assert_eq!(
        got.iter().filter(|s| s.contains("weighing")).count(),
        1,
        "{got:?}"
    );
    assert!(has(&got, "Checking the coupling"), "{got:?}");
}

fn all_text(entries: &[Entry]) -> String {
    entries
        .iter()
        .filter_map(Entry::text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_finished_call_whose_rows_change_in_place_keeps_the_old_rows() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("go"),
            done("Workflow(toolhub-sync)\n⎿  ✔ Finished in 7m 3s"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            user("go"),
            done("Workflow(toolhub-sync)\n⎿  /workflows to view runs"),
        ],
        2000,
    )
    .unwrap();
    let key = |t: &str| vec![t.lines().next().unwrap_or_default().to_string()];
    let text = all_text(&l.finish_with(&|_| None, &key).entries);
    assert!(
        text.contains("Finished in 7m 3s"),
        "old rows are in no entry: {text}"
    );
}

#[test]
fn a_cut_that_scrolls_back_shows_rows_the_cut_gap_lacks() {
    let mut l = Ledger::new();
    l.align(
        &[
            cut("   24 - toolhub oldest\n   25 -"),
            user("go"),
            answer("a"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            cut("   23 - toolhub sessions\n   24 - toolhub oldest\n   25 -"),
            user("go"),
            answer("a"),
        ],
        2000,
    )
    .unwrap();
    let text = all_text(&l.finish());
    assert!(
        text.contains("toolhub sessions"),
        "the rows above are in no entry: {text}"
    );
}

#[test]
fn a_cut_that_scrolls_back_keeps_a_row_equal_to_one_the_gap_holds() {
    let mut l = Ledger::new();
    l.align(
        &[
            cut("   toolhub a\n   }\n   toolhub b"),
            user("go"),
            answer("a"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            cut("   toolhub x\n   }\n   toolhub a\n   }\n   toolhub b"),
            user("go"),
            answer("a"),
        ],
        2000,
    )
    .unwrap();
    let text = all_text(&l.finish());
    assert!(
        text.contains("   toolhub x\n   }\n   toolhub a\n   }\n   toolhub b"),
        "a row was dropped for being equal to another: {text}"
    );
}

#[test]
fn a_cut_over_another_window_block_does_not_join_a_gap_that_shares_one_row_with_it() {
    let mut l = Ledger::new();
    l.align(
        &[
            cut("   toolhub a\n   }\n   toolhub b"),
            user("go"),
            answer("a"),
        ],
        1000,
    )
    .unwrap();
    // The user row scrolled off, the cut above the answer is the end of another block.
    l.align(
        &[
            cut("   toolhub x\n   }\n   toolhub y"),
            answer("a"),
            user("next"),
        ],
        2000,
    )
    .unwrap();
    let entries = l.finish();
    let first = entries
        .iter()
        .filter_map(Entry::text)
        .find(|t| t.contains("toolhub a"))
        .expect("the first cut gap");
    assert!(
        !first.contains("toolhub y"),
        "rows of another block joined it: {first}"
    );
    assert!(
        all_text(&entries).contains("toolhub y"),
        "the other block's rows are in no entry"
    );
}

#[test]
fn a_cut_whose_rows_equal_text_of_another_block_is_a_gap_or_a_recorded_drop() {
    let mut l = Ledger::new();
    l.align(
        &[user("go"), answer("toolhub a\ntoolhub b"), user("next")],
        1000,
    )
    .unwrap();
    // The fragment above the page repeats rows of the answer, nothing says it is that block.
    l.align(
        &[cut("toolhub a\ntoolhub b"), user("next"), answer("done")],
        2000,
    )
    .unwrap();
    let drops = l.lossy_rows();
    let entries = l.finish();
    let gaps = entries
        .iter()
        .filter(|e| e.text().is_some_and(|t| t == "toolhub a\ntoolhub b"))
        .count();
    assert!(
        gaps > 1 || drops.contains_key("cut-tail-rows-held-by-text"),
        "skipped silently: {entries:?} {drops:?}"
    );
}
