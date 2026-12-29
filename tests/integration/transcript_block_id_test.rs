//! R.10.1 S1: every entry names the window block it came from (`Entry::block`), a fated gap
//! takes the id of the block it was an earlier version of, a gap with no window block has none.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Ledger, Role, ToolState};

#[test]
fn each_turn_of_the_window_carries_the_id_of_its_block_and_the_ids_differ() {
    let mut l = Ledger::new();
    l.align(&[user("question"), answer("a fine answer")], 1000)
        .unwrap();
    let e = l.finish();
    let ids: Vec<_> = e.iter().map(|x| x.block()).collect();
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(ids.iter().all(|b| b.is_some()), "{ids:?}");
    assert_ne!(ids[0], ids[1], "{ids:?}");
}

#[test]
fn a_running_version_gap_carries_the_id_of_the_block_it_was_an_earlier_version_of() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("go"),
            tool(
                ToolState::Running,
                "Building the first target\n⎿  $ make first-target",
            ),
        ],
        1000,
    )
    .unwrap();
    l.align(&[user("go"), done("Ran 1 shell command")], 2000)
        .unwrap();
    let e = l.finish_with(&|_| None, &|_| Vec::new()).entries;
    let gap = e
        .iter()
        .find(|x| x.role() == Role::Gap)
        .unwrap_or_else(|| panic!("a gap {e:?}"));
    let group = e
        .iter()
        .find(|x| x.role() == Role::Tool)
        .expect("the group");
    assert!(gap.block().is_some(), "{e:?}");
    assert_eq!(gap.block(), group.block(), "{e:?}");
}

#[test]
fn a_fated_gap_with_no_owner_has_no_block() {
    let mut l = Ledger::new();
    l.align(
        &[user("a"), answer("b"), unknown("✢ Unknown variant… (3s)")],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    let gap = done.entries.iter().find(|x| x.role() == Role::Gap).unwrap();
    assert_eq!(gap.block(), None, "{:?}", done.entries);
}

#[test]
fn a_gap_that_never_lived_in_the_window_has_no_block() {
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b")], 1000).unwrap();
    l.finish_running_from(&[tool(
        agr::transcript::ToolState::Running,
        "Running 1 shell command…",
    )]);
    let e = l.finish();
    assert!(
        e.iter()
            .filter(|x| x.role() == Role::Gap)
            .all(|x| x.block().is_none()),
        "{e:?}"
    );
}

#[test]
fn a_superseded_row_names_the_seq_of_the_entry_that_holds_it() {
    // The running call and its finished form are one window block, so the finished block holds
    // the call by its id (decision 48: a row with no id is held by nothing).
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            tool(
                ToolState::Running,
                "Fetch(https://example.org/docs)\n⎿  Fetching…",
            ),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            user("a"),
            done("Fetch(https://example.org/docs)\n⎿  final words are here"),
        ],
        2000,
    )
    .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(done.fated.len(), 1, "{:?}", done.fated);
    assert_eq!(done.fated[0].0, "superseded");
    let seq = done.fate_holders[0].expect("a holder") as usize;
    assert!(
        done.entries[seq]
            .text()
            .unwrap()
            .contains("final words are here"),
        "{:?}",
        done.entries
    );
}

#[test]
fn a_replaced_row_with_no_block_id_is_uncategorised_and_names_no_holder() {
    // Two blocks that share no id: the later one starts with the words of the earlier row, which
    // is no identity (decision 48), so the row stays a gap and no entry holds it.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), unknown("final words")], 1000)
        .unwrap();
    l.align(
        &[user("a"), answer("b"), answer("final words are here")],
        2000,
    )
    .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(done.fated.len(), 1, "{:?}", done.fated);
    assert_eq!(done.fated[0].0, "uncategorised");
    assert_eq!(done.fate_holders, vec![None]);
}

