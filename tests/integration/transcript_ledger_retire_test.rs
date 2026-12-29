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
fn a_replaced_row_of_a_block_with_no_id_a_later_block_starts_with_is_a_gap() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), unknown("final words")], 1000)
        .unwrap();
    l.align(
        &[user("a"), answer("b"), answer("final words are here")],
        2000,
    )
    .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    // A note with no window block id has no identity: the later block that starts with its
    // words holds nothing, the note stays a gap (decision 48).
    assert_eq!(
        shape(&done.entries),
        vec![
            "User:a",
            "Assistant:b",
            "gap:Unclassified:final words",
            "Assistant:final words are here"
        ]
    );
    assert_eq!(done.dropped.get("superseded"), None);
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
fn a_progress_row_that_names_its_call_keeps_its_label_when_the_block_that_holds_the_call_does_not()
{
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
    // Stage 8.14: the call is superseded, its label `Running checks` is not in the finished row
    // and stays an earlier-version gap.
    let s = shape(&finished.entries);
    assert_eq!(
        s.iter().filter(|x| x.starts_with("gap")).count(),
        1,
        "{s:?}"
    );
    assert!(s.iter().any(|x| x.contains("Running checks")), "{s:?}");
    // Decision 48: the finished row belongs to another block, no id in common, so the gap is
    // not held and names no holder.
    assert_eq!(finished.dropped.get("running-label"), None);
    assert_eq!(finished.dropped.get("uncategorised"), Some(&1));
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
    // A running label is a grey-dot tool block, an unknown block gets no generic test (decision
    // 61, amended 2026-12-18).
    l.align(
        &[
            user("a"),
            tool(ToolState::Running, "Running 1 shell command…"),
        ],
        1000,
    )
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
            "gap:Collapsed",
            // Decision 61, keep as gaps: the generic running label is a gap of its own.
            "gap:Unclassified:Reading 1 file…"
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
    // A running label is a grey-dot tool block, an unknown block gets no generic test (decision
    // 61, amended 2026-12-18).
    l.align(
        &[
            user("a"),
            tool(ToolState::Running, "Running 1 shell command…"),
        ],
        1000,
    )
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
    // Two versions of the counted call plus the generic label `Running 2 shell commands…` as a gap
    // of its own (decision 61, keep as gaps).
    let versions = got.iter().filter(|s| s.contains(":true:")).count();
    assert_eq!(versions, 3, "{got:?}");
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
fn a_running_label_its_finished_row_replaces_in_place_keeps_its_text_in_a_marked_gap() {
    // Stage 8.14: the label of a running Bash call is its description, transcript text. The
    // finished row holds the command and not the label, the label stays an earlier-version gap.
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            tool(
                ToolState::Running,
                "Running all checks on the shared branch · 4s\n⎿ $ cargo test --all",
            ),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), done("Bash(cargo test --all)\n⎿  ok")], 2000)
        .unwrap();
    let key = |t: &str| {
        t.lines()
            .find_map(|l| l.strip_prefix("⎿ $ "))
            .map(str::to_string)
            .into_iter()
            .collect::<Vec<_>>()
    };
    let finished = l.finish_with(&|_| None, &key);
    let gaps: Vec<_> = finished
        .entries
        .iter()
        .filter(|e| {
            e.text()
                .is_some_and(|t| t.contains("Running all checks on the shared branch"))
        })
        .collect();
    assert_eq!(gaps.len(), 1, "{:?}", shape(&finished.entries));
    assert!(
        gaps[0].is_running_version(),
        "{:?}",
        shape(&finished.entries)
    );
    assert!(shape(&finished.entries).contains(&"Tool:Bash(cargo test --all)\n⎿  ok".to_string()));
}

#[test]
fn a_description_label_that_changes_over_the_same_command_keeps_the_earlier_one_as_a_gap() {
    // Stage 8.14: the earlier description of a running call that relabels itself is transcript
    // text no kept block holds. A generic label (`Running 1 shell command…`) is not, see
    // a_running_tool_whose_label_changes_over_the_same_command_leaves_no_gap.
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let rows = "⎿  $ lsof -iTCP:31000 -sTCP:LISTEN -n -P";
    let mut l = Ledger::new();
    for (n, label) in [
        "Finding the config entries",
        "Finding the config entries · 2s",
        "Checking which process holds the port · 3s",
        "Checking which process holds the port · 4s",
    ]
    .iter()
    .enumerate()
    {
        let page = [
            user("go"),
            answer("I'll check the port"),
            tool(ToolState::Running, &format!("{label}\n{rows}")),
        ];
        l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
    }
    let done = claude_fates(l);
    let earlier: Vec<_> = done
        .entries
        .iter()
        .filter(|e| {
            e.text()
                .is_some_and(|t| t.contains("Finding the config entries"))
        })
        .collect();
    assert_eq!(earlier.len(), 1, "{:?}", shape(&done.entries));
    assert!(
        earlier[0].is_running_version(),
        "{:?}",
        shape(&done.entries)
    );
}

/// A running call that relabels itself over the same command, fated as the replay does it.
fn relabelled(from: &str, to: &str) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let rows = "⎿  $ lsof -iTCP:31000 -sTCP:LISTEN -n -P";
    let mut l = Ledger::new();
    for (n, label) in [from, from, to, to].iter().enumerate() {
        let page = [
            user("go"),
            answer("I'll check the port"),
            tool(ToolState::Running, &format!("{label}\n{rows}")),
        ];
        l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
    }
    l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    })
}

