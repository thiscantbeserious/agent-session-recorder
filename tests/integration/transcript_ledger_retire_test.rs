//! Integration tests for what a page drops or replaces in the live window (ADR 6.4.1):
//! nothing settled vanishes without a gap.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger, ToolState};

fn spin(i: usize) -> Block {
    unknown(&format!("animated row {i}"))
}

#[test]
fn a_rewritten_answer_that_is_no_growth_is_another_block_and_the_old_text_stays_a_gap() {
    let mut l = Ledger::new();
    l.align(&[user("go"), answer("first draft of the text")], 1000)
        .unwrap();
    l.align(&[user("go"), answer("a completely rewritten text")], 2000)
        .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(
        shape(&done.entries),
        vec![
            "User:go",
            "gap:Unclassified:first draft of the text",
            "Assistant:a completely rewritten text"
        ]
    );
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
        unknown("Finding the config entries\n⎿ $ lsof -iTCP:41737 -sTCP:LISTEN -n -P"),
    ]
}

#[test]
fn a_running_shell_label_a_later_group_row_replaces_keeps_its_command_as_a_gap() {
    // The finished call is drawn as `Ran 1 shell command`, no command: the command text exists
    // only on the running label, so the label stays as a gap with its text.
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
    let s = shape(&finished.entries);
    assert!(
        s.iter()
            .any(|x| x.starts_with("gap:Unclassified:Finding the config entries")),
        "{s:?}"
    );
    assert_eq!(finished.dropped.get("uncategorised"), Some(&1));
}

#[test]
fn a_running_label_without_detail_rows_is_superseded_by_its_finished_row() {
    let mut l = Ledger::new();
    l.align(&[user("a"), unknown("Running 1 shell command…")], 1000)
        .unwrap();
    l.align(&[user("a"), done("Ran 1 shell command")], 2000)
        .unwrap();
    let key = |t: &str| {
        if t.starts_with("Running 1 shell") {
            vec!["Ran 1 shell command".to_string()]
        } else {
            Vec::new()
        }
    };
    let finished = l.finish_with(&|_| None, &key);
    assert!(!shape(&finished.entries)
        .iter()
        .any(|x| x.starts_with("gap")));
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
            unknown("Finding the config entries\n⎿ $ lsof -iTCP:41737 -sTCP:LISTEN -n -P"),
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
    let mut l = Ledger::new();
    l.align(&animated("x"), 1000).unwrap();
    l.drop_strip_row("strip-held", "✢ Unknown variant… (3s)");
    l.close().unwrap();
    let texts = l.lossy_texts();
    let listed = &texts["strip-held"];
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].text, "✢ Unknown variant… (3s)");
    assert_eq!((listed[0].rows, listed[0].times), (1, 1));
    assert_eq!(listed[0].kind, "Unknown");
}

#[test]
fn a_dropped_tool_is_listed_with_its_kind_without_the_state() {
    // An ambiguous page names no place, its blocks have no owner and no holder.
    let mut l = Ledger::new();
    let page = [
        user("x"),
        answer("y"),
        user("q"),
        user("x"),
        answer("y"),
        user("r"),
    ];
    l.align(&page, 1000).unwrap();
    l.align(
        &[
            user("x"),
            answer("y"),
            tool(ToolState::Running, "Bash(x)\n⎿  $ y"),
        ],
        2000,
    )
    .unwrap();
    let texts = l.lossy_texts();
    assert!(texts["skipped-ambiguous"].iter().any(|t| t.kind == "Tool"));
}

#[test]
fn a_listed_text_keeps_its_rows_in_the_raw_field() {
    let mut l = Ledger::new();
    l.align(&animated("x"), 1000).unwrap();
    l.drop_strip_row("strip-held", "first row\nsecond row");
    l.close().unwrap();
    let listed = &l.lossy_texts()["strip-held"];
    assert_eq!(listed[0].text, "first row second row");
    assert_eq!(listed[0].raw, "first row\nsecond row");
}

