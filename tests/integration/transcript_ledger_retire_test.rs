//! Integration tests for what a page drops or replaces in the live window (ADR 6.4.1):
//! nothing settled vanishes without a gap.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger, ToolState};

fn spin(i: usize) -> Block {
    unknown(&format!("animated row {i}"))
}

#[test]
fn a_same_kind_replacement_at_the_same_position_takes_the_new_version() {
    let mut l = Ledger::new();
    l.align(&[user("go"), answer("first draft of the text")], 1000)
        .unwrap();
    l.align(&[user("go"), answer("a completely rewritten text")], 2000)
        .unwrap();
    assert_eq!(l.counts().replaced, 0);
    let e = l.finish();
    assert_eq!(
        shape(&e),
        vec!["User:go", "Assistant:a completely rewritten text"]
    );
    assert_eq!(e[1].time_ms(), 1000);
}

#[test]
fn a_settled_turn_a_page_drops_becomes_a_gap_with_its_text() {
    // `b` is settled and not the bottom block, the page shows a tool instead.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.align(&[user("a"), done("Read(x)\n⎿  1 file")], 2000)
        .unwrap();
    assert_eq!(l.counts().replaced, 1);
    assert_eq!(
        shape(&l.finish()),
        vec!["User:a", "gap:Unclassified:b", "Tool:Read(x)\n⎿  1 file"]
    );
}

#[test]
fn only_unknown_blocks_running_tools_and_the_bottom_block_are_replaced() {
    let mut l = Ledger::new();
    l.align(
        &[user("a"), tool(ToolState::Running, "Thinking…"), spin(1)],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    assert_eq!(l.counts().replaced, 2);
    assert_eq!(shape(&l.finish()), vec!["User:a", "Assistant:b"]);
}

#[test]
fn a_new_turn_next_to_a_repeated_block_is_not_skipped() {
    let mut l = Ledger::new();
    l.align(&[user("continue"), answer("done")], 1000).unwrap();
    l.align(&[user("x"), answer("y")], 2000).unwrap();
    // `continue` again plus new content, no overlap with the window.
    l.align(
        &[user("continue"), user("brand new"), answer("reply")],
        3000,
    )
    .unwrap();
    let texts: Vec<String> = shape(&l.finish());
    assert!(texts.contains(&"User:brand new".to_string()), "{texts:?}");
    assert_eq!(texts.iter().filter(|s| *s == "gap:Unseen").count(), 2);
}

#[test]
fn a_skipped_dialog_becomes_a_gap_when_the_next_page_jumps() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(
        &[unknown("Do you want to proceed?"), unknown("1. Yes")],
        2000,
    )
    .unwrap();
    l.align(&[user("x"), answer("y")], 3000).unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unclassified:Do you want to proceed?",
            "gap:Unclassified:1. Yes",
            "gap:Unseen",
            "User:x",
            "Assistant:y"
        ]
    );
}

#[test]
fn a_finished_tool_is_not_the_new_version_of_a_different_call() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("u"),
            done("Update(a)\n⎿  Added 1 line"),
            done("Update(c)\n⎿  Added 2 lines"),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("u"), tool(ToolState::Running, "Update(b)")], 2000)
        .unwrap();
    let e = shape(&l.finish());
    assert!(
        e.contains(&"gap:Unclassified:Update(a)\n⎿  Added 1 line".to_string()),
        "{e:?}"
    );
    assert_eq!(e.last().unwrap(), "Tool:Update(b)");
}

#[test]
fn the_run_at_the_end_wins_over_a_repeated_prompt_with_a_grown_answer() {
    // `continue` stands twice in the window, the answer below the second one streams on.
    let mut l = Ledger::new();
    l.align(
        &[
            user("continue"),
            answer("intro"),
            user("continue"),
            answer("Sure, I"),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("continue"), answer("Sure, I will do it")], 2000)
        .unwrap();
    assert_eq!(l.counts().skipped, 0);
    assert_eq!(
        shape(&l.finish()),
        vec![
            "User:continue",
            "Assistant:intro",
            "User:continue",
            "Assistant:Sure, I will do it"
        ]
    );
}

#[test]
fn an_unknown_fragment_that_is_the_tail_of_a_block_of_the_previous_window_adds_no_gap() {
    // The block `a` scrolled off in this slide, its last rows show at the top of the page.
    let mut l = Ledger::new();
    l.align(&[answer("l1\nl2\nl3\nl4"), user("b")], 1000)
        .unwrap();
    l.align(&[unknown("  l3\n  l4"), user("b"), answer("c")], 2000)
        .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec!["Assistant:l1\nl2\nl3\nl4", "User:b", "Assistant:c"]
    );
}

