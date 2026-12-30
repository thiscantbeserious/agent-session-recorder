//! The chrome table leaves a block out of the output only. The ledger aligns on the block like
//! on any other, so the window is the one it is without the table.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger};

const ROW: &str = "copied 5 chars to clipboard";

fn chrome(text: &str) -> Option<&'static str> {
    (text == ROW).then_some("clipboard-toast")
}

fn pages() -> Vec<Vec<Block>> {
    vec![
        vec![user("fix it"), answer("one\ntwo\nthree"), unknown(ROW)],
        // The page is the lower part of the long answer and the chrome row, nothing else.
        vec![cut("a later row of the answer"), unknown(ROW)],
        vec![
            user("fix it"),
            answer("one\ntwo\nthree\nfour"),
            unknown(ROW),
        ],
    ]
}

fn run() -> Ledger {
    let mut l = Ledger::new();
    for (i, page) in pages().iter().enumerate() {
        l.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    l
}

#[test]
fn a_block_with_the_words_of_a_form_but_no_drawn_row_stays() {
    // The chrome rule knows the words, the page never drew the block as a table form (decision
    // 48: no gap leaves by the text of another row).
    let done = run().finish_with(&chrome, &|_| Vec::new());
    let shape = shape(&done.entries);
    assert!(shape.iter().any(|s| s.contains(ROW)), "{shape:?}");
    assert_eq!(done.dropped.get("chrome:clipboard-toast"), None);
}

fn run_drawn(first: Option<&'static str>, text: &str) -> agr::transcript::Finished {
    let mut l = Ledger::new();
    let page = vec![user("fix it"), answer("one\ntwo"), unknown(text)];
    l.align_drawn(&page, &[None, None, first], 1000, &|_| Vec::new())
        .unwrap();
    l.finish_with(&|_| None, &|_| Vec::new())
}

#[test]
fn a_block_drawn_as_a_form_leaves_the_output_counted_per_row() {
    let done = run_drawn(Some("clipboard-toast"), &format!("{ROW}\n{ROW}"));
    let shape = shape(&done.entries);
    assert!(shape.iter().all(|s| !s.contains(ROW)), "{shape:?}");
    assert_eq!(done.dropped.get("chrome:clipboard-toast"), Some(&2));
    // Every row has its fate with the form, the window block and its position in the block.
    let fates: Vec<&str> = done.fated.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(fates, vec!["chrome:clipboard-toast"; 2]);
    let rows: Vec<Option<usize>> = done
        .fate_places
        .iter()
        .map(|p| p.as_ref().map(|p| p.1))
        .collect();
    assert_eq!(rows, vec![Some(0), Some(1)]);
    // Both rows belong to the one window block.
    let blocks: Vec<&str> = done
        .fate_places
        .iter()
        .map(|p| p.as_ref().unwrap().0.as_str())
        .collect();
    assert_eq!(blocks, vec!["3", "3"]);
}

fn report_with(fates: &[(&str, Option<(&str, usize)>)]) -> agr::transcript::Report {
    let mut r = agr::transcript::Report::default();
    for (fate, place) in fates {
        r.fated.push((fate.to_string(), 5, "row".to_string()));
        r.fate_holders.push(None);
        r.fate_places.push(place.map(|(b, p)| (b.to_string(), p)));
    }
    r
}

#[test]
fn a_fate_line_of_a_chrome_row_names_its_block_and_row() {
    let r = report_with(&[("chrome:effort-hint", Some(("70", 0)))]);
    let line = r.fate_line(0);
    assert_eq!(line["fate"], "chrome:effort-hint");
    assert_eq!(line["block"], "70");
    assert_eq!(line["row"], 0);
}

#[test]
fn a_fate_line_of_any_other_fate_has_no_block_and_no_row_key() {
    let r = report_with(&[("superseded", None)]);
    let line = r.fate_line(0);
    let mut keys: Vec<&str> = line
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, vec!["fate", "holder_seq", "kind", "text", "time"]);
}

#[test]
fn the_same_block_not_drawn_as_a_form_stays() {
    let done = run_drawn(None, ROW);
    assert!(shape(&done.entries).iter().any(|s| s.contains(ROW)));
}

#[test]
fn only_an_unknown_block_leaves_by_its_drawn_rule() {
    let mut l = Ledger::new();
    l.align_drawn(
        &[user(ROW), answer(ROW)],
        &[Some("clipboard-toast"), Some("clipboard-toast")],
        1000,
        &|_| Vec::new(),
    )
    .unwrap();
    assert_eq!(
        shape(&l.finish()),
        vec![format!("User:{ROW}"), format!("Assistant:{ROW}")]
    );
}