fn label_gaps(done: &agr::transcript::Finished, label: &str) -> usize {
    done.entries
        .iter()
        .filter(|e| e.is_running_version() && e.text().is_some_and(|t| t.contains(label)))
        .count()
}

#[test]
fn an_unknown_label_shape_is_a_gap_not_a_drop() {
    // Stage 8.14: the converter has no transcript, only the measured generic forms stay out.
    let done = relabelled(
        "Grepping for 2 needles",
        "Checking which process holds the port",
    );
    assert_eq!(
        label_gaps(&done, "Grepping for 2 needles"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_description_that_starts_like_a_generic_label_is_a_gap() {
    let done = relabelled(
        "Reading the tour model prose",
        "Checking which process holds the port",
    );
    assert_eq!(
        label_gaps(&done, "Reading the tour model prose"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_counted_generic_label_stays_a_gap() {
    // Decision 61, 2026-12-27: a generic running label is a gap entry, never a drop.
    let done = relabelled(
        "Searching for 1 pattern",
        "Checking which process holds the port",
    );
    assert_eq!(
        label_gaps(&done, "Searching for 1 pattern"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_description_that_starts_with_a_verb_and_a_count_is_a_gap() {
    // Pair review of 8.14: only the measured noun after the count makes a label generic.
    let done = relabelled("Running 3 parallel test shards", "Checking the port");
    assert_eq!(
        label_gaps(&done, "Running 3 parallel test shards"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_description_that_starts_with_reading_is_a_gap() {
    // Pair review of 8.14, a real description from the findings.
    let label = "Reading reachability probe and firewall usage ok";
    let done = relabelled(label, "Checking the port");
    assert_eq!(label_gaps(&done, label), 1, "{:?}", shape(&done.entries));
}

#[test]
fn a_description_that_starts_with_searching_for_is_a_gap() {
    let label = "Searching for the stale lock files";
    let done = relabelled(label, "Checking the port");
    assert_eq!(label_gaps(&done, label), 1, "{:?}", shape(&done.entries));
}

#[test]
fn a_generic_label_next_to_a_collapsed_finished_block_stays_a_gap_the_block_does_not_hold() {
    // Pair review of 8.14 measures: a collapsed finished block of another id holds nothing.
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            tool(
                ToolState::Running,
                "Running 1 shell command…\n⎿ $ cargo test --all",
            ),
        ],
        1000,
    )
    .unwrap();
    let mut finished = done("Bash(cargo test --all)\n⎿  ok");
    finished.collapsed = true;
    l.align(&[user("a"), finished], 2000).unwrap();
    let key = |t: &str| {
        t.lines()
            .find_map(|l| l.strip_prefix("⎿ $ "))
            .map(str::to_string)
            .into_iter()
            .collect::<Vec<_>>()
    };
    let done = l.finish_counted(&|_| None, &key, &|_| None);
    // Decision 61, keep as gaps: the generic label `Running 1 shell command…` is not held by the
    // finished block, the screen stays a gap, the collapsed holder is not named for it.
    assert_eq!(
        done.dropped.get("running-label"),
        Some(&1),
        "{:?}",
        done.dropped
    );
}

#[test]
fn a_running_block_cut_to_its_command_row_has_no_label_to_keep() {
    // Measured on 0to19ot: the label scrolled off, the block starts at its `⎿ $` row, and a
    // collapsed group row holds the call. That row is the call's own text, no label.
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let mut l = Ledger::new();
    let running = "  ⎿  $ cd /tmp/work; git status --short | g…\n     | head -3";
    l.align(&[user("a"), tool(ToolState::Running, running)], 1000)
        .unwrap();
    let mut finished = done(
        "Ran 1 shell command\n  ⎿  $ cd /tmp/work; git status --short | grep x\n     | head -3",
    );
    finished.collapsed = true;
    l.align(&[user("a"), finished], 2000).unwrap();
    let key = |t: &str| Claude.call_key(t);
    let done = l.finish_counted(&|_| None, &key, &|_| None);
    assert_eq!(
        done.dropped.get("running-label"),
        None,
        "{:?}",
        done.dropped
    );
}

/// One block on a page, then another block in its place, fated as the replay does it.
fn one_block_then(first: Block, then: Block) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    l.align_keyed(&[user("go"), first], 1000, &calls).unwrap();
    l.align_keyed(&[user("go"), then], 2000, &calls).unwrap();
    l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    })
}

fn gaps_with(done: &agr::transcript::Finished, text: &str) -> usize {
    shape(&done.entries)
        .iter()
        .filter(|s| s.starts_with("gap:") && s.contains(text))
        .count()
}

#[test]
fn a_one_row_answer_in_a_generic_label_shape_stays_a_gap() {
    // Pair review of b7c647ae (cases T and U): the generic test is for running labels only, an
    // answer is transcript text whatever its shape (decision 61, amended 2026-12-18).
    for text in ["main()", "Reading 2 files"] {
        let done = one_block_then(answer(text), answer("Something else entirely"));
        assert_eq!(gaps_with(&done, text), 1, "{:?}", shape(&done.entries));
    }
}

#[test]
fn a_one_row_running_call_with_no_holder_stays_a_gap() {
    // Pair review of b7c647ae (case S): no kept block holds `Bash(make deploy)`.
    let done = one_block_then(
        tool(ToolState::Running, "Bash(make deploy)"),
        answer("Something else entirely"),
    );
    assert_eq!(
        gaps_with(&done, "make deploy"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_generic_label_with_another_tail_after_the_middle_dot_is_a_gap() {
    // Pair review of b7c647ae (case M): the whole row counts, only the timer may follow the dot.
    let label = "Reading 2 files · then summarising them";
    let done = relabelled(label, "Checking the port");
    assert_eq!(
        label_gaps(&done, "then summarising them"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_label_is_not_held_by_equal_text_in_the_output_of_its_call() {
    // Pair review of b7c647ae (case Q): the output row starts with the label words, that is a
    // text cover (decision 48). The label stays an earlier-version gap.
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let rows = "⎿  $ lsof -iTCP:31000 -sTCP:LISTEN -n -P";
    let mut l = Ledger::new();
    let running = tool(ToolState::Running, &format!("Checking the port\n{rows}"));
    l.align_keyed(&[user("go"), running], 1000, &calls).unwrap();
    let finished =
        done("Bash(lsof -iTCP:31000 -sTCP:LISTEN -n -P)\n  ⎿  Checking the port 31000: free");
    l.align_keyed(&[user("go"), finished], 2000, &calls)
        .unwrap();
    let done = l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    });
    assert_eq!(
        label_gaps(&done, "Checking the port"),
        1,
        "{:?} {:?}",
        shape(&done.entries),
        done.dropped
    );
}

#[test]
fn a_relabelled_running_block_with_no_rows_keeps_its_first_label_as_a_gap() {
    // Drawn on 0tpgkvz (500.5 s) and 0to8p4v (15567.4 s): a description label with no `⎿` row
    // under it is relabelled, then the call finishes. Both descriptions are transcript text.
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    for (n, label) in ["Deploying preview build", "Checking the port"]
        .iter()
        .enumerate()
    {
        let page = [
            user("go"),
            answer("I'll check"),
            tool(ToolState::Running, label),
        ];
        l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
    }
    let page = [
        user("go"),
        answer("I'll check"),
        done("Ran 1 shell command"),
    ];
    l.align_keyed(&page, 9000, &calls).unwrap();
    let done = l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    });
    for label in ["Deploying preview build", "Checking the port"] {
        assert_eq!(
            label_gaps(&done, label),
            1,
            "{label}: {:?} {:?}",
            shape(&done.entries),
            done.dropped
        );
    }
}

#[test]
fn a_rowless_generic_label_that_turns_into_a_description_is_a_gap_of_its_own() {
    // Measured on 0tpgkvz: `Searching for 1 pattern` with no rows, then the description. Decision
    // 61 (2026-12-27): the generic label is a gap, not a drop.
    for label in [
        "Searching for 1 pattern",
        "Running 1 shell command…",
        "Listing 1 directory…",
        "Calling toolhub 3 times…",
    ] {
        let done = relabelled_rowless(label, "Checking the port");
        assert_eq!(
            label_gaps(&done, label),
            1,
            "{label} {:?}",
            shape(&done.entries)
        );
    }
}

/// A running call with no rows under its label that relabels itself, fated as the replay does it.
fn relabelled_rowless(from: &str, to: &str) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    for (n, label) in [from, from, to, to].iter().enumerate() {
        let page = [
            user("go"),
            answer("I'll check"),
            tool(ToolState::Running, label),
        ];
        l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
    }
    l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    })
}

/// A running call relabelled from `first` to `then` (`rows` under each label), then finished as
/// a group row with an answer below it, fated as the replay does it.
fn relabelled_then_answer(first: &str, then: &str, rows: &str, reply: &str) -> Vec<String> {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    for (n, label) in [first, then].iter().enumerate() {
        let text = format!("{label}{rows}");
        let page = [
            user("go"),
            answer("I'll check"),
            tool(ToolState::Running, &text),
        ];
        l.align_keyed(&page, 1000 + 100 * n as u64, &calls).unwrap();
    }
    let page = [
        user("go"),
        answer("I'll check"),
        done("Ran 1 shell command"),
        answer(reply),
    ];
    l.align_keyed(&page, 9000, &calls).unwrap();
    let done = l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    });
    shape(&done.entries)
}

#[test]
fn a_rowless_label_is_not_held_by_an_answer_that_starts_with_its_words() {
    // Review of 86803f88 (Y1): only the label's own block holds it (decision 48, no word prefix).
    let s = relabelled_then_answer(
        "Checking the port",
        "Deploying preview build",
        "",
        "Checking the port showed it free.",
    );
    let gaps = s
        .iter()
        .filter(|x| x.starts_with("gap:Unclassified:Checking the port"))
        .count();
    assert_eq!(gaps, 1, "{s:?}");
}

#[test]
fn a_label_over_rows_is_not_held_by_an_answer_that_starts_with_its_words() {
    // Review of 86803f88 (Y2).
    let s = relabelled_then_answer(
        "Checking the port",
        "Deploying preview build",
        "\n⎿  $ lsof -iTCP:31000 -sTCP:LISTEN -n -P",
        "Checking the port showed it free.",
    );
    let gaps = s
        .iter()
        .filter(|x| x.starts_with("gap:Unclassified:Checking the port"))
        .count();
    assert_eq!(gaps, 1, "{s:?}");
}

#[test]
fn a_one_row_call_head_with_a_timer_or_ellipsis_replaced_by_another_head_stays_a_gap() {
    // Review of 86803f88 (X1, X2): the head needs a holder whatever follows it.
    for (from, to) in [
        ("Bash(make deploy) · 3s", "Bash(make test) · 4s"),
        ("Bash(make deploy)…", "Bash(make test)…"),
    ] {
        let done = one_block_then(tool(ToolState::Running, from), tool(ToolState::Running, to));
        assert_eq!(
            gaps_with(&done, "make deploy"),
            1,
            "{from}: {:?} {:?}",
            shape(&done.entries),
            done.dropped
        );
    }
}

fn finish_plain(l: Ledger) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    l.finish_counted(&|t| Claude.chrome_rule(t), &|t| Claude.call_key(t), &|h| {
        Claude.call_count(h)
    })
}

/// Pages of one window, each drawn twice so the blocks settle, then finished as the replay does.
fn pages_finished(pages: &[Vec<Block>]) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    let mut at = 1000;
    for page in pages {
        for _ in 0..2 {
            l.align_keyed(page, at, &calls).unwrap();
            at += 100;
        }
    }
    finish_plain(l)
}

/// Running versions whose whole text is `text`.
fn exact_gaps(done: &agr::transcript::Finished, text: &str) -> usize {
    done.entries
        .iter()
        .filter(|e| e.is_running_version() && e.text().is_some_and(|t| t == text))
        .count()
}

#[test]
fn a_label_alone_is_held_by_the_head_row_of_its_own_blocks_gapped_later_version() {
    // Decision 61, 8.14 rises: the same block drawn as label, then as label over its command, both
    // end as gaps. The second one starts with the label, a second gap for it only repeats it.
    let label = "Merging the change into the branch";
    let rows = "⎿  $ git merge --ff-only topic";
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, label)],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{label}\n{rows}")),
        ],
        vec![user("go"), answer("Merged.")],
    ]);
    assert_eq!(exact_gaps(&done, label), 0, "{:?}", shape(&done.entries));
    assert_eq!(label_gaps(&done, label), 1, "{:?}", shape(&done.entries));
}