#[test]
fn a_row_no_kept_block_holds_names_no_holder() {
    let mut l = Ledger::new();
    l.align(
        &[user("a"), answer("b"), unknown("✢ Unknown variant… (3s)")],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(done.fate_holders, vec![None]);
}

#[test]
fn the_coverage_line_of_a_paired_item_names_the_block_of_its_entry() {
    use crate::helpers::transcript_lines::*;
    use agr::transcript::claude::check_against_full;
    use agr::transcript::{Entry, TurnRole};
    let mut turn = Entry::turn(0, 0, TurnRole::User, "go ahead with the plan");
    turn.set_block(Some(7));
    let lines = [typed("go ahead with the plan", 1)];
    let r = check_against_full(
        &[turn],
        &lines.concat(),
        START_MS,
        START_MS + 600_000,
        &[],
        "",
    )
    .unwrap();
    let l = r
        .coverage
        .iter()
        .find(|l| l.contains("go ahead"))
        .expect("a coverage line");
    let v: serde_json::Value = serde_json::from_str(l).unwrap();
    assert_eq!(v["block"], 7, "{l}");
}

// R.10.1 part 1c: every printed problem and listed line has a record of where it comes from.
mod lines {
    use crate::helpers::transcript_lines::*;
    use agr::transcript::claude::check_against_full;
    use agr::transcript::{CheckReport, Entry, TurnRole};

    fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
        check_against_full(
            entries,
            &lines.concat(),
            START_MS,
            START_MS + 600_000,
            &[],
            "",
        )
        .unwrap()
    }

    fn turn(seq: u64, role: TurnRole, text: &str, block: u64) -> Entry {
        let mut e = Entry::turn(seq, 0, role, text);
        e.set_block(Some(block));
        e
    }

    fn gap(seq: u64, text: &str, block: Option<u64>) -> Entry {
        let mut e = Entry::unclassified(seq, 0, text);
        e.set_block(block);
        e
    }

    /// The start of the answer that ends at a word, at most `n` characters long.
    fn head(n: usize) -> &'static str {
        &ANSWER[..ANSWER[..n].rfind(' ').unwrap()]
    }

    const ANSWER: &str = "The deploy finished without errors and every single check in the pipeline is green now, so we ship tonight after the final review.";

    #[test]
    fn one_turn_that_took_two_gaps_with_an_equal_head_names_both_gaps_and_the_turn() {
        // The listed head is the first 70 characters, so both lines print alike.
        let lines = [typed("go", 1), assistant_text(ANSWER, 2)];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                gap(1, head(85), Some(13)),
                gap(2, head(100), Some(13)),
                turn(3, TurnRole::Assistant, ANSWER, 13),
            ],
            &lines,
        );
        assert_eq!(r.earlier_version_gaps, 2, "{:?}", r.problems);
        let ids: Vec<_> = r
            .line_ids
            .iter()
            .filter(|l| !l.problem)
            .map(|l| (l.entry, l.block, l.turn_entry, l.turn_block))
            .collect();
        assert_eq!(
            ids,
            vec![
                (Some(1), Some(13), Some(3), Some(13)),
                (Some(2), Some(13), Some(3), Some(13))
            ],
            "{:?}",
            r.listed
        );
    }

    #[test]
    fn a_problem_line_names_the_entry_and_block_it_is_about() {
        let lines = [
            typed("go", 1),
            assistant_text("A single short answer here.", 2),
        ];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                turn(1, TurnRole::Assistant, "A single short answer here.", 11),
                turn(2, TurnRole::Assistant, "A single short answer here.", 12),
            ],
            &lines,
        );
        let at = r
            .problems
            .iter()
            .position(|p| p.starts_with("duplicate"))
            .unwrap_or_else(|| panic!("a duplicate {:?}", r.problems));
        let ids: Vec<_> = r.line_ids.iter().filter(|l| l.problem).collect();
        assert_eq!((ids[at].entry, ids[at].block), (Some(2), Some(12)));
    }

    #[test]
    fn a_duplicate_of_a_gap_line_names_the_gap_and_the_turn_that_took_the_item() {
        let lines = [typed("go", 1), assistant_text(ANSWER, 2)];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                gap(1, ANSWER, Some(11)),
                turn(2, TurnRole::Assistant, ANSWER, 13),
            ],
            &lines,
        );
        let at = r
            .problems
            .iter()
            .position(|p| p.starts_with("duplicate of a gap"))
            .unwrap_or_else(|| panic!("a duplicate of a gap {:?}", r.problems));
        let ids: Vec<_> = r.line_ids.iter().filter(|l| l.problem).collect();
        assert_eq!(
            (
                ids[at].entry,
                ids[at].block,
                ids[at].turn_entry,
                ids[at].turn_block
            ),
            (Some(1), Some(11), Some(2), Some(13))
        );
    }

    #[test]
    fn a_gap_that_duplicates_a_turn_names_the_turn_that_holds_the_item() {
        let lines = [
            typed("go", 1),
            assistant_text("A single short answer here.", 2),
        ];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                turn(1, TurnRole::Assistant, "A single short answer here.", 21),
                gap(2, "A single short answer here.", Some(22)),
            ],
            &lines,
        );
        let at = r
            .problems
            .iter()
            .position(|p| p.starts_with("gap duplicates a turn"))
            .unwrap_or_else(|| panic!("a duplicate gap {:?}", r.problems));
        let ids: Vec<_> = r.line_ids.iter().filter(|l| l.problem).collect();
        assert_eq!(
            (
                ids[at].entry,
                ids[at].block,
                ids[at].turn_entry,
                ids[at].turn_block
            ),
            (Some(2), Some(22), Some(1), Some(21))
        );
    }

    #[test]
    fn a_line_from_a_transcript_item_names_the_item_and_no_block() {
        let lines = [
            typed("go", 1),
            assistant_text("An answer the screen never drew at all.", 2),
            typed("stop now", 3),
        ];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                turn(1, TurnRole::User, "stop now", 11),
            ],
            &lines,
        );
        let at = r
            .problems
            .iter()
            .position(|p| p.starts_with("missing:"))
            .unwrap_or_else(|| panic!("a missing line {:?}", r.problems));
        let ids: Vec<_> = r.line_ids.iter().filter(|l| l.problem).collect();
        assert_eq!(
            (ids[at].item, ids[at].entry, ids[at].block),
            (Some(1), None, None)
        );
    }

    #[test]
    fn every_printed_line_has_exactly_one_record_of_its_kind() {
        let lines = [typed("go", 1), assistant_text(ANSWER, 2)];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 10),
                gap(1, head(85), Some(11)),
                turn(2, TurnRole::Assistant, ANSWER, 13),
            ],
            &lines,
        );
        let problems = r.line_ids.iter().filter(|l| l.problem).count();
        assert_eq!(problems, r.problems.len());
        assert_eq!(r.line_ids.len() - problems, r.listed.len());
    }

    #[test]
    fn no_line_is_pushed_outside_the_two_functions_that_push_its_ids() {
        let check = include_str!("../../src/transcript/claude/check.rs");
        for what in [
            "problems.push(",
            "listed.push(",
            "problems.extend(",
            "listed.extend(",
        ] {
            let n = check.matches(&format!("report.{what}")).count();
            let allowed = usize::from(what.ends_with("push("));
            assert_eq!(
                n, allowed,
                "report.{what} outside push_problem or push_listed"
            );
        }
        let missing = include_str!("../../src/transcript/claude/check_missing.rs");
        assert!(!missing.contains("report.problems") && !missing.contains("report.listed"));
    }

    fn listed_of<'a>(
        r: &'a CheckReport,
        bucket: &str,
    ) -> Vec<(&'a str, &'a agr::transcript::LineIds)> {
        let mut out = Vec::new();
        for (at, ids) in r.line_ids.iter().filter(|l| !l.problem).enumerate() {
            let text = r.listed[at].as_str();
            if text.starts_with(&format!("listed: {bucket}:")) {
                out.push((text, ids));
            }
        }
        out
    }

    // Guards, not REDs: the three line kinds the feature added after the ids were first built.
    #[test]
    fn guard_a_queued_preview_line_at_a_gap_names_the_gap_and_the_turn() {
        let lines = [typed("go", 1), typed("do the other thing too", 2)];
        let mut preview = Entry::unclassified(1, 1_500, "do the other thing too").queue_preview();
        preview.set_block(Some(31));
        let mut delivered = Entry::turn(2, 2_500, TurnRole::User, "do the other thing too");
        delivered.set_block(Some(32));
        let r = check(
            &[turn(0, TurnRole::User, "go", 30), preview, delivered],
            &lines,
        );
        let got = listed_of(&r, "queued-preview-gaps");
        assert_eq!(got.len(), 1, "{:?}", r.listed);
        let ids = got[0].1;
        assert_eq!(
            (ids.entry, ids.block, ids.turn_entry, ids.turn_block),
            (Some(1), Some(31), Some(2), Some(32))
        );
    }

    #[test]
    fn guard_a_gap_copies_no_turn_line_names_the_copy_gap_and_the_item() {
        let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
        let r = check(
            &[
                turn(0, TurnRole::User, "go", 40),
                gap(1, "All checks pass.", Some(41)),
                gap(2, "All checks pass.", Some(42)),
                gap(3, "All checks pass.", Some(43)),
            ],
            &lines,
        );
        let got = listed_of(&r, "gap-copies-no-turn");
        assert_eq!(got.len(), 2, "{:?}", r.listed);
        let seen: Vec<_> = got.iter().map(|(_, i)| (i.entry, i.block)).collect();
        assert_eq!(seen, vec![(Some(2), Some(42)), (Some(3), Some(43))]);
        assert!(got.iter().all(|(_, i)| i.item == Some(1)), "{got:?}");
    }

    #[test]
    fn guard_a_refused_before_session_line_names_its_item() {
        const NEW: &str = "bbbbbbbb-2222-4222-8222-222222222222";
        const D: i64 = 3 * 86_400;
        let of = |line: String| {
            let mut v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            v["sessionId"] = serde_json::json!(NEW);
            format!("{v}\n")
        };
        // One item stands before the refused call, so its index is not 0.
        let lines = [
            of(assistant_text("Starting.", D - 1)),
            of(bash("b1", "make build", D)),
            of(tool_result("b1", D + 1)),
            of(assistant_text("Done.", D + 2)),
        ];
        let at = |seq: u64, secs: i64, role: TurnRole, text: &str, block: u64| {
            let mut e = Entry::turn(seq, (secs * 1000 + 500) as u64, role, text);
            e.set_block(Some(block));
            e
        };
        let r = agr::transcript::claude::check_against(
            &[
                at(1, D - 1, TurnRole::Assistant, "Starting.", 49),
                at(2, 0, TurnRole::Tool, "Ran 1 shell command", 50),
                Entry::unclassified(3, (D * 1000 + 500) as u64, "Bash(make build)"),
                at(4, D + 2, TurnRole::Assistant, "Done.", 51),
            ],
            &lines.concat(),
            START_MS,
            START_MS + 4 * 86_400 * 1000,
        )
        .unwrap();
        let got = listed_of(&r, "refused-before-session");
        assert_eq!(got.len(), 1, "{:?}", r.listed);
        // The refused call is the item the coverage dump calls "make build", by its index.
        let call: serde_json::Value = r
            .coverage
            .iter()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .find(|v| v["text"].as_str().is_some_and(|t| t.contains("make build")))
            .expect("a coverage row for the call");
        assert_eq!(
            got[0].1.item,
            call["at"].as_u64().map(|a| a as usize),
            "{:?}",
            got[0].1
        );
        assert_ne!(
            got[0].1.item,
            Some(0),
            "the call must not be the first item"
        );
    }
}

#[test]
fn a_coverage_row_never_names_the_block_of_an_earlier_holder_when_its_entry_has_none() {
    use crate::helpers::transcript_lines::*;
    use agr::transcript::claude::check_against_full;
    use agr::transcript::Entry;
    // Two gaps hold the same typed prompt, the later one has no window block.
    let mut first = Entry::unclassified(0, 0, "go ahead with the plan");
    first.set_block(Some(5));
    let second = Entry::unclassified(1, 0, "go ahead with the plan");
    let lines = [typed("go ahead with the plan", 1)];
    let r = check_against_full(
        &[first, second],
        &lines.concat(),
        START_MS,
        START_MS + 600_000,
        &[],
        "",
    )
    .unwrap();
    let row: serde_json::Value = r
        .coverage
        .iter()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|v| v["text"].as_str().is_some_and(|t| t.contains("go ahead")))
        .expect("a coverage row");
    assert_eq!(row["seq"], 1, "{row}");
    assert!(row["block"].is_null(), "{row}");
}
