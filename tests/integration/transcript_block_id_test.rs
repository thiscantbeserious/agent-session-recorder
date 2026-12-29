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
