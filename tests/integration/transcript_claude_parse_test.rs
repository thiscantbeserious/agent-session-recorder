//! Integration tests for the Claude Code parser, rows to blocks.

use crate::helpers::claude_rows::*;
use agr::terminal::{Cell, CellStyle, Color};
use agr::transcript::{BlockKind, Row, ToolState};

#[test]
fn row_from_cells_keeps_text_and_first_visible_style() {
    let s = style(Color::Rgb(1, 2, 3), Color::Default);
    let mut cells = vec![
        Cell {
            char: ' ',
            style: CellStyle::default()
        };
        2
    ];
    cells.extend("hi".chars().map(|char| Cell { char, style: s }));
    cells.push(Cell {
        char: ' ',
        style: CellStyle::default(),
    });
    let row = Row::from_cells(&cells);
    assert_eq!(row.text, "  hi");
    assert_eq!(row.first, s);
}

#[test]
fn row_from_cells_keeps_last_shaded_and_second_cell_styles() {
    let red = style(Color::Red, Color::Default);
    let grey = style(Color::Default, Color::Rgb(9, 9, 9));
    let cell = |char, style| Cell { char, style };
    let row = Row::from_cells(&[
        cell(' ', grey),
        cell('a', red),
        cell(' ', grey),
        cell('b', grey),
        cell('c', red),
        cell(' ', grey),
        cell(' ', red),
    ]);
    assert_eq!(row.text, " a bc");
    assert_eq!((row.first, row.after_marker, row.last), (red, grey, red));
    // The shaded text is trimmed.
    assert_eq!(row.shaded, "b");
    // A cell that is whitespace but no space past the text is still the first visible cell.
    let row = Row::from_cells(&[cell(' ', grey), cell('\u{a0}', red), cell(' ', grey)]);
    assert_eq!((row.text.as_str(), row.first, row.last), ("", red, red));
    assert_eq!(row.after_marker, CellStyle::default());
    // A blank row has no visible cell.
    let row = Row::from_cells(&[cell(' ', grey)]);
    assert_eq!((row.first, row.last, row.after_marker), Default::default());
}

#[test]
fn submitted_prompt_is_user_block() {
    let blocks = parse(&[user("❯ fix the test"), user("  and the doc")]);
    assert_eq!(
        kinds(&blocks),
        vec![(BlockKind::User, "fix the test\nand the doc")]
    );
}

#[test]
fn white_dot_is_assistant() {
    let blocks = parse(&[
        white("⏺ Session works."),
        plain("  Second line."),
        plain(""),
        plain("  Third."),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![(
            BlockKind::Assistant,
            "Session works.\nSecond line.\n\nThird."
        )]
    );
}

#[test]
fn green_red_grey_dot_is_tool_with_result_rows() {
    let green = Color::Rgb(78, 186, 101);
    let red = Color::Rgb(255, 107, 128);
    let grey = Color::Rgb(153, 153, 153);
    let blocks = parse(&[
        dot("⏺ Read(a)", green),
        plain("  ⎿  Read 3 files"),
        dot("⏺ Bash(b)", red),
        plain("  ⎿  Error: boom"),
        dot("⏺ Bash(c)", grey),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Tool(ToolState::Done), "Read(a)\n⎿  Read 3 files"),
            (
                BlockKind::Tool(ToolState::Failed),
                "Bash(b)\n⎿  Error: boom"
            ),
            (BlockKind::Tool(ToolState::Running), "Bash(c)"),
        ]
    );
}

#[test]
fn indexed_palette_of_older_versions_is_known() {
    let blocks = parse(&[
        Row::new("❯ hi", style(Color::Indexed(239), Color::Indexed(237))),
        dot("⏺ ok", Color::Indexed(231)),
        dot("⏺ Read(a)", Color::Indexed(114)),
        dot("⏺ Bash(b)", Color::Indexed(211)),
        dot("⏺ Bash(c)", Color::Indexed(246)),
    ]);
    let got: Vec<BlockKind> = blocks.iter().map(|b| b.kind).collect();
    assert_eq!(
        got,
        vec![
            BlockKind::User,
            BlockKind::Assistant,
            BlockKind::Tool(ToolState::Done),
            BlockKind::Tool(ToolState::Failed),
            BlockKind::Tool(ToolState::Running),
        ]
    );
}

#[test]
fn collapsed_marker_flags_tool() {
    let green = Color::Rgb(78, 186, 101);
    let blocks = parse(&[
        dot("⏺ Read(a)", green),
        plain("  ⎿  Read 3 files (ctrl+o to expand)"),
        dot("⏺ Bash(b)", green),
        plain("  ⎿  line"),
        plain("     … +12 lines (ctrl+o to expand)"),
        dot("⏺ Bash(c)", green),
        plain("  ⎿  fine"),
    ]);
    let flags: Vec<bool> = blocks.iter().map(|b| b.collapsed).collect();
    assert_eq!(flags, vec![true, true, false]);
}

