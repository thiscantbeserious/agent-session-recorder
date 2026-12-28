//! Integration tests for a dotless label glued to an answer (ADR 6.4.1, catalogue C6): the text
//! of a block that un-grew was never part of the answer, so the glue is cut when it is committed.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger, ToolState};

const BASE: &str = "Drafting the hubs now.";
const GLUED: &str = "Drafting the hubs now.\n\nAdding failing gadget checks";

fn run(pages: &[Vec<Block>]) -> Vec<String> {
    let mut l = Ledger::settling(2);
    for (i, page) in pages.iter().enumerate() {
        l.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    shape(&l.finish())
}

fn page(text: &str) -> Vec<Block> {
    vec![user("go"), answer(text)]
}

#[test]
fn a_label_that_came_and_went_and_came_again_is_not_part_of_the_answer() {
    // The label is drawn without its dot once, then with it (a tool block next to a shorter
    // answer), then without it again on the last page the ledger sees.
    let with_dot = vec![
        user("go"),
        answer(BASE),
        tool(ToolState::Running, "Adding failing gadget checks"),
    ];
    let out = run(&[page(BASE), page(BASE), page(GLUED), with_dot, page(GLUED)]);
    assert_eq!(
        out,
        vec!["User:go".to_string(), format!("Assistant:{BASE}")]
    );
}

#[test]
fn an_answer_that_only_grew_keeps_its_last_paragraph() {
    let out = run(&[
        page("First paragraph."),
        page("First paragraph."),
        page("First paragraph.\n\nSecond paragraph."),
    ]);
    assert_eq!(
        out,
        vec!["User:go", "Assistant:First paragraph.\n\nSecond paragraph."]
    );
}

#[test]
fn an_answer_that_ends_in_a_duration_and_never_changes_stays_an_answer() {
    let text = "The build took a while · 5s";
    let out = run(&[page(text), page(text), page(text)]);
    assert_eq!(
        out,
        vec!["User:go".to_string(), format!("Assistant:{text}")]
    );
}

#[test]
fn a_shrunk_answer_keeps_a_tail_that_is_not_a_paragraph() {
    // The tail is part of a sentence, not a paragraph of its own: no cut.
    let long = "Drafting the hubs now and then the code.";
    let out = run(&[page(long), page(BASE), page(long)]);
    assert_eq!(
        out,
        vec!["User:go".to_string(), format!("Assistant:{long}")]
    );
}

#[test]
fn a_shrunk_answer_that_grows_again_keeps_a_paragraph_no_tool_ever_showed() {
    // A frame that redraws the answer shorter and then longer is not proof: no tool block shows
    // the paragraph as its own row, so it is part of the answer.
    let out = run(&[page(BASE), page(BASE), page(GLUED), page(BASE), page(GLUED)]);
    assert_eq!(
        out,
        vec!["User:go".to_string(), format!("Assistant:{GLUED}")]
    );
}

#[test]
fn a_paragraph_equal_to_a_tool_head_seen_elsewhere_is_kept() {
    // `Bash(ls)` was a tool somewhere else in the recording. Here the answer says it in a
    // paragraph of its own, no tool was drawn right after `Done.`: the paragraph stays.
    let earlier = vec![
        user("go"),
        answer("Earlier."),
        tool(ToolState::Running, "Bash(ls)"),
    ];
    let done = "Done.";
    let glued = "Done.\n\nBash(ls)";
    let out = run(&[
        earlier.clone(),
        earlier,
        page(done),
        page(done),
        page(glued),
        page(done),
        page(glued),
    ]);
    assert_eq!(
        out.last().map(String::as_str),
        Some("Assistant:Done.\n\nBash(ls)"),
        "{out:?}"
    );
}

#[test]
fn a_label_seen_only_on_a_skipped_page_never_cuts_the_answer() {
    // The page that draws the label next to the answer fits the window at two places and is
    // skipped, the label's tool block is held nowhere: cutting the glued paragraph would lose it.
    let twice = vec![
        user("q"),
        user("go"),
        answer(BASE),
        user("r"),
        user("go"),
        answer(BASE),
    ];
    let tied = vec![
        user("go"),
        answer(BASE),
        tool(ToolState::Running, "Adding failing gadget checks"),
    ];
    // The prompt `r` stands once: these pages are placed (a tied page leaves the ledger alone,
    // its rows go to the scroll strip).
    let tail = |text: &str| vec![user("r"), user("go"), answer(text)];
    let out = run(&[
        twice.clone(),
        twice,
        tied,
        tail(GLUED),
        tail(BASE),
        tail(GLUED),
    ]);
    assert!(
        out.iter()
            .any(|t| t.contains("Adding failing gadget checks")),
        "{out:?}"
    );
}
