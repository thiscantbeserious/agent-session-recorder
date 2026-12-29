//! GAP IDS: a gap a window block made names that block (`Entry::block`), nothing else changes.
//! A prompt's view gaps take the id of the prompt (`Item::origin`, never `Item::id`, so the turn
//! stays the holder by identity). A replaced running block's note takes the id of the block even
//! though the note has no owner. A gap that no window block made keeps none.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Entry, Ledger, Role, ToolState};

fn anchored(tail: &[agr::transcript::Block]) -> Vec<agr::transcript::Block> {
    let mut page = vec![user("one"), answer("two"), user("three")];
    page.extend(tail.iter().cloned());
    page
}

fn finished(l: Ledger) -> agr::transcript::Finished {
    l.finish_with(&|_| None, &|_| Vec::new())
}

fn gap_with<'a>(e: &'a [Entry], text: &str) -> &'a Entry {
    e.iter()
        .find(|x| x.role() == Role::Gap && x.text() == Some(text))
        .unwrap_or_else(|| panic!("no gap {text:?} in {e:?}"))
}

#[test]
fn a_view_gap_of_a_prompt_carries_the_block_id_of_the_prompt() {
    let page = |t: &str| anchored(&[user(t), answer("x")]);
    let l = aligned(&[
        page("fix"),
        page("fix the tes"),
        page("fix the test"),
        page("fix the test"),
        page("fix the test"),
    ]);
    let done = finished(l);
    let turn = done
        .entries
        .iter()
        .find(|x| x.role() == Role::User && x.text() == Some("fix the test"))
        .expect("the prompt turn");
    let gap = gap_with(&done.entries, "fix");
    assert!(turn.block().is_some(), "{:?}", done.entries);
    assert_eq!(gap.block(), turn.block(), "{:?}", done.entries);
}

#[test]
fn a_view_gap_never_becomes_the_holder_of_a_drop_of_its_prompt() {
    let page = |t: &str| anchored(&[user(t), answer("x")]);
    let l = aligned(&[
        page("fix"),
        page("fix the tes"),
        page("fix the test"),
        page("fix the test"),
        page("fix the test"),
    ]);
    let done = finished(l);
    for d in &done.drop_log {
        for (holder, _, _) in &d.holds {
            if let Some(seq) = holder {
                let e = done.entries.iter().find(|e| e.seq() == *seq).unwrap();
                assert_ne!(e.role(), Role::Gap, "{d:?} held by a gap {e:?}");
            }
        }
    }
}

fn running_replaced() -> Ledger {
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
    l.align(&[user("go"), answer("all built")], 2000).unwrap();
    l
}

#[test]
fn the_note_of_a_replaced_running_block_carries_the_block_id_without_an_owner() {
    let done = finished(running_replaced());
    let gap = done
        .entries
        .iter()
        .find(|x| x.role() == Role::Gap && x.text().is_some_and(|t| t.contains("Building")))
        .unwrap_or_else(|| panic!("no note gap {:?}", done.entries));
    assert!(gap.block().is_some(), "{:?}", done.entries);
}

#[test]
fn the_ids_change_no_turn_and_no_count() {
    // The shape and the drop counts a replaced running block gives, fixed here so a later id
    // change cannot move a place or a count.
    let done = finished(running_replaced());
    assert_eq!(
        shape(&done.entries),
        vec![
            "User:go".to_string(),
            "gap:Unclassified:Building the first target\n⎿  $ make first-target".to_string(),
            "Assistant:all built".to_string(),
        ],
        "{:?}",
        done.entries
    );
    assert_eq!(done.lossy_rows.get("replaced-animation"), Some(&2));
}

#[test]
fn a_note_with_an_owner_keeps_its_gap_id_and_place() {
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
    let e = finished(l).entries;
    let gap = e.iter().position(|x| x.role() == Role::Gap).expect("a gap");
    let group = e
        .iter()
        .position(|x| x.role() == Role::Tool)
        .expect("group");
    assert!(gap < group, "{e:?}");
    assert!(e[gap].block().is_some(), "{e:?}");
    assert_eq!(e[gap].block(), e[group].block(), "{e:?}");
}

#[test]
fn a_spinner_note_and_a_gap_no_window_block_made_keep_no_id() {
    let mut l = Ledger::new();
    l.align(
        &[user("a"), answer("b"), unknown("✢ Unknown variant… (3s)")],
        1000,
    )
    .unwrap();
    l.align(&[user("a"), answer("b")], 2000).unwrap();
    l.finish_running_from(&[tool(ToolState::Running, "Running 1 shell command…")]);
    let e = finished(l).entries;
    assert!(
        e.iter()
            .filter(|x| x.role() == Role::Gap)
            .all(|x| x.block().is_none()),
        "{e:?}"
    );
}

#[test]
fn a_note_two_blocks_share_gets_no_id_because_the_owner_is_not_exact() {
    let run = || {
        tool(
            ToolState::Running,
            "Building the first target\n⎿  $ make first-target",
        )
    };
    let mut l = Ledger::new();
    l.align(&[user("go"), run()], 1000).unwrap();
    l.align(&[user("go"), answer("one")], 2000).unwrap();
    l.align(&[user("go"), answer("one"), user("again"), run()], 3000)
        .unwrap();
    l.align(
        &[user("go"), answer("one"), user("again"), answer("two")],
        4000,
    )
    .unwrap();
    let e = finished(l).entries;
    let gaps: Vec<_> = e
        .iter()
        .filter(|x| x.role() == Role::Gap && x.text().is_some_and(|t| t.contains("Building")))
        .collect();
    assert!(!gaps.is_empty(), "{e:?}");
    assert!(gaps.iter().all(|g| g.block().is_none()), "{e:?}");
}

