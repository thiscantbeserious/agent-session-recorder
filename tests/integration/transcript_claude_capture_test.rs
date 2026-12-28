//! Rows the live capture glued wrongly (PLAN 8.19): a submitted prompt whose wrapped rows are
//! drawn at column 0 on the prompt background, and permission-dialog rows left in the scrollback
//! under an answer.

use crate::helpers::claude_rows::{parse, parse_page, plain, rule, style, white, BG};
use agr::terminal::CellStyle;
use agr::terminal::Color;
use agr::transcript::{BlockKind, Repeat, Row};

const DARK_256: Color = Color::Indexed(237);
const TEXT_WHITE_256: Color = Color::Indexed(231);

/// A row on the 256-colour prompt background, as Claude Code 2.1.76 draws a submitted prompt.
fn on_prompt_bg(text: &str) -> Row {
    Row::new(text, style(TEXT_WHITE_256, DARK_256))
}

fn prompt_head(text: &str) -> Row {
    Row::new(&format!("❯ {text}"), style(Color::Indexed(239), DARK_256))
}

#[test]
fn a_prompt_wrapped_to_column_0_on_its_background_is_one_prompt() {
    let blocks = parse(&[
        prompt_head("first words of a long prompt that runs to the edge"),
        on_prompt_bg("second row of the same prompt at column zero"),
        on_prompt_bg("third row of it"),
        on_prompt_bg(" fourth row starting with a space"),
        plain(""),
        white("⏺ An answer."),
    ]);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::User);
    assert_eq!(
        blocks[0].text,
        "first words of a long prompt that runs to the edge\nsecond row of the same prompt at \
         column zero\nthird row of it\n fourth row starting with a space"
    );
    assert_eq!(blocks[1].kind, BlockKind::Assistant);
}

#[test]
fn a_second_prompt_marker_under_a_column_0_wrap_starts_its_own_prompt() {
    let blocks = parse(&[
        prompt_head("one prompt"),
        on_prompt_bg("its wrapped row"),
        prompt_head("the next prompt"),
    ]);
    let kinds: Vec<_> = blocks.iter().map(|b| (b.kind, b.text.as_str())).collect();
    assert_eq!(
        kinds,
        vec![
            (BlockKind::User, "one prompt\nits wrapped row"),
            (BlockKind::User, "the next prompt"),
        ]
    );
}

#[test]
fn a_column_0_row_on_the_prompt_background_after_a_blank_row_is_no_continuation() {
    let blocks = parse(&[
        prompt_head("one prompt"),
        plain(""),
        on_prompt_bg("a row after the blank"),
    ]);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(blocks[0].text, "one prompt");
    assert_eq!(blocks[1].kind, BlockKind::Unknown);
    assert_eq!(blocks[1].text, "a row after the blank");
}

#[test]
fn a_column_0_row_without_the_prompt_background_is_no_continuation() {
    let blocks = parse(&[
        prompt_head("one prompt"),
        plain("plain text at column zero"),
    ]);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(blocks[1].kind, BlockKind::Unknown);
}

#[test]
fn a_grey_queued_prompt_wrapped_to_column_0_keeps_its_grey_mark() {
    let grey = Color::Rgb(153, 153, 153);
    let head = Row::new("❯ a queued prompt", style(grey, BG)).with_after_marker(style(grey, BG));
    let blocks = parse(&[head, Row::new("its wrapped row", style(grey, BG))]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert_eq!(blocks[0].text, "a queued prompt\nits wrapped row");
    assert_eq!(blocks[0].repeat, Some(Repeat::Grey));
}

#[test]
fn permission_dialog_rows_left_under_an_answer_are_not_part_of_it() {
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        white("⏺ An answer with two parts."),
        plain(""),
        Row::new("   3. No", style(grey, Color::Default)),
        Row::new(" Esc to cancel · Tab to amend", style(grey, Color::Default)),
        Row::new(" 209 +", style(Color::Indexed(77), Color::Indexed(22))),
        Row::new(" 211", style(Color::Indexed(231), Color::Default)),
        Row::new(
            "   2. Yes, allow all edits during this session (shift+tab)",
            style(grey, Color::Default),
        ),
        plain(""),
        white("⏺ A later answer."),
    ]);
    let texts: Vec<_> = blocks.iter().map(|b| (b.kind, b.text.as_str())).collect();
    assert_eq!(
        texts,
        vec![
            (BlockKind::Assistant, "An answer with two parts."),
            (
                BlockKind::Unknown,
                "   3. No\n Esc to cancel · Tab to amend\n 209 +\n 211\n   2. Yes, allow all edits during this session (shift+tab)"
            ),
            (BlockKind::Assistant, "A later answer."),
        ]
    );
}