#[test]
fn a_replaced_row_that_ends_as_a_gap_of_its_own_is_held_by_that_gap() {
    let l = replaced("✢ Unknown variant… (3s)");
    let texts = l.lossy_texts();
    assert!(texts["replaced-animation"].is_empty(), "{texts:?}");
}

#[test]
fn a_later_answer_that_mentions_the_command_does_not_supersede_a_running_row() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            unknown("Listing the folder\n⎿ $ ls -la /srv/data"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            user("a"),
            answer("Run ls -la /srv/data yourself if you like"),
        ],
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
    let s = shape(&finished.entries);
    assert!(
        s.iter()
            .any(|x| x.starts_with("gap:Unclassified:Listing the folder")),
        "{s:?}"
    );
    assert_eq!(finished.dropped.get("uncategorised"), Some(&1));
}

#[test]
fn a_kept_tool_block_that_holds_the_command_only_inside_a_longer_word_does_not_supersede() {
    let mut l = Ledger::new();
    l.align(&[user("a"), unknown("Listing\n⎿ $ ls")], 1000)
        .unwrap();
    l.align(
        &[user("a"), done("Bash(false_positive_tools)\n⎿  ok")],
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
    assert_eq!(
        finished.dropped.get("uncategorised"),
        Some(&1),
        "{:?}",
        finished.dropped
    );
}

#[test]
fn a_running_label_without_detail_rows_is_superseded_by_a_later_tool_that_holds_its_key() {
    // Known limit, pinned: the label has no text of its own beyond the call it names, so any
    // later kept tool block that holds that call key as a whole word takes it over.
    let mut l = Ledger::new();
    l.align(&[user("a"), unknown("Running 1 shell command…")], 1000)
        .unwrap();
    l.align(&[user("a"), done("Ran 1 shell command"), answer("x")], 2000)
        .unwrap();
    let key = |t: &str| {
        if t.starts_with("Running 1 shell") {
            vec!["Ran 1 shell command".to_string()]
        } else {
            Vec::new()
        }
    };
    let finished = l.finish_with(&|_| None, &key);
    assert_eq!(finished.dropped.get("superseded"), Some(&1));
}

fn claude_fates(l: Ledger) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    l.finish_with(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t))
}

#[test]
fn a_replaced_running_call_glued_to_a_notice_row_stays_a_gap_with_its_command() {
    // Class A reconstruction: a teammate notice row and a running shell call drawn as one block,
    // no kept block holds the command.
    let text = "› Message from @reviewer (ctrl+o to expand)\n\n  Running 1 shell command…\n  ⎿  $ git status --short && sed -n '/## Part 3/,/## Part 4/p'\n     notes/PLAN.md";
    let done = claude_fates(replaced(text));
    let got = shape(&done.entries);
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:") && s.contains("notes/PLAN.md")),
        "{got:?} {:?}",
        done.dropped
    );
    assert_eq!(
        done.dropped.get("uncategorised"),
        Some(&1),
        "{:?}",
        done.dropped
    );
}

#[test]
fn a_replaced_running_label_of_two_calls_stays_a_gap_with_its_command() {
    // Class A reconstruction: no kept block holds the `cd … && sed …` command.
    let text = "Running 2 shell commands…\n⎿  $ cd /tmp/work/repo/store && sed -n 1,60p main.go; sed -n 210,280p main.go";
    let done = claude_fates(replaced(text));
    let got = shape(&done.entries);
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:") && s.contains("sed -n 210,280p main.go")),
        "{got:?} {:?}",
        done.dropped
    );
    assert_eq!(
        done.dropped.get("uncategorised"),
        Some(&1),
        "{:?}",
        done.dropped
    );
}

/// A running tool drawn on two pages with `first` under its label, then on two pages with `then`.
fn running_then(label: &str, first: &str, then: &str) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let page = |rows: &str| {
        vec![
            user("go"),
            answer("I'll read the files"),
            tool(ToolState::Running, &format!("{label}\n{rows}")),
        ]
    };
    let mut l = Ledger::new();
    for (n, rows) in [first, first, then, then].iter().enumerate() {
        l.align_keyed(&page(rows), 1000 + 100 * n as u64, &calls)
            .unwrap();
    }
    claude_fates(l)
}