#[test]
fn a_label_alone_is_not_held_by_another_blocks_version_with_its_words() {
    // Decision 48: a block with the words of the label is not the block that drew it.
    let label = "Merging the change into the branch";
    let rows = "⎿  $ git merge --ff-only topic";
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, label)],
        vec![
            user("go"),
            tool(ToolState::Running, "Checking the port"),
            tool(ToolState::Running, &format!("{label}\n{rows}")),
        ],
        vec![user("go"), answer("Merged.")],
    ]);
    assert_eq!(exact_gaps(&done, label), 1, "{:?}", shape(&done.entries));
}

#[test]
fn calling_x_is_held_by_the_finished_head_called_x_of_the_same_block() {
    // Decision 61: a relabel of one block, an earlier version, no cover by name.
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, "Calling toolhub…")],
        vec![user("go"), done("Called toolhub")],
    ]);
    assert_eq!(
        exact_gaps(&done, "Calling toolhub…"),
        0,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_lost_calling_x_stays_a_gap_when_another_call_to_the_same_server_finished() {
    // Decision 61 and 48, attack: two calls to one server, the second never finishes. Its label
    // is not held by the first call's `Called toolhub`.
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, "Calling toolhub…")],
        vec![user("go"), done("Called toolhub")],
        vec![
            user("go"),
            done("Called toolhub"),
            tool(ToolState::Running, "Calling toolhub…"),
        ],
        vec![
            user("go"),
            done("Called toolhub"),
            tool(ToolState::Running, "Checking the port"),
        ],
    ]);
    assert_eq!(
        exact_gaps(&done, "Calling toolhub…"),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_label_noted_alone_is_held_by_a_later_gapped_version_of_its_block_that_starts_with_it() {
    // Decision 61, 8.14 rises: one block drawn as `B` over rows, `C` over them (B is noted alone),
    // `B` again and then other rows under it. That last version is noted after the label, ends as
    // a gap and holds B as its head row.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{c}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{b}\n{other}")),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    assert_eq!(exact_gaps(&done, b), 0, "{:?}", shape(&done.entries));
}

#[test]
fn a_label_that_was_on_screen_is_a_gap_when_the_gapped_version_with_its_words_came_before_it() {
    // Decision 61, 8.14 review: the version `B over one` was noted before the label B (the rows
    // changed first, the label after). That screen is not B's head row, so B stays its own gap.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{b}\n{other}")),
        ],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{c}\n{other}")),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    // The page-2 screen is a complete block of its page, it is kept with its whole text (48, 52),
    // and as the later version that starts with the label it holds the label.
    let page_two = format!("{b}\n{other}");
    assert_eq!(
        exact_gaps(&done, &page_two),
        1,
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(exact_gaps(&done, b), 0, "{:?}", shape(&done.entries));
}

#[test]
fn a_label_stays_a_gap_when_its_earlier_sibling_version_is_held_by_a_finished_block() {
    // The version over `one` is held by the finished block, so it is no gap and holds nothing.
    // The label of the page-2 screen `B over other` stays its own gap.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{b}\n{other}")),
        ],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{c}\n{other}")),
        ],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{c}\n{other}")),
            done(&format!("{b}\n{one}")),
        ],
    ]);
    // The page-2 screen is a complete block of its page, it is kept with its whole text (48, 52),
    // and as the later version that starts with the label it holds the label.
    let page_two = format!("{b}\n{other}");
    assert_eq!(
        exact_gaps(&done, &page_two),
        1,
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(exact_gaps(&done, b), 0, "{:?}", shape(&done.entries));
}