#[test]
fn unknown_dot_colour_is_unknown_block() {
    let blocks = parse(&[dot("⏺ odd", Color::Rgb(1, 2, 3)), plain("  more")]);
    assert_eq!(kinds(&blocks), vec![(BlockKind::Unknown, "⏺ odd\n  more")]);
}

#[test]
fn rows_before_first_marker_are_cut() {
    let blocks = parse(&[
        plain("  tail of earlier"),
        plain("  more"),
        white("⏺ answer"),
    ]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Cut, "tail of earlier\nmore"),
            (BlockKind::Assistant, "answer")
        ]
    );
}

#[test]
fn footer_input_box_is_chrome() {
    let blocks = parse_page(&[
        user("❯ hi"),
        white("⏺ hello"),
        rule(),
        plain("❯ draft"),
        rule(),
        plain("  ? for shortcuts"),
    ])
    .unwrap();
    assert_eq!(
        kinds(&blocks),
        vec![(BlockKind::User, "hi"), (BlockKind::Assistant, "hello")]
    );
    assert!(parse_page(&[rule(), plain("❯ draft"), rule()])
        .unwrap()
        .is_empty());
}

#[test]
fn page_without_footer_is_not_parsed() {
    let rows = [
        white("⏺ answer"),
        plain("  ⏵⏵ accept edits on"),
        plain("  1. Yes"),
        plain("  2. No"),
    ];
    assert!(parse_page(&rows).is_none());
}

#[test]
fn queued_message_is_chrome() {
    let queued = Row::new("❯ later", style(Color::Rgb(255, 255, 255), Color::Default));
    let blocks = parse(&[white("⏺ x"), queued, plain("  queued continuation")]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "  queued continuation")
        ]
    );
}

#[test]
fn slash_menu_is_chrome() {
    let menu = Row::new(
        "  ❯ /model",
        style(Color::Rgb(177, 185, 249), Color::Default),
    );
    let blocks = parse(&[white("⏺ x"), menu, plain("    Set the model")]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "    Set the model")
        ]
    );
}

#[test]
fn timing_look_alike_rows_are_unknown_gaps() {
    // Only the measured spinner and timing shapes are chrome (ADR 3.4, stage 5b).
    for text in ["Thought for 4s", "Worked for 2m", "Worked for them all day"] {
        let blocks = parse(&[white("⏺ x"), plain(text)]);
        assert_eq!(
            kinds(&blocks),
            vec![(BlockKind::Assistant, "x"), (BlockKind::Unknown, text)],
            "{text}"
        );
    }
}

#[test]
fn yellow_notice_is_chrome() {
    let yellow = Color::Rgb(255, 193, 7);
    let blocks = parse(&[white("⏺ x"), dot("⏺ auto mode on", yellow)]);
    assert_eq!(kinds(&blocks), vec![(BlockKind::Assistant, "x")]);
}

#[test]
fn slash_command_is_user_block() {
    assert_eq!(
        kinds(&parse(&[user("❯ /model")])),
        vec![(BlockKind::User, "/model")]
    );
}

#[test]
fn local_command_output_is_chrome() {
    for under in [
        "  ⎿  Kept model as Opus 5.5",
        "  ⎿  Stop hook error: failed",
        "  ⎿  Interrupted · What should Claude do instead?",
    ] {
        let blocks = parse(&[user("❯ /model"), plain(under)]);
        assert_eq!(kinds(&blocks), vec![(BlockKind::User, "/model")], "{under}");
    }
}

#[test]
fn result_row_under_assistant_is_unknown() {
    let blocks = parse(&[white("⏺ x"), plain("  ⎿  odd")]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::Assistant, "x"),
            (BlockKind::Unknown, "  ⎿  odd")
        ]
    );
}

#[test]
fn resume_turn_is_reported() {
    assert_eq!(
        kinds(&parse(&[user("❯ /resume")])),
        vec![(BlockKind::User, "/resume")]
    );
}

#[test]
fn cut_block_with_an_expand_marker_is_collapsed() {
    let blocks = parse(&[
        plain("  ⎿  more"),
        plain("  ⎿  … +9 lines (ctrl+o to expand)"),
    ]);
    assert_eq!(blocks.len(), 1);
    assert!(blocks[0].collapsed);
}

fn grey(text: &str) -> Row {
    dot(text, Color::Rgb(153, 153, 153))
}

#[test]
fn mcp_group_summary_is_tool_block() {
    let rows = [
        white("⏺ Here is the answer."),
        plain("  more answer"),
        plain(""),
        grey("  Called Hubix 6 times, ran 1 shell command"),
    ];
    let blocks = parse(&rows);
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        (blocks[0].kind, blocks[0].text.as_str()),
        (BlockKind::Assistant, "Here is the answer.\nmore answer")
    );
    assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Done));
    assert_eq!(blocks[1].text, "Called Hubix 6 times, ran 1 shell command");
    assert!(blocks[1].collapsed);
}