#[test]
fn the_view_gaps_of_a_prompt_stand_right_before_its_turn() {
    let page = |t: &str| anchored(&[user(t), answer("x")]);
    let l = aligned(&[
        page("fix"),
        page("fix the tes"),
        page("fix the test"),
        page("fix the test"),
        page("fix the test"),
    ]);
    let e = finished(l).entries;
    let turn = e
        .iter()
        .position(|x| x.role() == Role::User && x.text() == Some("fix the test"))
        .expect("the prompt turn");
    assert!(
        e[turn - 1].role() == Role::Gap && e[turn - 2].role() == Role::Gap,
        "{e:?}"
    );
}

#[test]
fn an_overlay_store_gap_keeps_no_id() {
    let mut l = Ledger::new();
    l.align(&[user("hello"), answer("ok"), user("again")], 1000)
        .unwrap();
    l.skipped_page(&[user("hello"), answer("ok"), user("again")], 2000);
    let e = finished(l).entries;
    let gaps: Vec<_> = e.iter().filter(|x| x.role() == Role::Gap).collect();
    assert!(!gaps.is_empty(), "{e:?}");
    assert!(gaps.iter().all(|g| g.block().is_none()), "{e:?}");
}

#[test]
fn a_scrolled_up_page_gap_keeps_no_id() {
    // History `same, x`, window `a, b, c`, then a page scrolled up whose top block `same` faces
    // `x` at its place: it is a gap no window block made.
    let mut l = Ledger::new();
    for page in [
        [answer("same"), user("x"), answer("a")],
        [user("x"), answer("a"), answer("b")],
        [answer("a"), answer("b"), answer("c")],
    ] {
        l.align(&page, 1000).unwrap();
    }
    l.align(&[answer("same"), answer("a"), answer("b")], 2000)
        .unwrap();
    let e = finished(l).entries;
    let gaps: Vec<_> = e
        .iter()
        .filter(|x| x.role() == Role::Gap && x.text() == Some("same"))
        .collect();
    assert_eq!(gaps.len(), 1, "{e:?}");
    assert_eq!(gaps[0].block(), None, "{e:?}");
}

#[test]
fn a_cut_gap_keeps_no_id() {
    let mut l = Ledger::new();
    l.align(
        &[cut("rows above the window"), user("a"), answer("b")],
        1000,
    )
    .unwrap();
    let e = finished(l).entries;
    let gaps: Vec<_> = e.iter().filter(|x| x.role() == Role::Gap).collect();
    assert!(!gaps.is_empty(), "{e:?}");
    assert!(gaps.iter().all(|g| g.block().is_none()), "{e:?}");
}

/// One page with `first` at the end, the next page with `then` in its place: the first block is
/// replaced, its note has no owner. Returns the gap of the note.
fn replaced_note(
    first: agr::transcript::Block,
    then: agr::transcript::Block,
) -> (Vec<Entry>, String) {
    let text = first.text.clone();
    let mut l = Ledger::new();
    l.align(&[user("go"), answer("ok"), first], 1000).unwrap();
    l.align(&[user("go"), answer("ok"), then], 2000).unwrap();
    (finished(l).entries, text)
}

#[test]
fn the_note_of_a_replaced_answer_carries_its_block_id() {
    let (e, text) = replaced_note(
        answer("Plums ripen slowly under grey skies"),
        answer("Kettles hum before the morning tram"),
    );
    assert!(gap_with(&e, &text).block().is_some(), "{e:?}");
}

#[test]
fn the_note_of_a_replaced_finished_call_carries_its_block_id() {
    let (e, text) = replaced_note(
        done("Read 3 files about violet lanterns"),
        answer("Kettles hum before the morning tram"),
    );
    assert!(gap_with(&e, &text).block().is_some(), "{e:?}");
}

#[test]
fn the_note_of_a_replaced_prompt_carries_its_block_id() {
    let (e, text) = replaced_note(
        user("paint the copper fence green"),
        answer("Kettles hum before the morning tram"),
    );
    assert!(gap_with(&e, &text).block().is_some(), "{e:?}");
}

#[test]
fn the_note_of_a_replaced_unknown_block_keeps_no_id() {
    let (e, text) = replaced_note(
        unknown("Velvet marbles roll past the barn"),
        answer("Kettles hum before the morning tram"),
    );
    assert!(gap_with(&e, &text).block().is_none(), "{e:?}");
}

#[test]
fn a_finished_note_two_blocks_share_gets_no_id() {
    let call = || done("Read 3 files about violet lanterns");
    let mut l = Ledger::new();
    l.align(&[user("go"), call()], 1000).unwrap();
    l.align(&[user("go"), answer("one")], 2000).unwrap();
    l.align(&[user("go"), answer("one"), user("again"), call()], 3000)
        .unwrap();
    l.align(
        &[user("go"), answer("one"), user("again"), answer("two")],
        4000,
    )
    .unwrap();
    let e = finished(l).entries;
    let gaps: Vec<_> = e
        .iter()
        .filter(|x| x.role() == Role::Gap && x.text().is_some_and(|t| t.contains("violet")))
        .collect();
    assert!(!gaps.is_empty(), "{e:?}");
    assert!(gaps.iter().all(|g| g.block().is_none()), "{e:?}");
}