#[test]
fn a_generic_label_version_stays_a_gap_when_the_rows_change_after_a_relabel_and_back() {
    // Decision 61: the block shows `generic over one`, another label over one, `generic over one`
    // again and then other rows. The last drawing of `generic over one` is a version of its own
    // (the rows changed) and stays a gap with its whole text, whatever note came before it.
    let g = "Running 2 shell commands…";
    let (one, two) = ("⎿  $ sed -n 49,60p a.mjs", "⎿  $ sed -n 1,5p b.mjs");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{g}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("Checking the file\n{one}")),
        ],
        vec![user("go"), tool(ToolState::Running, &format!("{g}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{g}\n{two}"))],
        vec![user("go"), answer("Done.")],
    ]);
    assert_eq!(
        exact_gaps(&done, &format!("{g}\n{one}")),
        1,
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_label_noted_again_is_held_only_by_a_version_noted_after_its_last_note() {
    // Decision 61, 8.14 review: `B`, `C`, `B over one`, `C`, `B`, `C over other`. B is noted
    // twice, the version `B over one` came between them and is not drawn after the last B, so the
    // last B is no head row of it and stays a gap.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, b)],
        vec![user("go"), tool(ToolState::Running, c)],
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, c)],
        vec![user("go"), tool(ToolState::Running, b)],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{c}\n{other}")),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    assert_eq!(exact_gaps(&done, b), 1, "{:?}", shape(&done.entries));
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