#[test]
fn shell_only_group_summary_is_tool_block() {
    let rows = [white("⏺ done"), plain(""), grey("  ran 2 shell commands")];
    let blocks = parse(&rows);
    assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Done));
    assert_eq!(blocks[1].text, "ran 2 shell commands");
}

#[test]
fn other_grey_row_after_blank_is_unknown() {
    let rows = [white("⏺ done"), plain(""), grey("  Something else")];
    let blocks = parse(&rows);
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        (blocks[1].kind, blocks[1].text.as_str()),
        (BlockKind::Unknown, "  Something else")
    );
}

#[test]
fn group_looking_row_without_a_blank_before_stays_in_the_block() {
    let rows = [white("⏺ done"), grey("  Called it a day")];
    let blocks = parse(&rows);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].text, "done\nCalled it a day");
}

#[test]
fn indented_further_grey_rows_after_blank_stay_in_the_block() {
    let green = Color::Rgb(78, 186, 101);
    let rows = [
        dot("⏺ Bash(x)", green),
        plain("  ⎿  line 1"),
        plain(""),
        grey("     line 3"),
    ];
    let blocks = parse(&rows);
    assert_eq!(blocks.len(), 1);
}

#[test]
fn inline_mcp_row_is_tool() {
    let green = Color::Rgb(78, 186, 101);
    let row = "⏺ toolhubbed - Resize browser window (MCP)(width: 1440, height: 900)";
    let blocks = parse(&[dot(row, green)]);
    assert_eq!(blocks[0].kind, BlockKind::Tool(ToolState::Done));
}

#[test]
fn slash_menu_in_the_256_colour_palette_does_not_join_the_prompt() {
    let menu = Row::new(
        "  ❯ /exit                       Exit the CLI",
        style(Color::Indexed(153), Color::Default),
    );
    let blocks = parse(&[
        user("❯ Say hi."),
        plain(""),
        menu,
        plain("    /context                    Visualize usage"),
    ]);
    assert_eq!(blocks[0].kind, BlockKind::User);
    assert_eq!(blocks[0].text, "Say hi.");
}

#[test]
fn a_user_block_continues_only_on_rows_with_the_prompt_background() {
    let dark = |text: &str| {
        Row::new(
            text,
            style(Color::Rgb(255, 255, 255), Color::Rgb(55, 55, 55)),
        )
    };
    let dark256 = |text: &str| Row::new(text, style(Color::Indexed(231), Color::Indexed(237)));
    let blocks = parse(&[
        user("❯ first line"),
        dark("  second line"),
        plain(""),
        dark("  after blank"),
    ]);
    assert_eq!(blocks[0].text, "first line\nsecond line\n\nafter blank");
    let blocks = parse(&[user("❯ first line"), dark256("  second line")]);
    assert_eq!(blocks.len(), 1);
    // A stale row of an earlier text under the prompt is no part of it.
    let blocks = parse(&[user("❯ wait what"), plain("     hey end")]);
    assert_eq!(
        kinds(&blocks),
        vec![
            (BlockKind::User, "wait what"),
            (BlockKind::Unknown, "     hey end")
        ]
    );
    let blocks = parse(&[user("❯ wait what"), plain(""), plain("     hey end")]);
    assert_eq!(blocks[0].text, "wait what");
    assert_eq!(blocks.len(), 2);
}

#[test]
fn a_group_row_right_under_the_prompt_is_a_tool_not_part_of_the_prompt() {
    // Measured in a live probe (kinds-inline): a call without text before it draws its group row
    // directly under the prompt, no blank row between.
    let grey256 = |text: &str| Row::new(text, style(Color::Indexed(246), Color::Default));
    for group in [
        "  Read 1 file (ctrl+o to expand)",
        "  Searched for 1 pattern (ctrl+o to expand)",
        "  Listed 1 directory (ctrl+o to expand)",
    ] {
        let blocks = parse(&[user("❯ run it"), grey256(group), white("⏺ ok")]);
        assert_eq!(
            kinds(&blocks),
            vec![
                (BlockKind::User, "run it"),
                (BlockKind::Tool(ToolState::Done), group.trim_start()),
                (BlockKind::Assistant, "ok"),
            ],
            "{group}"
        );
    }
    // A wrapped prompt line keeps its background and stays in the prompt.
    let blocks = parse(&[user("❯ run it"), grey256("  and then more")]);
    assert_eq!(blocks[0].kind, BlockKind::User);
}

#[test]
fn rows_are_equal_when_text_and_first_style_are_equal_whatever_their_last_cell() {
    // The last cell style only tells a grey tail, it must not make two pages differ.
    let a = Row::new("  same text", style(Color::Rgb(1, 2, 3), Color::Default));
    let b = Row {
        last: style(Color::Rgb(9, 9, 9), Color::Default),
        ..a.clone()
    };
    assert_eq!(a, b);
}
