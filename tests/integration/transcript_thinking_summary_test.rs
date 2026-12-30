//! Integration tests for the inline thinking summary block (ADR 3.4, decision 41): a white `⏺`
//! text whose last row ends in the grey tail ` ·` NBSP `summary` is thinking the screen proves.

use crate::helpers::claude_rows::{kinds, parse, plain, white};
use crate::helpers::ledger_blocks::shape;
use agr::transcript::{Block, BlockKind, Ledger};

#[test]
fn inline_thinking_summary_block_is_thinking_turn() {
    let rows = [
        white("⏺ checking the rules,"),
        grey_tail("  then going on. ·\u{a0}summary"),
        plain(""),
        white("⏺ the answer"),
    ];
    assert_eq!(
        kinds(&parse(&rows)),
        vec![
            (BlockKind::Thinking, "checking the rules,\nthen going on."),
            (BlockKind::Assistant, "the answer")
        ]
    );
}

#[test]
fn the_tail_on_its_own_row_is_not_part_of_the_text() {
    let rows = [
        white("⏺ checking the rules"),
        plain("  between the two."),
        grey_tail("  ·\u{a0}summary"),
    ];
    assert_eq!(
        kinds(&parse(&rows)),
        vec![(BlockKind::Thinking, "checking the rules\nbetween the two.")]
    );
}

#[test]
fn a_summary_tail_that_is_not_exact_stays_an_answer() {
    for text in ["⏺ x · summary", "⏺ x ·\u{a0}summary of it", "⏺ x summary"] {
        let blocks = parse(&[white(text)]);
        assert_eq!(blocks[0].kind, BlockKind::Assistant, "{text}");
    }
}

#[test]
fn a_thinking_block_is_written_as_a_thinking_turn() {
    let mut ledger = Ledger::new();
    let block = Block {
        kind: BlockKind::Thinking,
        text: "checking the rules".into(),
        collapsed: false,
        repeat: None,
    };
    ledger.follow(&[block], 1000).unwrap();
    assert_eq!(shape(&ledger.finish()), vec!["Thinking:checking the rules"]);
}

fn grey_tail(text: &str) -> agr::transcript::Row {
    use agr::terminal::{CellStyle, Color};
    let grey = CellStyle {
        fg: Color::Rgb(153, 153, 153),
        ..CellStyle::default()
    };
    agr::transcript::Row {
        last: grey,
        ..plain(text)
    }
}

#[test]
fn the_tail_must_be_grey() {
    // The same words in white are an answer that says `summary`.
    let rows = [
        white("⏺ checking the rules,"),
        plain("  then going on. ·\u{a0}summary"),
    ];
    let blocks = parse(&rows);
    assert_eq!(blocks[0].kind, BlockKind::Assistant);
    assert_eq!(
        blocks[0].text,
        "checking the rules,\nthen going on. ·\u{a0}summary"
    );
}

#[test]
fn a_grey_tail_makes_thinking() {
    let rows = [
        white("⏺ checking the rules,"),
        grey_tail("  then going on. ·\u{a0}summary"),
    ];
    assert_eq!(
        kinds(&parse(&rows)),
        vec![(BlockKind::Thinking, "checking the rules,\nthen going on.")]
    );
}