#[test]
fn the_screen_of_a_generic_label_is_a_gap_of_its_own_next_to_the_finished_head_that_holds_the_label(
) {
    // Decision 61: the block draws `L` over its command, `C` over it, then finishes as the
    // `Searched for 1 pattern` row. The finished head of its own block holds the label `L`, the
    // screen `L` over the command is a complete block of its page and stays a gap with its text.
    let one = "⎿  $ cargo test";
    let l = "Searching for 1 pattern";
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{l}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("Checking the port\n{one}")),
        ],
        vec![user("go"), done(&format!("Searched for 1 pattern\n{one}"))],
    ]);
    let shown = format!("{:?}", shape(&done.entries));
    assert_eq!(exact_gaps(&done, &format!("{l}\n{one}")), 1, "{shown}");
    assert_eq!(exact_gaps(&done, l), 0, "{shown}");
}

#[test]
fn a_label_gap_is_held_by_no_kept_block_when_another_block_finishes_with_its_call() {
    // Decision 61, 1.2: block A shows `Calling toolhub…` and is relabelled, block B is another call
    // that finishes as `Called toolhub`. The label of A is a gap, B's finished head is no state
    // change of A, so the drop names no holder.
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, "Calling toolhub…")],
        vec![user("go"), tool(ToolState::Running, "Checking the port")],
        vec![
            user("go"),
            tool(ToolState::Running, "Checking the port"),
            tool(ToolState::Running, "Calling toolhub…"),
        ],
        vec![
            user("go"),
            tool(ToolState::Running, "Checking the port"),
            done("Called toolhub"),
        ],
    ]);
    let holder_of = |time: u64| {
        done.fated
            .iter()
            .zip(&done.fate_holders)
            .find(|((_, t, text), _)| *t == time && text.starts_with("Calling toolhub"))
            .map(|(_, h)| *h)
    };
    // The label drawn first (t=1000) is A's, the one at 1400 is B's own, held by its own head.
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert_eq!(holder_of(1000), Some(None), "{shown}");
    assert!(matches!(holder_of(1400), Some(Some(_))), "{shown}");
}

#[test]
fn a_label_flipped_over_the_same_rows_is_noted_with_its_rows_and_never_as_a_label_alone() {
    // Decision 61, 1.3 after the head-flip rule of feature a09cd69d: `B`, `C` over the same rows,
    // `B` again, then other rows under `B`. A head drawn over in place is noted with its rows, one
    // version per head, so no label stands alone to be held by a sibling. Each version is a gap.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{c}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{b}\n{other}")),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(!done.fated.iter().any(|(_, _, t)| t == b), "{shown}");
    for version in [
        format!("{b}\n{one}"),
        format!("{c}\n{one}"),
        format!("{b}\n{other}"),
    ] {
        let (at, gaps) = version_fate(&done, &version);
        assert!(done.fate_holders[at].is_none(), "{shown}");
        assert_eq!(gaps, 1, "{shown}");
    }
}

#[test]
fn a_version_of_one_block_is_not_held_by_another_block_whose_text_starts_with_it() {
    // Decision 48: block X shows `L` over one command, then over another (the first drawing is a
    // version noted for X). Block Y is another call whose finished text starts with the words of
    // that version. A text prefix is no identity, so X's version stays a gap and names no holder.
    let l = "Reading the settings file";
    let (one, two) = (
        "⎿  $ sed -n 1,5p settings.json",
        "⎿  $ sed -n 9,12p settings.json",
    );
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{l}\n{one}"))],
        vec![user("go"), tool(ToolState::Running, &format!("{l}\n{two}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{l}\n{two}")),
            done(&format!("{l}\n{one}\n⎿  more rows of another call")),
        ],
    ]);
    let version = format!("{l}\n{one}");
    let at = done
        .fated
        .iter()
        .position(|(_, _, t)| *t == version)
        .unwrap_or_else(|| panic!("no fated row {:?}", done.fated));
    let shown = format!(
        "{:?} {:?} {:?}",
        done.fated,
        done.fate_holders,
        shape(&done.entries)
    );
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(exact_gaps(&done, &version), 1, "{shown}");
}

