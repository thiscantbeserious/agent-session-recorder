//! A settled turn that one page does not show and a later page shows again at the same place is
//! one block, not a gap and a turn (ADR 6.4.1, replaced window blocks).

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger, Role, ToolState};

/// The pages of a redraw burst (ADR 6.7), a turn only comes back inside one.
fn in_burst(pages: &[Vec<Block>]) -> Ledger {
    let mut l = Ledger::new();
    l.trigger_redraw();
    for (i, page) in pages.iter().enumerate() {
        l.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    l
}

fn base() -> Vec<Block> {
    vec![
        user("question"),
        done("Ran 3 shell commands"),
        answer("Checking the first part before I answer."),
        tool(ToolState::Running, "Running 1 shell command…"),
    ]
}

fn without_answer() -> Vec<Block> {
    vec![
        user("question"),
        done("Ran 3 shell commands"),
        unknown("/menu entry"),
    ]
}

#[test]
fn a_settled_answer_that_one_page_lacks_and_the_next_shows_in_place_is_one_turn() {
    let l = in_burst(&[base(), without_answer(), base()]);
    let e = l.finish();
    let s = shape(&e);
    assert!(
        !s.iter().any(|x| x.starts_with("gap:Unclassified:Checking")),
        "{s:?}"
    );
    assert_eq!(
        s.iter()
            .filter(|x| x.contains("Checking the first"))
            .count(),
        1,
        "{s:?}"
    );
}

#[test]
fn the_returned_answer_keeps_its_first_time_and_its_place() {
    let mut l = Ledger::new();
    l.trigger_redraw();
    l.align(&base(), 1000).unwrap();
    l.align(&without_answer(), 2000).unwrap();
    l.align(&base(), 3000).unwrap();
    let e = l.finish();
    let at = e.iter().position(|x| x.role() == Role::Assistant).unwrap();
    assert_eq!(e[at].time_ms(), 1000);
    assert!(e[at - 1].text().unwrap().starts_with("Ran 3"));
}

#[test]
fn an_answer_that_never_returns_stays_a_gap_with_its_text() {
    let l = aligned(&[base(), without_answer(), without_answer()]);
    let s = shape(&l.finish());
    assert!(
        s.contains(&"gap:Unclassified:Checking the first part before I answer.".to_string()),
        "{s:?}"
    );
}

#[test]
fn an_equal_answer_after_another_block_is_a_new_block_and_the_gap_stays() {
    let mut later = without_answer();
    later.insert(2, user("one more thing"));
    later.insert(3, answer("Checking the first part before I answer."));
    let l = aligned(&[base(), without_answer(), later]);
    let s = shape(&l.finish());
    assert_eq!(
        s.iter()
            .filter(|x| x.contains("Checking the first"))
            .count(),
        2,
        "{s:?}"
    );
}

fn calls(list: &[&str]) -> Vec<Block> {
    let mut page = vec![user("fetch these")];
    page.extend(
        list.iter()
            .map(|c| done(&format!("Fetch({c})\n⎿  Received 1KB"))),
    );
    page.push(tool(ToolState::Running, "Fetch(last)"));
    page
}

#[test]
fn a_finished_call_pushed_down_by_a_new_call_above_it_is_one_turn() {
    let l = aligned(&[
        calls(&["x", "y", "a", "c"]),
        calls(&["x", "y", "a", "b", "c"]),
    ]);
    let s = shape(&l.finish());
    assert!(!s.iter().any(|x| x.starts_with("gap")), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.contains("Fetch(c)")).count(),
        1,
        "{s:?}"
    );
}

#[test]
fn a_pushed_down_call_keeps_its_first_time() {
    let mut l = agr::transcript::Ledger::new();
    l.align(&calls(&["x", "y", "a", "c"]), 1000).unwrap();
    l.align(&calls(&["x", "y", "a", "b", "c"]), 2000).unwrap();
    let e = l.finish();
    let at = e
        .iter()
        .position(|x| x.text().is_some_and(|t| t.contains("Fetch(c)")))
        .unwrap();
    assert_eq!(e[at].time_ms(), 1000);
    assert!(e[at - 1].text().unwrap().contains("Fetch(b)"));
}

#[test]
fn a_call_with_a_twin_in_the_page_is_not_taken_for_the_pushed_down_one() {
    let twin = |n: usize| {
        let mut p = calls(&["x", "y", "a"]);
        (0..n).for_each(|_| p.insert(4, done("Fetch(t)\n⎿  Received 1KB")));
        p
    };
    let l = aligned(&[twin(1), twin(2)]);
    let s = shape(&l.finish());
    assert!(
        s.iter().filter(|x| x.contains("Fetch(t)")).count() >= 2,
        "{s:?}"
    );
}

fn anchored(tail: &[Block]) -> Vec<Block> {
    let mut page = vec![user("one"), answer("two"), user("three")];
    page.extend(tail.iter().cloned());
    page
}

#[test]
fn a_dropped_block_above_a_pushed_down_one_is_a_gap_before_it_and_the_call_stays_one_turn() {
    let (group, call) = (done("Ran 3 shell commands"), done("Bash(make)\n⎿  ok"));
    let end = user("next");
    let l = aligned(&[
        anchored(&[group, call.clone(), end.clone()]),
        anchored(&[call, end]),
    ]);
    let s = shape(&l.finish());
    let at = |t: &str| s.iter().position(|x| x.contains(t)).unwrap();
    assert!(at("Ran 3") < at("Bash(make)"), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.contains("Bash(make)")).count(),
        1,
        "{s:?}"
    );
    assert!(
        s.contains(&"gap:Unclassified:Ran 3 shell commands".to_string()),
        "{s:?}"
    );
}

#[test]
fn a_dropped_block_below_a_pushed_down_one_is_a_gap_after_it() {
    let (call, group) = (done("Bash(make)\n⎿  ok"), done("Ran 3 shell commands"));
    let end = user("next");
    let l = aligned(&[
        anchored(&[call.clone(), group, end.clone()]),
        anchored(&[answer("inserted"), call, end]),
    ]);
    let s = shape(&l.finish());
    let at = |t: &str| s.iter().position(|x| x.contains(t)).unwrap();
    assert!(at("Bash(make)") < at("Ran 3"), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.contains("Bash(make)")).count(),
        1,
        "{s:?}"
    );
}

#[test]
fn a_row_a_half_drawn_frame_glued_into_the_row_above_is_one_turn_when_the_next_frame_has_it_back() {
    let dyn_row = done("Dynamic workflow \"plan\" finished");
    let head = vec![user("go"), answer("Moving step 33 earlier."), dyn_row];
    let page = |middle: &[Block]| {
        let mut p = head.clone();
        p.extend(middle.iter().cloned());
        p.push(tool(ToolState::Running, "Workflow(plan.js)"));
        p
    };
    let whole = page(&[
        unknown("committed and pushed completed"),
        done("Ran 1 shell command"),
    ]);
    let glued = page(&[unknown("committed and pushed completed Ran 1 sh")]);
    let l = in_burst(&[whole.clone(), glued, whole]);
    let s = shape(&l.finish());
    assert!(
        !s.iter().any(|x| x.contains("gap:Unclassified:Ran 1")),
        "{s:?}"
    );
    assert_eq!(
        s.iter()
            .filter(|x| x.contains("Ran 1 shell command"))
            .count(),
        1,
        "{s:?}"
    );
}
