//! Integration tests for the Claude parser: nothing is dropped without a measured rule.

use crate::helpers::claude_rows::*;
use agr::terminal::Color;
use agr::transcript::{BlockKind, Row, ToolState};

#[test]
fn rows_after_chrome_are_a_gap_not_dropped() {
    let yellow = dot("⏺ auto mode on", Color::Rgb(255, 193, 7));
    let blocks = parse(&[
        white("⏺ x"),
        yellow,
        plain("  warning text"),
        plain("  more"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "  warning text\n  more")
        ]
    );
    let blocks = parse(&[
        user("❯ /model"),
        plain("  ⎿  Kept model"),
        plain("     second line"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::User, "/model"),
            (BlockKind::Unknown, "     second line")
        ]
    );
}

#[test]
fn indented_prompt_glyph_in_a_block_stays_text() {
    let green = Color::Rgb(78, 186, 101);
    let blocks = parse(&[
        dot("⏺ Bash(x)", green),
        plain("  ⎿  run it:"),
        plain("     ❯ cargo test"),
        white("⏺ answer"),
        plain("  ❯ cargo build"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (
                BlockKind::Tool(ToolState::Done),
                "Bash(x)\n⎿  run it:\n   ❯ cargo test"
            ),
            (BlockKind::Assistant, "answer\n❯ cargo build"),
        ]
    );
}

#[test]
fn unmarked_row_is_an_unknown_gap_with_its_continuation() {
    let blocks = parse(&[
        white("⏺ x"),
        plain("Some banner line"),
        plain("  indented under it"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "Some banner line\n  indented under it"),
        ]
    );
}

#[test]
fn unmeasured_prompt_styles_are_unknown() {
    for fg in [
        Color::Rgb(153, 153, 153),
        Color::Indexed(246),
        Color::Indexed(153),
        Color::Default,
    ] {
        let blocks = parse(&[Row::new("❯ x", style(fg, Color::Default))]);
        assert_eq!(kinds(&blocks), vec![(BlockKind::Unknown, "❯ x")], "{fg:?}");
    }
}

const NOTE: &str = "Interrupted · What should Claude do instead?";

#[test]
fn interrupted_marker_row_is_an_unknown_gap() {
    // ADR 3.3, event 1550 is a half-frame row, not evidence for chrome.
    let odd = Color::Rgb(1, 2, 3);
    let row = format!("⏺ ⎿  {NOTE}");
    let blocks = parse(&[white("⏺ x"), dot(&row, odd)]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, row.as_str())
        ]
    );
}

#[test]
fn indented_interrupted_row_is_chrome_only_under_a_user_prompt() {
    let green = Color::Rgb(78, 186, 101);
    let note = format!("  ⎿  {NOTE}");
    let under_user = parse(&[user("❯ hi"), plain(&note)]);
    assert_eq!(kinds(&under_user), vec![(BlockKind::User, "hi")]);
    let under_assistant = parse(&[white("⏺ half"), plain(&note)]);
    assert_eq!(
        kinds(&under_assistant),
        vec![
            (BlockKind::Assistant, "half"),
            (BlockKind::Unknown, note.as_str())
        ]
    );
    let under_tool = parse(&[dot("⏺ Bash(x)", green), plain(&note)]);
    assert_eq!(
        kinds(&under_tool),
        vec![
            (BlockKind::Tool(ToolState::Done), "Bash(x)"),
            (BlockKind::Unknown, note.as_str())
        ]
    );
}

#[test]
fn other_interrupted_text_stays_in_the_tool_block() {
    let green = Color::Rgb(78, 186, 101);
    for result in ["Interrupted by user", "Interrupted system call"] {
        let blocks = parse(&[dot("⏺ Bash(x)", green), plain(&format!("  ⎿  {result}"))]);
        assert_eq!(
            kinds(&blocks),
            vec![(
                BlockKind::Tool(ToolState::Done),
                format!("Bash(x)\n⎿  {result}").as_str()
            )],
            "{result}"
        );
    }
}

#[test]
fn menu_coloured_prompt_at_column_0_is_an_unknown_gap() {
    // Only the indented menu row is measured (ADR 3.4).
    let menu = Row::new("❯ /model", style(Color::Rgb(177, 185, 249), Color::Default));
    assert_eq!(
        kinds(&parse(&[menu])),
        vec![(BlockKind::Unknown, "❯ /model")]
    );
}

#[test]
fn a_full_width_rule_row_alone_is_chrome_not_a_gap() {
    let rule = "─".repeat(40);
    let blocks = parse(&[white("⏺ x"), plain(""), plain(&rule), plain("  ⎿  $ ls /")]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "  ⎿  $ ls /")
        ]
    );
    let short = [white("⏺ x"), plain("──")];
    assert_eq!(
        kinds(&parse(&short)).len(),
        2,
        "a short run of dashes is text"
    );
}

#[test]
fn the_new_task_hint_above_the_input_box_is_chrome() {
    let grey = Color::Rgb(153, 153, 153);
    for hint in [
        "new task? /clear to save 381.7k tokens",
        "new task? /clear to save 432k tokens",
    ] {
        let row = dot(&format!("{}{hint}", " ".repeat(40)), grey);
        let blocks = parse(&[white("⏺ The answer."), plain("  more of it."), row]);
        assert_eq!(
            kinds(&blocks),
            vec![(BlockKind::Assistant, "The answer.\nmore of it.")],
            "{hint}"
        );
    }
}

#[test]
fn a_row_that_only_looks_like_the_new_task_hint_stays_text() {
    let grey = Color::Rgb(153, 153, 153);
    let blocks = parse(&[
        white("⏺ The answer."),
        dot("  new task? /clear to save my notes", grey),
        dot("  new task? /clear to save 3 tokens now", grey),
        plain("  new task? /clear to save 381.7k tokens"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![(
            BlockKind::Assistant,
            "The answer.\nnew task? /clear to save my notes\nnew task? /clear to save 3 tokens now\nnew task? /clear to save 381.7k tokens"
        )]
    );
}

#[test]
fn a_row_that_is_only_the_pill_is_chrome_and_a_row_that_holds_it_is_not() {
    let pill = "1 new message (click) ↓";
    let only = Row {
        shaded: pill.to_string(),
        ..plain(&format!("{}{pill}", " ".repeat(40)))
    };
    let blocks = parse(&[white("⏺ The answer."), only]);
    assert_eq!(kinds(&blocks), vec![(BlockKind::Assistant, "The answer.")]);
    // The pill hides text of a row that still shows some, that row is a gap, not chrome.
    let text = format!("  text before {pill} text after");
    let over = Row {
        shaded: pill.to_string(),
        ..plain(&text)
    };
    let blocks = parse(&[white("⏺ The answer."), over]);
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].text,
        format!("The answer.\ntext before {pill} text after")
    );
}

#[test]
fn the_jump_to_bottom_pill_alone_on_a_row_is_chrome() {
    let pill = "Jump to bottom (click) ↓";
    let only = Row {
        shaded: pill.to_string(),
        ..plain(&format!("{}{pill}", " ".repeat(60)))
    };
    let blocks = parse(&[white("⏺ The answer."), only]);
    assert_eq!(kinds(&blocks), vec![(BlockKind::Assistant, "The answer.")]);
}