#[test]
fn a_short_text_that_only_older_history_holds_stays_a_gap() {
    // `ok` sits in an entry far back, not in the previous window: the fragment is new.
    let mut l = Ledger::new();
    let mut page: Vec<Block> = vec![answer("ok")];
    l.align(&page, 1000).unwrap();
    for i in 0..3 {
        page = vec![answer(&format!("entry {i}"))];
        l.align(&page, 2000 + i).unwrap();
        page = vec![answer(&format!("next {i}"))];
        l.align(&page, 2500 + i).unwrap();
    }
    l.align(&[unknown("ok"), answer("next 2"), user("tail")], 9000)
        .unwrap();
    let e = shape(&l.finish());
    assert!(e.contains(&"gap:Unclassified:ok".to_string()), "{e:?}");
}

#[test]
fn a_skipped_dialog_becomes_a_gap_when_the_next_page_slides() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.align(
        &[unknown("Do you want to proceed?"), unknown("1. Yes")],
        2000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b"), user("c")], 3000).unwrap();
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
fn rows_a_page_does_not_keep_are_counted_per_rule() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b\nb2"), user("c")], 1000)
        .unwrap();
    l.align(&[user("a"), done("Read(x)\n⎿  1 file")], 2000)
        .unwrap();
    // `c` was the bottom block, the page replaced it: one row.
    assert_eq!(l.lossy_rows().get("replaced-animation"), Some(&1));
}

#[test]
fn an_ambiguous_page_counts_its_rows_as_skipped() {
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
    l.align(&[user("x"), answer("y"), user("new")], 2000)
        .unwrap();
    assert_eq!(l.lossy_rows().get("skipped-ambiguous"), Some(&3));
}

fn animated(text: &str) -> Vec<agr::transcript::Block> {
    vec![user("a"), answer("b"), unknown(text)]
}

fn replaced(text: &str) -> Ledger {
    let mut l = Ledger::new();
    l.align(&animated(text), 1000).unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    l
}

#[test]
fn a_replaced_row_no_rule_holds_is_an_unclassified_gap_and_uncategorised() {
    let done = replaced("✢ Unknown variant… (3s)").finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(
        shape(&done.entries),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unclassified:✢ Unknown variant… (3s)"
        ]
    );
    assert_eq!(done.dropped.get("uncategorised"), Some(&1));
}

#[test]
fn a_replaced_row_a_rule_names_is_chrome_and_leaves_no_gap() {
    let done = replaced("✢ Spinning… (3s)")
        .finish_with(&|t| t.starts_with('✢').then_some("spinner"), &|_| {
            Vec::new()
        });
    assert_eq!(shape(&done.entries), vec!["User:a", "Assistant:b"]);
    assert_eq!(done.dropped.get("chrome:spinner"), Some(&1));
    assert_eq!(done.dropped.get("uncategorised"), None);
}

#[test]
fn a_replaced_row_a_kept_block_holds_is_superseded() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), unknown("final words")], 1000)
        .unwrap();
    l.align(
        &[user("a"), answer("b"), answer("final words are here")],
        2000,
    )
    .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert!(
        !shape(&done.entries).iter().any(|s| s.starts_with("gap")),
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(done.dropped.get("superseded"), Some(&1));
}

#[test]
fn a_row_dropped_many_times_counts_once_and_makes_one_gap() {
    let mut l = Ledger::new();
    for i in 0..5 {
        l.align(&animated("✢ Same text… (1s)"), 1000 + i).unwrap();
        l.align(&[user("a"), answer("b")], 1500 + i).unwrap();
    }
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(
        done.entries
            .iter()
            .filter(|e| e.text().is_some_and(|t| t.contains("Same text")))
            .count(),
        1
    );
    assert_eq!(done.dropped.get("uncategorised"), Some(&1));
}

#[test]
fn a_progress_row_that_names_its_call_is_superseded_by_the_block_that_holds_the_call() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            unknown("Running checks · 4s\n⎿ $ node --test tests/a.test.mjs"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[user("a"), done("Bash(node --test tests/a.test.mjs)\n⎿  ok")],
        2000,
    )
    .unwrap();
    let key = |t: &str| {
        t.lines()
            .find_map(|l| l.strip_prefix("⎿ $ "))
            .map(str::to_string)
            .into_iter()
            .collect::<Vec<_>>()
    };
    let finished = l.finish_with(&|_| None, &key);
    assert!(
        !shape(&finished.entries)
            .iter()
            .any(|s| s.starts_with("gap")),
        "{:?}",
        shape(&finished.entries)
    );
    assert_eq!(finished.dropped.get("superseded"), Some(&1));
}