#[test]
fn a_running_tool_whose_command_row_turns_into_another_call_keeps_the_old_command_as_a_gap() {
    // Class A reconstruction: the label stays, the command row under it shows the next call.
    let done = running_then(
        "Running 2 shell commands…",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go; sed -n 210,280p main.go",
        "⎿  $ cd /tmp/work/store && sed -n 5,9p db.go; grep -rn Start ../..",
    );
    let got = shape(&done.entries);
    assert!(
        got.iter()
            .any(|s| s.starts_with("gap:") && s.contains("sed -n 210,280p main.go")),
        "{got:?}"
    );
}

#[test]
fn a_running_tool_whose_command_row_is_still_drawn_takes_the_new_version_without_a_gap() {
    let done = running_then(
        "Running 1 shell command…",
        "⎿  $ cd /tmp/work/sto",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go",
    );
    let got = shape(&done.entries);
    assert!(!got.iter().any(|s| s.starts_with("gap:")), "{got:?}");
}

#[test]
fn a_running_tool_whose_label_changes_over_the_same_command_keeps_the_old_label_as_one_version() {
    // Decision 48 and Q1: a label drawn over in place is an earlier version of the call, generic
    // labels stay gaps. The same label over the same rows leaves no gap.
    let done = running_then(
        "Running 1 shell command…",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go",
    );
    let label_changed = {
        use agr::transcript::claude::Claude;
        use agr::transcript::Agent;
        let calls = |t: &str| Claude.call_key(t);
        let rows = "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go";
        let mut l = Ledger::new();
        for (n, label) in [
            "Running 1 shell command…",
            "Running 1 shell command…",
            "Reading the main file · 2s",
            "Reading the main file · 2s",
        ]
        .iter()
        .enumerate()
        {
            let page = [
                user("go"),
                answer("I'll read the files"),
                tool(ToolState::Running, &format!("{label}\n{rows}")),
            ];
            l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
        }
        claude_fates(l)
    };
    let got = shape(&done.entries);
    assert!(!got.iter().any(|s| s.starts_with("gap:")), "{got:?}");
    let gaps: Vec<String> = label_changed
        .entries
        .iter()
        .filter(|e| e.role() == agr::transcript::Role::Gap)
        .map(|e| {
            format!(
                "{}:{}",
                e.is_running_version(),
                e.text().unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        gaps,
        ["true:Running 1 shell command…\n⎿  $ cd /tmp/work/store && sed -n 1,60p main.go"],
        "{:?}",
        shape(&label_changed.entries)
    );
}

#[test]
fn a_kept_running_row_is_marked_a_running_version_and_a_finished_row_never_is() {
    // The page drops the bottom block: a running call, then a finished one, no kept block
    // holds either. Both stay gaps, only the running one is a version of its call.
    let fates = |state: ToolState| {
        let block = tool(state, "Running 1 shell command…\n⎿  $ make lint");
        let mut l = Ledger::new();
        l.align(&[user("a"), answer("b"), block], 1000).unwrap();
        l.align(&[user("a"), answer("b")], 2000).unwrap();
        claude_fates(l).entries
    };
    for (state, marked) in [(ToolState::Running, true), (ToolState::Done, false)] {
        let entries = fates(state);
        let gap = entries
            .iter()
            .find(|e| e.text().is_some_and(|t| t.contains("make lint")))
            .unwrap_or_else(|| panic!("{:?}", shape(&entries)));
        assert_eq!(gap.is_running_version(), marked, "{state:?}");
    }
    let turns = fates(ToolState::Running);
    assert!(turns
        .iter()
        .filter(|e| !e.text().is_some_and(|t| t.contains("make lint")))
        .all(|e| !e.is_running_version()));
}

#[test]
fn a_running_tool_whose_timer_ticks_under_a_cut_command_leaves_no_gap() {
    let done = running_then(
        "Running 1 shell command…",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go; ls -la ~/.cach…\n   (3s)",
        "⎿  $ cd /tmp/work/store && sed -n 1,60p main.go; ls -la ~/.cach…\n   (1m 4s · 3 lines)",
    );
    let got = shape(&done.entries);
    assert!(!got.iter().any(|s| s.starts_with("gap:")), "{got:?}");
}

#[test]
fn a_running_row_a_group_row_replaces_is_an_earlier_version_of_its_call_through_convert() {
    // Reconstructed cast, no hand-set mark: a running row with its command, then the finished
    // group row that folds the call and shows no command.
    use crate::helpers::claude_cast::{answer as said, frame, rows, Cast, RESET};
    use crate::helpers::transcript_lines::{assistant_text, bash, tool_result, typed, START_MS};
    use agr::transcript::claude::check_against;
    use agr::transcript::convert;
    const GREY: &str = "\x1b[38;2;153;153;153m";
    const GREEN: &str = "\x1b[38;2;78;186;101m";
    let prompt = crate::helpers::claude_cast::user("go");
    let page = |tool: String| {
        frame(
            60,
            14,
            &rows(&[prompt.clone(), said("I'll build it"), tool]),
        )
    };
    let mut cast = Cast::new(60, 14);
    cast.out(0.1, "\x1b[?1049h");
    for i in 0..3 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n  ⎿  $ make first\r\n"
            )),
        );
    }
    for _ in 0..3 {
        cast.out(
            0.5,
            page(format!("{GREEN}⏺{RESET} Ran 1 shell command\r\n")),
        );
    }
    let dir = tempfile::TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "running.cast")).unwrap();
    let lines = [
        typed("go", 1),
        assistant_text("I'll build it", 2),
        bash("b1", "make first", 3),
        tool_result("b1", 4),
    ];
    let r = check_against(&entries, &lines.concat(), START_MS, START_MS + 600_000).unwrap();
    let got: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}:{}",
                e.role(),
                e.is_running_version(),
                e.text().unwrap_or("")
            )
        })
        .collect();
    assert_eq!(r.duplicates, 0, "{got:?} {:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 1, "{got:?} {:?}", r.problems);
}