/// The version `text` of a replaced block: its fate row index and the gap count it leaves.
fn version_fate(done: &agr::transcript::Finished, text: &str) -> (usize, usize) {
    let at = done
        .fated
        .iter()
        .position(|(_, _, t)| t == text)
        .unwrap_or_else(|| panic!("no fated row {text:?}: {:?}", done.fated));
    (at, exact_gaps(done, text))
}

#[test]
fn a_version_of_one_block_is_not_held_by_another_block_that_finishes_with_its_call() {
    // Decision 48: block X draws a call head over one command, then over another. Block Y is
    // another call with the same head and the first command of X. Head and command in common are
    // no identity, so X's first drawing stays a gap and names no holder.
    let x = "Bash(ls -la)";
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, x)],
        vec![user("go"), answer("Done.")],
        vec![user("go"), done("Bash(ls -la)\n⎿  total 4")],
    ]);
    let version = x.to_string();
    let (at, gaps) = version_fate(&done, &version);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_replaced_call_head_without_an_owner_is_held_by_no_kept_block_with_that_first_row() {
    // The call head `Name(args)` of a replaced block with no id is held by no kept block that
    // starts with the same row (decision 48).
    let mut l = Ledger::new();
    l.align(&[user("a"), unknown("Bash(ls -la)")], 1000)
        .unwrap();
    l.align(&[user("a"), done("Bash(ls -la)\n⎿  total 4")], 2000)
        .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(done.dropped.get("superseded"), None, "{:?}", done.fated);
    assert_eq!(
        done.dropped.get("collapsed-detail"),
        None,
        "{:?}",
        done.fated
    );
    assert_eq!(
        done.dropped.get("uncategorised"),
        Some(&1),
        "{:?}",
        done.fated
    );
}