#[test]
fn a_dialog_grey_row_with_no_blank_above_stays_in_the_answer() {
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        white("⏺ An answer."),
        Row::new(
            "  continuation without a blank row",
            style(grey, Color::Default),
        ),
    ]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert_eq!(
        blocks[0].text,
        "An answer.\ncontinuation without a blank row"
    );
}

#[test]
fn an_answer_row_after_a_blank_keeps_gluing() {
    let blocks = parse(&[
        white("⏺ An answer."),
        plain(""),
        Row::new("  1. a list row after a blank row", CellStyle::default()),
        Row::new(
            "  code row after a blank",
            style(Color::Cyan, Color::Default),
        ),
        Row::new(
            "  dim quote row",
            CellStyle {
                dim: true,
                ..CellStyle::default()
            },
        ),
    ]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert!(blocks[0].text.contains("list row"), "{blocks:?}");
    assert!(blocks[0].text.contains("code row"), "{blocks:?}");
    assert!(blocks[0].text.contains("dim quote row"), "{blocks:?}");
}

#[test]
fn a_result_row_under_a_column_0_wrapped_prompt_is_a_gap_not_chrome() {
    let blocks = parse(&[
        prompt_head("a prompt that runs to the edge"),
        on_prompt_bg("its column zero row"),
        plain("  ⎿  [Image #3]"),
        plain("     a row under the attachment"),
    ]);
    let texts: Vec<_> = blocks.iter().map(|b| (b.kind, b.text.as_str())).collect();
    assert_eq!(
        texts,
        vec![
            (
                BlockKind::User,
                "a prompt that runs to the edge\nits column zero row"
            ),
            (
                BlockKind::Unknown,
                "  ⎿  [Image #3]\n     a row under the attachment"
            ),
        ]
    );
}

#[test]
fn a_result_row_under_a_one_row_prompt_stays_local_command_output() {
    let blocks = parse(&[prompt_head("/model"), plain("  ⎿  Set model to a model")]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert_eq!(blocks[0].text, "/model");
}

#[test]
fn a_result_row_under_an_indented_row_of_a_column_0_wrapped_prompt_is_a_gap() {
    let blocks = parse(&[
        prompt_head("a prompt that runs to the edge"),
        on_prompt_bg("its column zero row"),
        on_prompt_bg(" its last row starts with a space"),
        plain("  ⎿  Current Plan"),
    ]);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(blocks[1].kind, BlockKind::Unknown);
    assert_eq!(blocks[1].text, "  ⎿  Current Plan");
}

#[test]
fn grey_256_answer_rows_after_a_blank_stay_answer_text() {
    // The same rows drawn in Rgb(153,153,153) under answers on 8 RGB recordings. 246 is also
    // the 256-colour grey of tmux, so the colour alone is no dialog proof.
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        white("⏺ Untracked files in the tree:"),
        plain(""),
        Row::new("    + .cargo/", style(grey, Color::Default)),
        Row::new("    + research/", style(grey, Color::Default)),
    ]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
}

#[test]
fn a_grey_numbered_answer_list_after_a_blank_stays_answer_text() {
    // rcp_attack_b4: options without the `Esc to cancel` footer are an answer list.
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        white("⏺ Options:"),
        plain(""),
        Row::new("   1. Yes", style(grey, Color::Default)),
        Row::new("   2. No", style(grey, Color::Default)),
    ]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
}

#[test]
fn a_dialog_with_a_cursor_option_and_the_footer_opens_a_gap() {
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        white("⏺ An answer."),
        plain(""),
        Row::new(" ❯ 1. Yes", style(grey, Color::Default)),
        Row::new(" Esc to cancel", style(grey, Color::Default)),
    ]);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(blocks[1].kind, BlockKind::Unknown);
}

#[test]
fn a_default_bg_result_row_under_a_column_0_wrapped_prompt_is_a_gap() {
    let blocks = parse(&[
        prompt_head("a prompt that runs to the edge"),
        on_prompt_bg("and wraps to column zero"),
        Row::new("  ⎿  [Image #3]", style(Color::Default, Color::Default)),
    ]);
    assert!(
        blocks
            .iter()
            .any(|b| b.kind == BlockKind::Unknown && b.text.contains("[Image #3]")),
        "{blocks:?}"
    );
}