#[test]
fn a_running_row_whose_rows_vanish_for_good_keeps_its_last_command_as_an_earlier_version() {
    // Reconstructed cast: a running row with its command, then the same label with no rows that
    // never get drawn again, then the finished group row. The command was on screen and must stay.
    use crate::helpers::claude_cast::{answer as said, frame, rows, Cast, RESET};
    use crate::helpers::transcript_lines::{assistant_text, bash, tool_result, typed, START_MS};
    use agr::transcript::claude::check_against;
    use agr::transcript::convert;
    const GREY: &str = "\x1b[38;2;153;153;153m";
    const GREEN: &str = "\x1b[38;2;78;186;101m";
    let prompt = crate::helpers::claude_cast::user("go");
    let page = |tool: String| {
        frame(
            60,
            14,
            &rows(&[prompt.clone(), said("I'll build it"), tool]),
        )
    };
    let mut cast = Cast::new(60, 14);
    cast.out(0.1, "\x1b[?1049h");
    for i in 0..3 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n  ⎿  $ make first\r\n"
            )),
        );
    }
    for i in 3..6 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n"
            )),
        );
    }
    for _ in 0..3 {
        cast.out(
            0.5,
            page(format!("{GREEN}⏺{RESET} Ran 1 shell command\r\n")),
        );
    }
    let dir = tempfile::TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "vanish.cast")).unwrap();
    let lines = [
        typed("go", 1),
        assistant_text("I'll build it", 2),
        bash("b1", "make first", 3),
        tool_result("b1", 4),
    ];
    let r = check_against(&entries, &lines.concat(), START_MS, START_MS + 600_000).unwrap();
    let got: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}:{}",
                e.role(),
                e.is_running_version(),
                e.text().unwrap_or("")
            )
        })
        .collect();
    assert!(
        got.iter()
            .any(|s| s.contains(":true:") && s.contains("make first")),
        "{got:?}"
    );
    assert_eq!(r.duplicates, 0, "{got:?} {:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 1, "{got:?} {:?}", r.problems);
}