#[test]
fn a_version_is_not_held_by_its_own_block_when_a_row_of_the_version_is_only_the_start_of_a_row() {
    // Decision 48 and the whole-row rule: block X draws one row `on`, then `zz`, then `one two`.
    // The kept form of X starts with the characters of the first drawing, but its row is another
    // row. The first drawing stays a gap and names no holder. (The flipped assertions of
    // 0afbf737 sit in a_replaced_row_of_a_block_with_no_id_a_later_block_starts_with_is_a_gap and
    // a_progress_row_that_names_its_call_keeps_its_label_when_the_block_that_holds_the_call_does_not,
    // both had an ownerless holder.)
    let l = "Looking at the pump table";
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &format!("{l}\n⎿  on"))],
        vec![user("go"), tool(ToolState::Running, &format!("{l}\n⎿  zz"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{l}\n⎿  one two")),
        ],
    ]);
    let version = format!("{l}\n⎿  on");
    let (at, gaps) = version_fate(&done, &version);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_call_head_with_detail_rows_is_not_held_by_a_kept_row_equal_to_its_head_alone() {
    // A replaced block `Bash(ls -la)` with a row under it is held by the kept block of the same
    // id only when that block keeps the row too, a head row alone drops the detail (decision 48).
    let done = pages_finished(&[
        vec![
            user("go"),
            tool(ToolState::Running, "Bash(ls -la)\n⎿  total 4"),
        ],
        vec![user("go"), tool(ToolState::Running, "Bash(ls -la)")],
    ]);
    let version = "Bash(ls -la)\n⎿  total 4";
    let (at, gaps) = version_fate(&done, version);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

/// A running tool and its finished form drawn as one block (the call key pairs them), finished
/// with the replay rules.
fn running_then_finished(running: &str, finished: &str) -> agr::transcript::Finished {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let calls = |t: &str| Claude.call_key(t);
    let mut l = Ledger::new();
    for at in [1000, 1100] {
        l.align_keyed(&[user("go"), tool(ToolState::Running, running)], at, &calls)
            .unwrap();
    }
    for at in [2000, 2100] {
        l.align_keyed(&[user("go"), done(finished)], at, &calls)
            .unwrap();
    }
    finish_plain(l)
}

#[test]
fn a_running_call_is_not_held_by_a_finished_block_of_its_id_that_runs_another_command() {
    // Decision 48: the finished form of the block shows `cargo test --workspace --release`, the
    // running note shows `cargo test --workspace`. The words are contained, the commands are not equal, so the note
    // stays a gap and names no holder.
    let running = "Building the project\n⎿  $ cargo test --workspace";
    let done = running_then_finished(running, "Bash(cargo test --workspace --release)\n⎿  ok");
    let (at, gaps) = version_fate(&done, running);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_cut_command_row_is_held_by_the_row_at_its_place_in_the_finished_block_of_its_id() {
    // The running drawing cut the command with `…`, the finished block of the same id shows the
    // longer command at the same row: an earlier frame of that row (labels H2).
    let running = "Building the project\n⎿  $ cargo test --workspace…";
    let done = running_then_finished(
        running,
        "Building the project\n⎿  $ cargo test --workspace --release",
    );
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert_eq!(exact_gaps(&done, running), 0, "{shown}");
}

#[test]
fn a_cut_command_row_is_not_held_by_a_command_at_another_row_of_the_finished_block() {
    // Same block id, but the finished block shows another command at the row of the cut one and
    // the longer one a row below: the text starts the same, the place does not match, so the cut
    // row may have been a command that vanished. It stays a gap (labels H2, decision 48).
    let running = "Building the project\n⎿  $ cargo test --workspace…";
    let done = running_then_finished(
        running,
        "Building the project\n⎿  $ echo ready\n⎿  $ cargo test --workspace --release",
    );
    let (at, gaps) = version_fate(&done, running);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_running_call_with_an_output_row_the_finished_block_lacks_keeps_that_row_in_a_gap() {
    // The detail rows of a note are never dropped: the finished block holds the command but not
    // the output row the running drawing showed.
    let running = "Building the project\n⎿  $ make lint-all-targets\n   warning: unused value";
    let done = running_then_finished(running, "Bash(make lint-all-targets)\n⎿  ok");
    let (at, gaps) = version_fate(&done, running);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

/// Every superseded or collapsed fate names a kept block or a sibling gap entry that exists, so
/// nothing is superseded with no holder and no gap (silent loss otherwise).
fn assert_every_hold_is_named(done: &agr::transcript::Finished) {
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    for (i, (fate, _, text)) in done.fated.iter().enumerate() {
        if fate == "superseded" || fate == "collapsed-detail" {
            let sibling = done.fate_siblings[i].is_some_and(|(_, seq)| {
                done.entries
                    .get(seq as usize)
                    .is_some_and(|e| e.text().is_some())
            });
            assert!(
                done.fate_holders[i].is_some() || sibling,
                "held with no holder and no gap entry: {text:?} {shown}"
            );
        }
    }
}

#[test]
fn a_superseded_label_always_names_a_holder_or_an_existing_gap_entry() {
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let pages = |tail: Block| {
        pages_finished(&[
            vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
            vec![user("go"), tool(ToolState::Running, &format!("{c}\n{one}"))],
            vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
            vec![
                user("go"),
                tool(ToolState::Running, &format!("{b}\n{other}")),
            ],
            vec![user("go"), tail],
        ])
    };
    assert_every_hold_is_named(&pages(answer("Done.")));
    assert_every_hold_is_named(&pages(done("Bash(ls plugins | head)\n⎿  ok")));
    assert_every_hold_is_named(&running_then_finished(
        "Building the project\n⎿  $ cargo test --workspace",
        "Bash(cargo test --workspace)\n⎿  ok",
    ));
}

#[test]
fn a_call_head_over_a_measured_progress_state_is_held_by_the_finished_block_of_its_id() {
    // The progress states `Initializing…` and `Fetching…` are status rows of the call, exact
    // rows of a named list. The finished block of the same id holds the call head.
    for (head, state) in [
        ("Agent(Check the pump table)", "⎿  Initializing…"),
        ("Fetch(https://example.org/docs)", "⎿  Fetching…"),
    ] {
        let running = format!("{head}\n{state}");
        let done = pages_finished(&[
            vec![user("go"), tool(ToolState::Running, &running)],
            vec![user("go"), done(&format!("{head}\n⎿  Done"))],
        ]);
        let (at, gaps) = version_fate(&done, &running);
        let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
        assert_eq!(done.fated[at].0, "superseded", "{shown}");
        assert!(done.fate_holders[at].is_some(), "{shown}");
        assert_eq!(gaps, 0, "{shown}");
    }
}

#[test]
fn a_call_head_over_another_row_than_a_measured_progress_state_stays_a_gap() {
    let head = "Agent(Check the pump table)";
    let running = format!("{head}\n⎿  Reading 1 file…");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, &running)],
        vec![user("go"), done(&format!("{head}\n⎿  Done"))],
    ]);
    let (at, gaps) = version_fate(&done, &running);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_note_with_a_call_key_and_a_single_word_row_is_not_held_by_a_block_that_has_the_word_inside_its_command(
) {
    // The call key pairs the running drawing and the finished block as one. The row under the
    // head of the note is the one word `release`, the finished block has it only inside its
    // command. A word inside a row is no whole row (decision 48), the note stays a gap.
    let key = |t: &str| -> Vec<String> {
        if t.contains("cargo test") {
            vec!["cargo test".to_string()]
        } else {
            Vec::new()
        }
    };
    let mut l = Ledger::new();
    for at in [1000, 1100] {
        l.align_keyed(
            &[
                user("go"),
                tool(ToolState::Running, "Calling cargo test…\n⎿  release"),
            ],
            at,
            &key,
        )
        .unwrap();
    }
    for at in [2000, 2100] {
        l.align_keyed(
            &[
                user("go"),
                done("Bash(cargo test --workspace --release)\n⎿  ok"),
            ],
            at,
            &key,
        )
        .unwrap();
    }
    let done = l.finish_counted(&|_| None, &key, &|_| None);
    let text = "Calling cargo test…\n⎿  release";
    let (at, gaps) = version_fate(&done, text);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert!(done.fate_holders[at].is_none(), "{shown}");
    assert_eq!(gaps, 1, "{shown}");
}

#[test]
fn a_label_noted_again_by_one_block_does_not_change_the_flag_of_a_note_of_another_block() {
    // Block A draws L, C, L, C over one row. Block B shows `Calling toolhub…` and finishes as
    // `Called toolhub`. A notes L a second time (nothing new is added), the last note in the
    // list is the label of B, its flag stays as it was: B's label is held by its own finished
    // head, with or without A's repeat.
    let (l, c) = ("Reading the file", "Reading");
    let one = "⎿  $ cat a.txt";
    let a = |h: &str| tool(ToolState::Running, &format!("{h}\n{one}"));
    let b = |h: &str| tool(ToolState::Running, h);
    let run = |again: bool| {
        let mut pages = vec![
            vec![user("go"), a(l), b("Calling toolhub…")],
            vec![user("go"), a(c), b("Calling toolhub…")],
            vec![user("go"), a(l), b("Checking the port")],
        ];
        if again {
            pages.push(vec![user("go"), a(c), b("Checking the port")]);
        }
        pages.push(vec![
            user("go"),
            a(if again { c } else { l }),
            done("Called toolhub"),
        ]);
        pages_finished(&pages)
    };
    for again in [false, true] {
        let done = run(again);
        let at = done
            .fated
            .iter()
            .position(|(_, _, t)| t == "Calling toolhub…")
            .unwrap_or_else(|| panic!("no fated row {:?}", done.fated));
        let shown = format!("{again} {:?} {:?}", done.fated, shape(&done.entries));
        assert_eq!(done.fated[at].0, "superseded", "{shown}");
    }
}

#[test]
fn a_label_with_no_rows_is_held_by_a_later_gapped_version_of_its_block_that_names_it() {
    // Decision 61, 1.3: `B`, `C` drawn with no rows, then `B` over one row and `B` over another.
    // The label B is held by the later gapped version `B over one`: the drop names that sibling
    // by its note and the seq of its entry, and the entry holds the label as its first row.
    let (b, c) = (
        "Reading options around the value",
        "Finding how the plugin is wired",
    );
    let (one, other) = ("⎿  $ sed -n 1,5p settings.json", "⎿  $ ls plugins | head");
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, b)],
        vec![user("go"), tool(ToolState::Running, c)],
        vec![user("go"), tool(ToolState::Running, &format!("{b}\n{one}"))],
        vec![
            user("go"),
            tool(ToolState::Running, &format!("{b}\n{other}")),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    let at = done
        .fated
        .iter()
        .position(|(_, _, t)| t == b)
        .unwrap_or_else(|| panic!("no fated row for the label: {shown}"));
    let (_, seq) = done.fate_siblings[at].unwrap_or_else(|| panic!("no sibling holder: {shown}"));
    let entry = &done.entries[seq as usize];
    assert!(entry.is_running_version(), "{shown}");
    assert_eq!(
        entry.text().and_then(|t| t.lines().next()),
        Some(b),
        "{shown}"
    );
    assert!(done.fate_holders[at].is_none(), "{shown}");
}