fn running_shell_label() -> Vec<Block> {
    vec![
        user("a"),
        unknown("Finding the config entries\n⎿ $ lsof -iTCP:18787 -sTCP:LISTEN -n -P"),
    ]
}

#[test]
fn a_running_shell_label_is_superseded_by_a_later_group_row_that_folds_its_command() {
    // Measured on sync-gist: the finished call is drawn as `Ran 1 shell command`, no command.
    let mut l = Ledger::new();
    l.align(&running_shell_label(), 1000).unwrap();
    l.align(&[user("a"), done("Ran 1 shell command")], 2000)
        .unwrap();
    let key = |t: &str| {
        if t.contains("⎿ $ ") {
            vec!["shell command".to_string()]
        } else {
            Vec::new()
        }
    };
    let finished = l.finish_with(&|_| None, &key);
    assert!(
        !shape(&finished.entries)
            .iter()
            .any(|s| s.starts_with("gap")),
        "{:?}",
        shape(&finished.entries)
    );
    assert_eq!(finished.dropped.get("superseded"), Some(&1));
}

#[test]
fn a_group_row_from_before_the_label_does_not_supersede_it() {
    let mut l = Ledger::new();
    l.align(&[user("a"), done("Ran 1 shell command")], 1000)
        .unwrap();
    l.align(
        &[
            user("a"),
            done("Ran 1 shell command"),
            unknown("Finding the config entries\n⎿ $ lsof -iTCP:18787 -sTCP:LISTEN -n -P"),
        ],
        2000,
    )
    .unwrap();
    l.align(&[user("a"), done("Ran 1 shell command")], 3000)
        .unwrap();
    let key = |t: &str| {
        if t.contains("⎿ $ ") {
            vec!["shell command".to_string()]
        } else {
            Vec::new()
        }
    };
    let finished = l.finish_with(&|_| None, &key);
    assert_eq!(
        finished.dropped.get("uncategorised"),
        Some(&1),
        "{:?}",
        finished.dropped
    );
}

fn folded_group(text: &str) -> Block {
    let mut group = done(text);
    group.collapsed = true;
    group
}

#[test]
fn a_finished_own_row_that_a_later_group_row_folds_is_a_superseded_version_of_that_call() {
    // Measured on 0toboo3 seq 625 and 627: `Bash(… git pull …)` finished, a running label under it,
    // then both are drawn as `Read 1 file, ran 1 shell command` at the same place.
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            done("Bash(git pull -q --rebase)\n⎿  64283b1 docs"),
            tool(ToolState::Running, "Reading 1 file…"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[user("a"), folded_group("Read 1 file, ran 1 shell command")],
        2000,
    )
    .unwrap();
    let key = |t: &str| -> Vec<String> {
        t.starts_with("Reading")
            .then(|| "Read 1 file".to_string())
            .into_iter()
            .collect()
    };
    let finished = l.finish_with(&|_| None, &key);
    assert_eq!(
        shape(&finished.entries),
        vec![
            "User:a",
            "Tool:Read 1 file, ran 1 shell command",
            "gap:Collapsed"
        ],
        "{:?}",
        finished.dropped
    );
}

#[test]
fn a_finished_own_row_replaced_by_another_own_row_is_still_a_gap() {
    // Only a folded group row supersedes it, any other block at the place does not.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), done("Bash(one)\n⎿  ok")], 1000)
        .unwrap();
    l.align(&[user("a"), done("Bash(two)\n⎿  ok")], 2000)
        .unwrap();
    let finished = l.finish_with(&|_| None, &|_| Vec::new());
    assert!(
        shape(&finished.entries)
            .iter()
            .any(|s| s.contains("Bash(one)")),
        "{:?}",
        shape(&finished.entries)
    );
}

#[test]
fn the_distinct_unshown_texts_are_listed_per_rule_with_rows_and_times() {
    let l = replaced("✢ Unknown variant… (3s)");
    let texts = l.lossy_texts();
    let listed = &texts["replaced-animation"];
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].text, "✢ Unknown variant… (3s)");
    assert_eq!((listed[0].rows, listed[0].times), (1, 1));
    assert_eq!(listed[0].kind, "Unknown");
}

#[test]
fn a_dropped_tool_is_listed_with_its_kind_without_the_state() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            answer("b"),
            tool(ToolState::Running, "Bash(x)\n⎿  $ y"),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    let texts = l.lossy_texts();
    assert!(texts["replaced-animation"].iter().any(|t| t.kind == "Tool"));
}

#[test]
fn a_listed_text_keeps_its_rows_in_the_raw_field() {
    let l = replaced("first row\nsecond row");
    let listed = &l.lossy_texts()["replaced-animation"];
    assert_eq!(listed[0].text, "first row second row");
    assert_eq!(listed[0].raw, "first row\nsecond row");
}