#[test]
fn a_running_row_whose_rows_vanish_and_come_back_is_one_earlier_version() {
    // Reconstructed cast: the rows under a running label vanish for a moment and come back with a
    // later timer, then the finished group row. One earlier version, no duplicate.
    use crate::helpers::claude_cast::{answer as said, frame, rows, Cast, RESET};
    use crate::helpers::transcript_lines::{assistant_text, bash, tool_result, typed, START_MS};
    use agr::transcript::claude::check_against;
    use agr::transcript::convert;
    const GREY: &str = "\x1b[38;2;153;153;153m";
    const GREEN: &str = "\x1b[38;2;78;186;101m";
    let prompt = crate::helpers::claude_cast::user("go");
    let page = |tool: String| {
        frame(
            60,
            14,
            &rows(&[prompt.clone(), said("I'll build it"), tool]),
        )
    };
    let mut cast = Cast::new(60, 14);
    cast.out(0.1, "\x1b[?1049h");
    for i in 0..3 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n  ⎿  $ make first\r\n"
            )),
        );
    }
    for i in 3..6 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n"
            )),
        );
    }
    for i in 6..9 {
        cast.out(
            0.5,
            page(format!(
                "{GREY}⏺{RESET} Building the first target · {i}s\r\n  ⎿  $ make first\r\n"
            )),
        );
    }
    for _ in 0..3 {
        cast.out(
            0.5,
            page(format!("{GREEN}⏺{RESET} Ran 1 shell command\r\n")),
        );
    }
    let dir = tempfile::TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "back.cast")).unwrap();
    let lines = [
        typed("go", 1),
        assistant_text("I'll build it", 2),
        bash("b1", "make first", 3),
        tool_result("b1", 4),
    ];
    let r = check_against(&entries, &lines.concat(), START_MS, START_MS + 600_000).unwrap();
    let got: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}:{}",
                e.role(),
                e.is_running_version(),
                e.text().unwrap_or("")
            )
        })
        .collect();
    assert!(
        got.iter()
            .any(|s| s.contains(":true:") && s.contains("make first")),
        "{got:?}"
    );
    assert_eq!(r.duplicates, 0, "{got:?} {:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 1, "{got:?} {:?}", r.problems);
}

/// Converts a reconstructed cast: a prompt and an answer, then each page of tool rows drawn
/// three times. Every entry as `role:running version:text`.
fn running_pages(pages: &[String]) -> Vec<String> {
    use crate::helpers::claude_cast::{answer as said, frame, rows, Cast};
    let prompt = crate::helpers::claude_cast::user("go");
    let mut cast = Cast::new(60, 14);
    cast.out(0.1, "\x1b[?1049h");
    for page in pages {
        for _ in 0..3 {
            let parts = rows(&[prompt.clone(), said("I'll build it"), page.clone()]);
            cast.out(0.5, frame(60, 14, &parts));
        }
    }
    let dir = tempfile::TempDir::new().unwrap();
    let entries = agr::transcript::convert(&cast.write(dir.path(), "pages.cast")).unwrap();
    entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}:{}",
                e.role(),
                e.is_running_version(),
                e.text().unwrap_or("")
            )
        })
        .collect()
}

const GREY_DOT: &str = "\x1b[38;2;153;153;153m⏺\x1b[0m";
const GREEN_DOT: &str = "\x1b[38;2;78;186;101m⏺\x1b[0m";

fn running(rows: &str) -> String {
    format!("{GREY_DOT} Running 2 shell commands…\r\n{rows}")
}

fn running_versions(got: &[String], cmd: &str) -> usize {
    got.iter()
        .filter(|s| s.contains(":true:") && s.trim_end().ends_with(cmd))
        .count()
}

#[test]
fn a_shorter_second_call_after_a_vanish_does_not_overwrite_the_first_version() {
    let got = running_pages(&[
        running("  ⎿  $ cargo test --lib ledger\r\n"),
        running(""),
        running("  ⎿  $ cargo test\r\n"),
        running(""),
        format!("{GREEN_DOT} Ran 2 shell commands\r\n"),
    ]);
    assert_eq!(
        running_versions(&got, "$ cargo test --lib ledger"),
        1,
        "{got:?}"
    );
    assert_eq!(running_versions(&got, "$ cargo test"), 1, "{got:?}");
}