#[test]
fn a_label_that_grows_over_no_rows_keeps_the_shorter_label_as_a_gap() {
    // Measured on a recording: `Calling toolhub 2 times…` grows to `Calling toolhub 2 times,
    // running 1 shell command…`. The shorter label is text the screen drew, the grown one does not
    // hold it by its words alone (decision 48), so it is a gap and not dropped without a row.
    let done = pages_finished(&[
        vec![
            user("go"),
            tool(ToolState::Running, "Calling toolhub 2 times…"),
        ],
        vec![
            user("go"),
            tool(
                ToolState::Running,
                "Calling toolhub 2 times, running 1 shell command…",
            ),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert_eq!(exact_gaps(&done, "Calling toolhub 2 times…"), 1, "{shown}");
}

#[test]
fn a_running_label_that_the_finished_head_only_contains_is_a_gap() {
    // Probe M1: `Port` is no earlier form of `Checked the Portal list` by its letters alone
    // (decision 48), the label is text the screen drew and keeps a gap.
    let done = pages_finished(&[
        vec![user("go"), tool(ToolState::Running, "Port")],
        vec![user("go"), done("Checked the Portal list")],
        vec![user("go"), answer("Done.")],
    ]);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert_eq!(exact_gaps(&done, "Port"), 1, "{shown}");
}

#[test]
fn a_running_label_that_grows_into_the_finished_head_keeps_the_shorter_label_as_a_gap() {
    // Probe M2: `Calling toolhub 2 times…` and the finished head that starts with it.
    let done = pages_finished(&[
        vec![
            user("go"),
            tool(ToolState::Running, "Calling toolhub 2 times…"),
        ],
        vec![
            user("go"),
            done("Calling toolhub 2 times, running 1 shell command"),
        ],
        vec![user("go"), answer("Done.")],
    ]);
    let shown = format!("{:?} {:?}", done.fated, shape(&done.entries));
    assert_eq!(exact_gaps(&done, "Calling toolhub 2 times…"), 1, "{shown}");
}

#[test]
fn a_one_row_description_label_a_finished_tail_replaces_keeps_its_text_as_a_gap_or_a_drop() {
    // Decision 61: the running description label of a call is no row of the finished form
    // (`Ran 1 shell command`), its text stays as an earlier-version gap, never nowhere.
    let done = pages_finished(&[
        vec![
            user("go"),
            tool(ToolState::Running, "Checking the rack wiring"),
        ],
        vec![user("go"), done("Ran 1 shell command")],
    ]);
    let in_entries = shape(&done.entries)
        .iter()
        .any(|t| t.contains("Checking the rack wiring"));
    let in_drops = done
        .drop_log
        .iter()
        .any(|d| d.text.contains("Checking the rack wiring"));
    assert!(in_entries || in_drops, "{:?}", shape(&done.entries));
}