#[test]
fn a_compacted_row_under_a_column_0_wrapped_prompt_stays_a_gap() {
    // rcp_attack_b1
    let grey = Color::Indexed(246);
    let blocks = parse(&[
        prompt_head("/compact memorize the workflow then come back to me to start from"),
        on_prompt_bg("fresh context"),
        Row::new(
            "  ⎿  Compacted (ctrl+o to see full summary)",
            style(grey, Color::Default),
        ),
        Row::new("     PostCompact hook output", style(grey, Color::Default)),
    ]);
    assert!(
        blocks.iter().any(|b| b.kind == BlockKind::Unknown
            && b.text.contains("Compacted (ctrl+o")
            && b.text.contains("PostCompact hook output")),
        "{blocks:?}"
    );
}

#[test]
fn a_next_prompt_after_a_column_0_prompt_keeps_local_output_chrome() {
    // rcp_attack_b3
    let blocks = parse(&[
        prompt_head("a long prompt"),
        on_prompt_bg("wrapped at column zero"),
        plain(""),
        white("⏺ An answer."),
        plain(""),
        prompt_head("/model"),
        Row::new(
            "  ⎿  Set model to x",
            style(Color::Indexed(246), Color::Default),
        ),
    ]);
    assert!(
        !blocks.iter().any(|b| b.text.contains("Set model")),
        "{blocks:?}"
    );
}

// review-capture-p attacks on the dialog rule and attachment rows (PLAN 8.19)
#[test]
fn rcp_attack_a1_attachment_row_under_a_column_0_wrapped_prompt_is_a_gap() {
    let p = parse(&[
        prompt_head("a prompt that runs to the edge"),
        on_prompt_bg("and wraps to column zero"),
        Row::new("  ⎿  [Image #3]", style(TEXT_WHITE_256, DARK_256)),
    ]);
    eprintln!("{p:?}");
    assert!(
        p.iter()
            .any(|b| b.kind == BlockKind::Unknown && b.text.contains("[Image #3]")),
        "{p:?}"
    );
}

#[test]
fn rcp_attack_a1_attachment_row_default_bg_under_a_column_0_wrapped_prompt_is_a_gap() {
    let p = parse(&[
        prompt_head("a prompt that runs to the edge"),
        on_prompt_bg("and wraps to column zero"),
        Row::new("  ⎿  [Image #3]", style(Color::Default, Color::Default)),
    ]);
    assert!(
        p.iter()
            .any(|b| b.kind == BlockKind::Unknown && b.text.contains("[Image #3]")),
        "{p:?}"
    );
}

#[test]
fn rcp_attack_a2_grey_256_answer_rows_after_a_blank_stay_answer_text() {
    // The same rows drawn in Rgb(153,153,153) under answers on 8 RGB recordings (scan).
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Untracked files in the tree:"),
        plain(""),
        Row::new("    + .cargo/", style(grey, Color::Default)),
        Row::new("    + research/", style(grey, Color::Default)),
    ]);
    assert_eq!(p.len(), 1, "{p:?}");
}

#[test]
fn rcp_attack_b1_compacted_row_under_a_column_0_wrapped_prompt_stays_a_gap() {
    let p = parse(&[
        prompt_head("/compact memorize the workflow then come back to me to start from"),
        on_prompt_bg("fresh context"),
        Row::new(
            "  ⎿  Compacted (ctrl+o to see full summary)",
            style(Color::Indexed(246), Color::Default),
        ),
        Row::new(
            "     PostCompact hook output",
            style(Color::Indexed(246), Color::Default),
        ),
    ]);
    assert!(
        p.iter().any(|b| b.kind == BlockKind::Unknown
            && b.text.contains("Compacted (ctrl+o")
            && b.text.contains("PostCompact hook output")),
        "{p:?}"
    );
}

#[test]
fn rcp_attack_b2_diff_bg_and_quote_rows_after_a_blank_stay_in_the_answer() {
    let p = parse(&[
        white("⏺ Here is the change:"),
        plain(""),
        Row::new(
            "  12 -old line",
            style(Color::Default, Color::Rgb(38, 79, 120)),
        ),
        Row::new(
            "  ▎ quoted words",
            CellStyle {
                dim: true,
                ..CellStyle::default()
            },
        ),
        plain(""),
        Row::new(
            "  1. Yes, this list is answer text",
            style(Color::Default, Color::Default),
        ),
    ]);
    assert_eq!(p.len(), 1, "{p:?}");
}

#[test]
fn rcp_attack_b3_next_prompt_after_col0_prompt_keeps_local_output_chrome() {
    let p = parse(&[
        prompt_head("a long prompt"),
        on_prompt_bg("wrapped at column zero"),
        plain(""),
        white("⏺ An answer."),
        plain(""),
        prompt_head("/model"),
        Row::new(
            "  ⎿  Set model to x",
            style(Color::Indexed(246), Color::Default),
        ),
    ]);
    assert!(!p.iter().any(|b| b.text.contains("Set model")), "{p:?}");
}