#[test]
fn a_running_row_that_turns_into_a_shorter_command_keeps_the_longer_one() {
    let got = running_pages(&[
        running("  ⎿  $ cargo test --lib ledger\r\n"),
        running("  ⎿  $ cargo test\r\n"),
        format!("{GREEN_DOT} Ran 2 shell commands\r\n"),
    ]);
    assert_eq!(
        running_versions(&got, "$ cargo test --lib ledger"),
        1,
        "{got:?}"
    );
}

#[test]
fn two_equal_calls_of_two_blocks_that_vanish_are_two_versions() {
    let one = |rows: &str| running(rows);
    let done = format!("{GREEN_DOT} Ran 2 shell commands\r\n");
    let two = |rows: &str| {
        format!(
            "{done}{}",
            crate::helpers::claude_cast::answer("Again") + "\r\n" + &one(rows)
        )
    };
    let got = running_pages(&[
        one("  ⎿  $ cargo test\r\n"),
        one(""),
        done.clone(),
        two("  ⎿  $ cargo test\r\n"),
        two(""),
        format!(
            "{done}{}\r\n{done}",
            crate::helpers::claude_cast::answer("Again")
        ),
    ]);
    assert_eq!(running_versions(&got, "$ cargo test"), 2, "{got:?}");
}

#[test]
fn a_label_counting_two_calls_with_the_same_command_drawn_twice_gives_two_versions() {
    let got = running_pages(&[
        running("  ⎿  $ cargo test\r\n"),
        running(""),
        running("  ⎿  $ cargo test\r\n"),
        running(""),
        format!("{GREEN_DOT} Ran 2 shell commands\r\n"),
    ]);
    assert_eq!(running_versions(&got, "$ cargo test"), 2, "{got:?}");
}

#[test]
fn a_label_counting_one_call_whose_rows_flicker_gives_one_version() {
    let one = |rows: &str| format!("{GREY_DOT} Running 1 shell command…\r\n{rows}");
    let got = running_pages(&[
        one("  ⎿  $ cargo test\r\n"),
        one(""),
        one("  ⎿  $ cargo test\r\n"),
        one(""),
        format!("{GREEN_DOT} Ran 1 shell command\r\n"),
    ]);
    assert_eq!(running_versions(&got, "$ cargo test"), 1, "{got:?}");
}

#[test]
fn a_cut_drawing_after_a_vanish_does_not_overwrite_the_whole_command() {
    // The label counts one call, so the cut drawing is that call drawn again.
    let one = |rows: &str| format!("{GREY_DOT} Running 1 shell command…\r\n{rows}");
    let got = running_pages(&[
        one("  ⎿  $ cargo test --lib ledger\r\n"),
        one(""),
        one("  ⎿  $ cargo test…\r\n"),
        one(""),
        format!("{GREEN_DOT} Ran 1 shell command\r\n"),
    ]);
    assert_eq!(
        running_versions(&got, "$ cargo test --lib ledger"),
        1,
        "{got:?}"
    );
}

#[test]
fn a_running_row_redrawn_cut_keeps_its_whole_command_as_a_version() {
    let one = |rows: &str| format!("{GREY_DOT} Running 1 shell command…\r\n{rows}");
    let got = running_pages(&[
        one("  ⎿  $ cargo test --lib ledger\r\n"),
        one("  ⎿  $ cargo test…\r\n"),
        format!("{GREEN_DOT} Ran 1 shell command\r\n"),
    ]);
    assert_eq!(
        running_versions(&got, "$ cargo test --lib ledger"),
        1,
        "{got:?}"
    );
}

#[test]
fn one_kept_block_supersedes_only_one_of_two_equal_calls_the_label_counts() {
    // The recording ends with the rows drawn: the kept running block is one call, the label
    // counts two, so the other drawing stays a gap.
    let got = running_pages(&[
        running("  ⎿  $ cargo test --workspace\r\n"),
        running(""),
        running("  ⎿  $ cargo test --workspace\r\n"),
        running(""),
        running("  ⎿  $ cargo test --workspace\r\n"),
    ]);
    assert_eq!(
        running_versions(&got, "$ cargo test --workspace"),
        1,
        "{got:?}"
    );
}

#[test]
fn a_cut_drawing_of_a_second_call_the_label_counts_is_a_version_of_its_own() {
    let got = running_pages(&[
        running("  ⎿  $ cargo test --lib ledger\r\n"),
        running(""),
        running("  ⎿  $ cargo test…\r\n"),
        running(""),
        format!("{GREEN_DOT} Ran 2 shell commands\r\n"),
    ]);
    let versions = got.iter().filter(|s| s.contains(":true:")).count();
    assert_eq!(versions, 2, "{got:?}");
    assert!(
        running_versions(&got, "$ cargo test --lib ledger") >= 1,
        "{got:?}"
    );
}

/// Pages of a prompt and one tool block, each drawn twice, then a queued prompt from before the
/// first page that goes into the history above them at the end.
fn tool_pages_with_an_item_above(tools: &[Block]) -> Ledger {
    let mut l = Ledger::new();
    let mut at = 1000;
    for tool in tools {
        for _ in 0..2 {
            l.align(&[user("go"), tool.clone()], at).unwrap();
            at += 500;
        }
    }
    l.hold(&queued("a later prompt"), 500);
    l
}

/// The call count of a group or running label: the number after `Ran` or `Running`.
fn label_count(head: &str) -> Option<u32> {
    let mut words = head.split_whitespace();
    words.find(|w| *w == "Ran" || *w == "Running")?;
    words.next()?.parse().ok()
}

#[test]
fn a_running_version_stays_right_before_its_finished_form_when_an_item_goes_in_above() {
    let l = tool_pages_with_an_item_above(&[
        tool(
            ToolState::Running,
            "Building the first target\n⎿  $ make first-target",
        ),
        done("Ran 1 shell command"),
    ]);
    let got = shape(&l.finish_with(&|_| None, &|_| Vec::new()).entries);
    let group = got.iter().position(|s| s == "Tool:Ran 1 shell command");
    let gap = got.iter().position(|s| s.contains("make first-target"));
    assert!(
        group.is_some() && gap.is_some_and(|g| Some(g + 1) == group),
        "{got:?}"
    );
}

#[test]
fn a_second_equal_call_the_group_row_counts_keeps_its_gap_when_an_item_goes_in_above() {
    // The running label only ever says one call, the finished group row says two: the command
    // drawn again after a vanish is the second call.
    let running = |rows: &str| {
        tool(
            ToolState::Running,
            &format!("Running 1 shell command…{rows}"),
        )
    };
    let l = tool_pages_with_an_item_above(&[
        running("\n⎿  $ cargo test --workspace"),
        running(""),
        running("\n⎿  $ cargo test --workspace"),
        running(""),
        done("Ran 2 shell commands"),
    ]);
    let done = l.finish_counted(&|_| None, &|_| Vec::new(), &label_count);
    let versions = done
        .entries
        .iter()
        .filter(|e| e.is_running_version())
        .filter(|e| {
            e.text()
                .is_some_and(|t| t.contains("cargo test --workspace"))
        })
        .count();
    assert_eq!(versions, 2, "{:?}", shape(&done.entries));
}

#[test]
fn every_replaced_window_block_is_listed_with_its_fate_and_time() {
    // The gate listing (PLAN R.3 step 0) lists the fates per occurrence: the list holds one entry per
    // count of `dropped`, the time is when the block was first seen.
    let done = replaced("✢ Spinning… (3s)")
        .finish_with(&|t| t.starts_with('✢').then_some("spinner"), &|_| {
            Vec::new()
        });
    assert_eq!(
        done.fated,
        vec![(
            "chrome:spinner".to_string(),
            1000,
            "✢ Spinning… (3s)".to_string()
        )]
    );
}