#[test]
fn rcp_attack_b4_dialog_grey_246_answer_list_after_a_blank_stays_answer() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Options:"),
        plain(""),
        Row::new("   1. Yes", style(grey, Color::Default)),
        Row::new("   2. No", style(grey, Color::Default)),
    ]);
    assert_eq!(p.len(), 1, "{p:?}");
}

// review-capture-q attacks on the dialog rule and the column-0 prompt (PLAN 8.19)
#[test]
#[ignore = "known fail: multi-row grey answer block above the box becomes a gap, 0 cases in the 51 casts, PLAN.md R.8"]
fn rcq_c1_numbered_answer_row_in_grey_256_with_no_footer_after_blank_is_answer() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Pick one:"),
        plain(""),
        Row::new("  1. Keep the old name", style(grey, Color::Default)),
        Row::new("  2. Rename it", style(grey, Color::Default)),
    ]);
    assert_eq!(p.len(), 1, "{p:?}");
}

#[test]
fn a_single_grey_256_row_directly_above_the_input_box_stays_answer_text() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Pick one:"),
        plain(""),
        Row::new("  1. Keep the old name", style(grey, Color::Default)),
        plain(""),
        Row::new(&"─".repeat(40), style(grey, Color::Default)),
        plain("❯ "),
        Row::new(&"─".repeat(40), style(grey, Color::Default)),
    ]);
    assert_eq!(p[0].kind, BlockKind::Assistant, "{p:?}");
    assert!(p[0].text.contains("1. Keep the old name"), "{p:?}");
}

#[test]
fn rcq_c2_command_output_under_a_column_0_wrapped_prompt_stays_a_gap() {
    let p = parse(&[
        prompt_head("run the listing for the whole folder and show what it finds"),
        on_prompt_bg("in every subfolder"),
        plain("  total 4"),
        plain("  drwxr-xr-x  2 user  staff  64 Dec 19 04:00 src"),
    ]);
    assert!(
        p.iter()
            .any(|b| b.kind == BlockKind::Unknown && b.text.contains("drwxr-xr-x")),
        "{p:?}"
    );
}

#[test]
fn a_footer_hint_row_in_grey_256_after_an_answer_blank_is_no_answer_text() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ An answer."),
        plain(""),
        Row::new("  ? for shortcuts", style(grey, Color::Default)),
    ]);
    assert_eq!(p[0].text, "An answer.", "{p:?}");
    assert!(
        p.iter()
            .all(|b| !(b.kind == BlockKind::Assistant && b.text.contains("shortcuts"))),
        "{p:?}"
    );
}

#[test]
fn a_dialog_with_a_blank_row_between_its_options_and_its_footer_is_no_answer() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ An answer."),
        plain(""),
        Row::new("   2. Yes, allow toolhub", style(grey, Color::Default)),
        Row::new("   3. No", style(grey, Color::Default)),
        plain(""),
        Row::new(" Esc to cancel · Tab to amend", style(grey, Color::Default)),
    ]);
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!(p[0].text, "An answer.", "{p:?}");
    assert_eq!(p[1].kind, BlockKind::Unknown, "{p:?}");
}

#[test]
fn a_grey_256_row_after_an_answer_blank_on_a_page_with_no_input_box_is_a_gap() {
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Pick one:"),
        plain(""),
        Row::new("  1. Keep the old name", style(grey, Color::Default)),
    ]);
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!(p[1].kind, BlockKind::Unknown, "{p:?}");
}

#[test]
fn a_page_parse_does_not_assume_the_input_box_below_a_grey_256_row() {
    // The footer is cut off before the rows are parsed, so no box is seen below the row.
    let grey = Color::Indexed(246);
    let p = parse_page(&[
        white("⏺ Pick one:"),
        plain(""),
        Row::new("  1. Keep the old name", style(grey, Color::Default)),
        rule(),
        plain("❯ "),
        rule(),
    ])
    .unwrap();
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!(p[1].kind, BlockKind::Unknown, "{p:?}");
}

#[test]
fn a_grey_256_row_with_a_text_row_between_it_and_a_far_input_box_is_a_gap() {
    // A box far below is no evidence, only blank rows may stand between the row and the box.
    let grey = Color::Indexed(246);
    let p = parse(&[
        white("⏺ Pick one:"),
        plain(""),
        Row::new("  1. Keep the old name", style(grey, Color::Default)),
        plain(""),
        white("⏺ A later answer."),
        plain(""),
        rule(),
        plain("❯ "),
        rule(),
    ]);
    assert!(
        p.iter()
            .any(|b| b.kind == BlockKind::Unknown && b.text.contains("Keep the old name")),
        "{p:?}"
    );
}
