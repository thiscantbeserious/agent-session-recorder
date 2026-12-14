//! Integration tests for the measured chrome and group rules of ADR 3.4 (stage 5b).
//! Every rule has near misses that must stay unknown or text, no real text is swallowed.

use crate::helpers::claude_rows::*;
use agr::terminal::Color;
use agr::transcript::claude::{parse_accounted, parse_page_accounted};
use agr::transcript::{BlockKind, Repeat, Row, RowAccount, ToolState};

const ORANGE: Color = Color::Rgb(215, 119, 87);
const GREY: Color = Color::Rgb(153, 153, 153);
const YELLOW: Color = Color::Rgb(255, 193, 7);
const PURPLE: Color = Color::Rgb(175, 135, 255);
const RULE_GREY: Color = Color::Rgb(136, 136, 136);

fn assistant() -> Row {
    white("⏺ x")
}

/// The rows after the answer are chrome with this rule name and no block is added.
fn assert_chrome(rule: &str, rows: &[Row]) {
    let mut all = vec![assistant()];
    all.extend_from_slice(rows);
    let parsed = parse_accounted(&all).unwrap();
    assert_eq!(parsed.blocks.len(), 1, "{rows:?}");
    for account in &parsed.rows[1..] {
        assert!(
            matches!(account, RowAccount::Chrome(r) if *r == rule),
            "{rows:?} {account:?}"
        );
    }
}

/// The row is not chrome: it stays in a block, as unknown or as text.
fn assert_not_chrome(row: Row) {
    let parsed = parse_accounted(&[row.clone(), plain("")]).unwrap();
    assert!(!parsed.blocks.is_empty(), "{row:?} was dropped");
    assert!(!matches!(parsed.rows[0], RowAccount::Chrome(_)), "{row:?}");
}

#[test]
fn spinner_row_is_chrome_in_any_colour() {
    let texts = [
        "✻ Newspapering… (2m 5s · ↓ 3.2k tokens)",
        "✽ Pollinating… (4s · ↓ 14 tokens · thinking)",
        "· Inferring…",
        "✢ Fermenting… (0s)",
        "✶ Churning… (4s · thinking with high effort)",
        "✳ Imagining… (1m 2s · ↓ 3 tokens · thought for 2s)",
        "✻ Compacting conversation… (4s · ↑ 1.2k tokens)",
        "✻ Coalescing… (running Stop hooks… 1/2 · 2s · ↓ 14 tokens)",
        "✽ Pondering… (3s · deep in thought with high effort)",
    ];
    for fg in [
        ORANGE,
        Color::Rgb(171, 43, 63),
        YELLOW,
        Color::Rgb(147, 165, 255),
    ] {
        for text in texts {
            assert_chrome("spinner", &[dot(text, fg)]);
        }
    }
}

#[test]
fn spinner_look_alikes_stay_unknown() {
    for text in [
        "✻ Two words… (4s)",
        "✻ Newspapering…(4s)",
        "✻ Newspapering… (4s · an invented phase)",
        "✻ Newspapering… (4s · ↓ lots tokens)",
        "* Newspapering… (4s)",
        "✻ Newspapering (4s)",
        "I am Newspapering… (4s)",
    ] {
        assert_not_chrome(dot(text, ORANGE));
    }
}

#[test]
fn timing_row_is_chrome_and_prose_stays_text() {
    for text in [
        "✻ Cogitated for 12s · done 2:31 PM",
        "✻ Baked for 1m 20s · done Friday 10:20 PM",
        "✻ Crunched for 1h 2m 3s · done 9:05 AM · 2 shells still running",
        "✻ Brewed for 5s · done 11:00 AM · 1 shell still running",
        "✻ Sautéed for 5s · done 11:00 AM",
    ] {
        assert_chrome("timing", &[dot(text, GREY)]);
    }
    let rows = [white("⏺ x"), plain("  I cogitated for 12s")];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks[0].text, "x\nI cogitated for 12s");
}

#[test]
fn timing_look_alikes_stay_unknown() {
    assert_not_chrome(white("✻ Cogitated for 12s · done 2:31 PM"));
    for text in [
        "✻ Cogitated for 12s",
        "✻ Cogitated for 12s · done 2:31 PM and more",
        "Cogitated for 12s · done 2:31 PM",
        "✻ Cogitating for 12s · done 2:31 PM",
        "✻ Cogitated for 12 · done 2:31 PM",
    ] {
        assert_not_chrome(dot(text, GREY));
    }
}

#[test]
fn status_row_is_chrome() {
    for (fg, text) in [
        (YELLOW, "  ⏵⏵ auto mode on (shift+tab to cycle)"),
        (
            PURPLE,
            "  ⏵⏵ accept edits on (shift+tab to cycle) · esc to interrupt",
        ),
        (
            YELLOW,
            "  ⏵⏵ auto mode on (shift+tab to cycle) · ← for agents",
        ),
        (YELLOW, "  ⏵⏵ auto mode on · 2 shells · ← 1 agent"),
    ] {
        assert_chrome("status", &[dot(text, fg)]);
    }
}

#[test]
fn status_look_alikes_stay_text() {
    assert_not_chrome(dot(
        "  ⏵⏵ auto mode on (shift+tab to cycle)",
        Color::Rgb(255, 255, 255),
    ));
    for text in [
        "  ⏵⏵ auto mode on (shift+tab to cycle) and more",
        "  ⏵⏵ auto mode",
        "⏵⏵ auto mode on",
    ] {
        assert_not_chrome(dot(text, YELLOW));
    }
}

#[test]
fn side_hint_row_is_chrome() {
    let pad = |n: usize, text: &str| format!("{}{text}", " ".repeat(n));
    for text in [
        pad(121, "● high · /effort"),
        pad(125, "◐ medium · /effort"),
        pad(98, "0% until auto-compact · /model opus[1m]"),
    ] {
        assert_chrome("side-hint", &[dot(&text, GREY)]);
    }
}

#[test]
fn side_hint_look_alikes_stay_text() {
    let pad = |n: usize, text: &str| format!("{}{text}", " ".repeat(n));
    assert_not_chrome(dot(
        &pad(125, "◐ medium · /effort"),
        Color::Rgb(255, 255, 255),
    ));
    assert_not_chrome(dot(&pad(10, "◐ medium · /effort"), GREY));
    assert_not_chrome(dot(&pad(125, "◐ medium · /effort and more"), GREY));
    assert_not_chrome(dot(&pad(120, "Use opt+t to toggle thinking"), GREY));
}

fn banner() -> [Row; 3] {
    [
        dot("▗ ▗   ▖ ▖  Claude Code v2.1.322", ORANGE),
        dot(
            &format!(
                "{}z-ai/glm-5.3 with high effort · Claude Team",
                " ".repeat(11)
            ),
            GREY,
        ),
        dot(" ▘▘   ▝▝   ~/git/demo", ORANGE),
    ]
}

#[test]
fn banner_is_chrome_only_as_three_rows() {
    assert_chrome("banner", &banner());
    let [one, two, three] = banner();
    for rows in [
        vec![one.clone()],
        vec![one.clone(), three.clone()],
        vec![two.clone(), three.clone()],
    ] {
        let parsed = parse_accounted(&rows).unwrap();
        assert!(
            parsed
                .rows
                .iter()
                .all(|a| !matches!(a, RowAccount::Chrome("banner"))),
            "{rows:?}"
        );
    }
    let wrong_colour = [dot(&one.text, GREY), two, three];
    let parsed = parse_accounted(&wrong_colour).unwrap();
    assert!(parsed
        .rows
        .iter()
        .all(|a| !matches!(a, RowAccount::Chrome("banner"))));
}

#[test]
fn warning_notice_with_its_continuation_rows_is_chrome() {
    let notice = [
        dot("⚠ Model \"x\" isn't recognized · context assumed", YELLOW),
        dot("  https://code.claude.com/docs/en/model-config", GREY),
        dot("  ⎿  SessionStart:startup hook error", GREY),
        dot(
            "  ⎿  Hook output looks like a JSON object but is not valid",
            GREY,
        ),
        dot("     encoder (jq, ConvertTo-Json) rather than string", GREY),
    ];
    assert_chrome("warning-notice", &notice);
    assert_chrome(
        "warning-notice",
        &[dot(
            "  ⚠ Usage limit reached · limit resets 3:00am",
            Color::Rgb(255, 255, 255),
        )],
    );
}

#[test]
fn warning_notice_look_alikes_and_later_rows_stay_visible() {
    assert_not_chrome(dot("⚠ Model x", Color::Rgb(255, 255, 255)));
    assert_not_chrome(dot("Warning: Model x", YELLOW));
    let rows = [
        dot("⚠ Model x isn't recognized", YELLOW),
        dot("  ⎿  hook error", GREY),
        plain(""),
        dot("  something else after the blank row", GREY),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks.len(), 1);
    assert_eq!(parsed.blocks[0].kind, BlockKind::Unknown);
}

#[test]
fn a_prompt_with_the_send_hint_under_it_is_marked_queued() {
    let rows = [
        user("❯ thats what im saying"),
        dot("  ctrl+x ctrl+s to send now", GREY),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks.len(), 1);
    assert_eq!(parsed.blocks[0].repeat, Some(Repeat::Queued));
    assert_eq!(parsed.blocks[0].text, "thats what im saying");
    assert_eq!(parsed.rows[1], RowAccount::Chrome("send-hint"));
}

#[test]
fn a_wrapped_queued_message_is_one_marked_block() {
    let rows = [
        user("❯ after that lands I want to add a sync"),
        user("  mechanism"),
        dot("  ctrl+x ctrl+s to send now", GREY),
        plain(""),
        assistant(),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks.len(), 2);
    assert_eq!(parsed.blocks[0].repeat, Some(Repeat::Queued));
    assert_eq!(parsed.blocks[1].repeat, None);
}

#[test]
fn send_hint_look_alikes_leave_the_prompt_a_prompt() {
    let near = [user("❯ q"), dot("  ctrl+x ctrl+s to send now please", GREY)];
    assert_eq!(
        parse_accounted(&near).unwrap().blocks[0].text,
        "q\nctrl+x ctrl+s to send now please"
    );
    let other = [
        user("❯ q"),
        dot("  ctrl+x ctrl+s to send now", Color::Rgb(255, 255, 255)),
    ];
    assert_eq!(
        parse_accounted(&other).unwrap().blocks[0].text,
        "q\nctrl+x ctrl+s to send now"
    );
}

#[test]
fn thought_row_is_chrome_after_a_blank_row() {
    let rows = [assistant(), plain(""), dot("  Thought for 2s", GREY)];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.rows[2], RowAccount::Chrome("thought"));
    for near in ["  Thought for 2s about it", "  Thought for a while"] {
        let rows = [assistant(), plain(""), dot(near, GREY)];
        let parsed = parse_accounted(&rows).unwrap();
        assert_eq!(
            parsed.blocks.last().unwrap().kind,
            BlockKind::Unknown,
            "{near}"
        );
    }
    let no_blank = [assistant(), dot("  Thought for 2s", GREY)];
    assert_eq!(
        parse_accounted(&no_blank).unwrap().blocks[0].text,
        "x\nThought for 2s"
    );
}

#[test]
fn ran_and_listed_rows_are_tool_groups() {
    for text in [
        "  Ran 1 shell command",
        "  Ran 2 shell commands",
        "  Listed 1 directory",
        "  Listed 3 directories",
    ] {
        let rows = [assistant(), plain(""), dot(text, GREY)];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Done), "{text}");
        assert!(blocks[1].collapsed);
    }
    for near in [
        "  Ran quickly",
        "  Listed 1 file",
        "  Ran 2 shell commands too",
    ] {
        let rows = [assistant(), plain(""), dot(near, GREY)];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks[1].kind, BlockKind::Unknown, "{near}");
    }
}

#[test]
fn nbsp_row_is_a_continuation() {
    let green = Color::Rgb(78, 186, 101);
    let rows = [
        dot("⏺ Edit(a)", green),
        plain("  ⎿  Updated a"),
        plain("\u{a0}Added 3 lines"),
    ];
    let blocks = parse_accounted(&rows).unwrap().blocks;
    assert_eq!(blocks.len(), 1);
    assert!(blocks[0].text.ends_with("Added 3 lines"));
}

#[test]
fn prompt_continuation_joins_the_user_block_but_code_rows_do_not() {
    let on_bg = |text: &str| Row::new(text, style(Color::Rgb(255, 255, 255), BG));
    let rows = [
        user("❯ a long prompt that wraps"),
        on_bg("  and goes on"),
        plain("  and a plain row"),
        dot("     3  const code = 1;", Color::Rgb(248, 248, 242)),
        dot("      4  more code", Color::Rgb(248, 248, 242)),
    ];
    let blocks = parse_accounted(&rows).unwrap().blocks;
    // Decision 25: rows of another text under the prompt (diff and code rows, a stale tail) end
    // it. 13 variants of one prompt glued to diff rows were counted as turns before.
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::User);
    assert!(blocks[0].text.contains("and goes on") && blocks[0].text.contains("and a plain row"));
    assert!(!blocks[0].text.contains("const code"));
    assert_eq!(blocks[1].kind, BlockKind::Unknown);
}

#[test]
fn titled_footer_rule_closes_the_footer() {
    let titled = dot(&format!("{} my session ─", "─".repeat(30)), RULE_GREY);
    let rule = plain(&"─".repeat(40));
    let rows = [
        user("❯ hi"),
        white("⏺ hello"),
        titled.clone(),
        plain("❯ draft"),
        rule.clone(),
    ];
    let page = parse_page_accounted(&rows).unwrap().unwrap();
    assert_eq!(page.blocks.len(), 2);
    let white_title = dot(&titled.text, Color::Rgb(255, 255, 255));
    assert!(
        parse_page_accounted(&[white("⏺ x"), white_title, plain("❯ d"), rule])
            .unwrap()
            .is_none()
    );
}

#[test]
fn thinking_summary_block_is_a_thinking_block_without_its_tail() {
    let rows = [
        white("⏺ checking the rules,"),
        dot("  then going on. ·\u{a0}summary", GREY),
        plain(""),
        white("⏺ the answer"),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.rows[0], RowAccount::InBlock(0));
    assert_eq!(parsed.rows[1], RowAccount::InBlock(0));
    assert_eq!(parsed.blocks.len(), 2);
    assert_eq!(parsed.blocks[0].kind, BlockKind::Thinking);
    assert_eq!(parsed.blocks[0].text, "checking the rules,\nthen going on.");
    assert_eq!(parsed.blocks[1].text, "the answer");
}

#[test]
fn thinking_summary_tail_may_wrap_onto_its_own_row() {
    let rows = [
        white("⏺ checking the rules"),
        plain("  between the two."),
        dot("  ·\u{a0}summary", GREY),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks.len(), 1);
    assert_eq!(parsed.blocks[0].kind, BlockKind::Thinking);
    assert_eq!(parsed.rows[2], RowAccount::Chrome("thinking-summary"));
}

#[test]
fn thinking_summary_needs_the_exact_ending() {
    for text in ["⏺ x · summary", "⏺ x ·\u{a0}summary of it", "⏺ x summary"] {
        let parsed = parse_accounted(&[white(text)]).unwrap();
        assert_eq!(parsed.blocks.len(), 1, "{text}");
        assert_eq!(parsed.blocks[0].kind, BlockKind::Assistant, "{text}");
    }
    let rows = [white("⏺ x ·\u{a0}summary"), plain("  more text")];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks[0].kind, BlockKind::Assistant);
}

#[test]
fn a_notification_row_wraps_to_column_0() {
    let green = Color::Rgb(78, 186, 101);
    for head in [
        "⏺ Background command \"Build it\"",
        "⏺ Agent \"Review it\" finished ·",
    ] {
        let rows = [dot(head, green), plain("completed (exit code 0)")];
        let parsed = parse_accounted(&rows).unwrap();
        assert_eq!(parsed.blocks.len(), 1, "{head}");
        assert_eq!(parsed.rows[1], RowAccount::InBlock(0), "{head}");
    }
}

#[test]
fn only_a_notification_continues_at_column_0() {
    let green = Color::Rgb(78, 186, 101);
    let other = [dot("⏺ Bash(ls)", green), plain("completed")];
    assert_eq!(parse_accounted(&other).unwrap().blocks.len(), 2);
    let blank = [
        dot("⏺ Background command \"Build it\"", green),
        plain(""),
        plain("completed"),
    ];
    assert_eq!(parse_accounted(&blank).unwrap().blocks.len(), 2);
}

#[test]
fn a_group_row_in_the_256_colour_palette_and_with_both_counts_is_a_tool_group() {
    let grey256 = Color::Indexed(246);
    for text in [
        "  Listed 2 directories, ran 1 shell command",
        "  Ran 1 shell command",
        "  Listed 1 directory, ran 2 shell commands",
    ] {
        let rows = [user("❯ q"), plain(""), dot(text, grey256)];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks.len(), 2, "{text}");
        assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Done), "{text}");
        assert_eq!(
            blocks[0].text, "q",
            "the prompt does not take the group row"
        );
    }
    let near = [
        user("❯ q"),
        plain(""),
        dot("  Listed 2 directories, ran quickly", grey256),
    ];
    assert_eq!(
        parse_accounted(&near).unwrap().blocks[1].kind,
        BlockKind::Unknown
    );
}

#[test]
fn the_resuming_spinner_is_drawn_indented_under_the_picker() {
    let account = |text: &str| {
        parse_accounted(&[assistant(), plain(""), plain(text)])
            .unwrap()
            .rows[2]
    };
    for text in [
        "· Resuming conversation…",
        "  ·  Resuming conversation…",
        "   ✢  Resuming conversation…",
    ] {
        assert_eq!(account(text), RowAccount::Chrome("spinner"), "{text}");
    }
    for text in [
        "· Resuming conversation… done",
        "· Resuming conversations…",
        "It says · Resuming conversation…",
    ] {
        assert_ne!(account(text), RowAccount::Chrome("spinner"), "{text}");
    }
}

#[test]
fn status_and_side_hint_rows_in_the_256_colour_palette_are_chrome() {
    // Live recordings of Claude Code 2.1.322 in tmux: yellow is 220, grey is 246.
    let status = dot(
        "  ⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt",
        Color::Indexed(220),
    );
    assert_chrome("status", &[status]);
    let hint = format!("{}◐ medium · /effort", " ".repeat(98));
    assert_chrome("side-hint", &[dot(&hint, Color::Indexed(246))]);
}

#[test]
fn read_search_and_list_clauses_make_a_tool_group() {
    // Shapes measured on the archive and on a live cast of 2.1.322, grey, after a blank row.
    for text in [
        "  Read 1 file (ctrl+o to expand)",
        "  Read 3 files (ctrl+o to expand)",
        "  Read 1 file",
        "  Searched for 1 pattern (ctrl+o to expand)",
        "  Searched for 2 patterns, read 1 file (ctrl+o to expand)",
        "  Searched for 2 patterns, read 3 files, listed 1 directory (ctrl+o to expand)",
        "  Read 1 file, listed 2 directories (ctrl+o to expand)",
        "  Listed 1 directory (ctrl+o to expand)",
        "  Ran 2 shell commands",
    ] {
        for fg in [GREY, Color::Indexed(246)] {
            let rows = [assistant(), plain(""), dot(text, fg)];
            let blocks = parse_accounted(&rows).unwrap().blocks;
            assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Done), "{text}");
            assert!(blocks[1].collapsed, "{text}");
        }
    }
    for near in [
        "  Read quickly",
        "  Read 1 file too",
        "  Searched for patterns",
        "  Read 1 file, ran quickly",
        "  Read 1 files and more (ctrl+o to expand)",
    ] {
        let rows = [assistant(), plain(""), dot(near, GREY)];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks[1].kind, BlockKind::Unknown, "{near}");
    }
}

#[test]
fn tmux_hint_rows_are_chrome_at_any_indent() {
    let grey = Color::Indexed(246);
    for text in [
        format!("{}tmux detected · scroll with PgUp/PgDn · or add 'set -g mouse on' to ~/.tmux.conf for wheel scroll", " ".repeat(21)),
        format!("{}tmux focus-events off · add 'set -g focus-events on' to ~/.tmux.conf and reattach for focus tracking", " ".repeat(18)),
    ] {
        assert_chrome("side-hint", &[dot(&text, grey)]);
        let longer = format!("{text} and more");
        let rows = [assistant(), dot(&longer, grey)];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert!(blocks[0].text.contains("and more"), "a look-alike row is not chrome");
    }
}

#[test]
fn a_spinner_row_with_thinking_text_is_no_assistant_block() {
    // `⏺` white is one frame of the spinner animation (measured on a live recording of Nov 2026).
    for (marker, fg) in [
        ("⏺", Color::Rgb(255, 255, 255)),
        ("✢", Color::Rgb(215, 119, 87)),
        ("✶", Color::Rgb(215, 119, 87)),
    ] {
        let text = format!("{marker} Pontificating… pattern delete, risky, pair review follows.");
        let rows = [assistant(), plain(""), dot(&text, fg)];
        let parsed = parse_accounted(&rows).unwrap();
        assert_eq!(parsed.rows[2], RowAccount::Chrome("spinner"), "{text}");
    }
    // Text of an answer is not a spinner: no verb in -ing, or no capital.
    for text in ["⏺ Okay… let me look at it.", "⏺ the build… is done now"] {
        let rows = [assistant(), plain(""), dot(text, Color::Rgb(255, 255, 255))];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks.last().unwrap().kind, BlockKind::Assistant, "{text}");
    }
}

fn page_with_box(above: &[Row], box_text: &str) -> Vec<Row> {
    let rule = plain(&"─".repeat(20));
    let mut rows = above.to_vec();
    rows.extend([rule.clone(), plain(box_text), rule]);
    rows
}

#[test]
fn the_queue_box_marks_the_last_prompt_above_it_queued() {
    let above = [
        user("❯ asked"),
        plain(""),
        assistant(),
        plain(""),
        user("❯ queued one"),
        user("  and its wrap"),
    ];
    let rows = page_with_box(&above, "❯ Press up to edit queued messages");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    assert_eq!(marks, vec![None, None, Some(Repeat::Inferred)]);
}

#[test]
fn a_submitted_prompt_without_an_answer_is_not_marked_under_the_queue_box() {
    let above = [
        assistant(),
        plain(""),
        user("❯ asked"),
        plain(""),
        user("❯ queued"),
    ];
    let rows = page_with_box(&above, "❯ Press up to edit queued messages");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    assert_eq!(marks, vec![None, None, Some(Repeat::Inferred)]);
}

#[test]
fn other_box_text_leaves_the_trailing_prompt_a_prompt() {
    let above = [assistant(), plain(""), user("❯ asked")];
    for text in ["❯ Press up to edit", "❯ draft", "❯"] {
        let rows = page_with_box(&above, text);
        let parsed = parse_page_accounted(&rows).unwrap().unwrap();
        assert!(parsed.blocks.iter().all(|b| b.repeat.is_none()), "{text}");
    }
}

const PROMPT_GREY: Color = Color::Rgb(153, 153, 153);

/// A prompt row on the prompt background in the given foreground.
fn prompt_in(text: &str, fg: Color) -> Row {
    Row::new(text, style(fg, BG))
}

fn page_of(rows: &[Row]) -> Vec<Row> {
    page_with_box(rows, "❯")
}

#[test]
fn the_sticky_prompt_row_at_the_top_of_a_page_is_a_marked_block() {
    // Measured 2026-12-04: a page shows the prompt of the answer it is scrolled in on its first
    // row, white (Dec) or `Rgb(80,80,80)` (Nov) on the prompt background, never anywhere else.
    for fg in [Color::Rgb(255, 255, 255), Color::Rgb(80, 80, 80)] {
        let rows = page_of(&[
            prompt_in("❯ i mean it should have auto-synced…", fg),
            plain("  recording finishes and gets gzipped"),
            plain("  is left behind:"),
        ]);
        let parsed = parse_page_accounted(&rows).unwrap().unwrap();
        let kinds: Vec<BlockKind> = parsed.blocks.iter().map(|b| b.kind).collect();
        assert_eq!(kinds, vec![BlockKind::User, BlockKind::Cut], "{fg:?}");
        assert_eq!(parsed.blocks[0].repeat, Some(Repeat::Sticky), "{fg:?}");
        assert_eq!(
            parsed.blocks[1].text,
            "recording finishes and gets gzipped\nis left behind:"
        );
    }
}

#[test]
fn sticky_look_alikes_stay_prompts() {
    let white = Color::Rgb(255, 255, 255);
    let cases = [
        (
            "the usual prompt grey at the top",
            vec![prompt_in("❯ a", PROMPT_GREY)],
        ),
        (
            "the sticky style below the first row",
            vec![plain("x"), prompt_in("❯ a", white)],
        ),
        ("white on the default background", vec![dot("❯ a", white)]),
    ];
    for (title, above) in cases {
        let parsed = parse_page_accounted(&page_of(&above)).unwrap().unwrap();
        assert!(parsed.blocks.iter().all(|b| b.repeat.is_none()), "{title}");
    }
    // Inline rows have no page: a prompt in this style is a prompt.
    let inline = [prompt_in("❯ a", Color::Rgb(80, 80, 80))];
    assert_eq!(
        parse_accounted(&inline).unwrap().blocks[0].kind,
        BlockKind::User
    );
}

#[test]
fn the_send_hint_on_the_prompt_background_is_the_hint_too() {
    // Measured 2026-12-04 on two archive recordings (267.7 s and 4399.1 s): the hint row is drawn
    // on bg 55.
    let rows = [
        user("❯ what was small logs ?"),
        Row::new("  ctrl+x ctrl+s to send now", style(GREY, BG)),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.blocks[0].text, "what was small logs ?");
    assert_eq!(parsed.blocks[0].repeat, Some(Repeat::Queued));
    assert_eq!(parsed.rows[1], RowAccount::Chrome("send-hint"));
}

#[test]
fn ctrl_b_hint_row_is_chrome() {
    let mut rows = running_bash();
    rows.push(dot("     (ctrl+b to run in background)", GREY));
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.rows[2], RowAccount::Chrome("ctrl-b-hint"));
    assert_eq!(parsed.blocks.len(), 1);
    assert_eq!(
        parsed.blocks[0].text,
        "Checking the build\n⎿  $ cargo test --lib (3s)"
    );
}

#[test]
fn ctrl_b_text_inside_command_stays() {
    // Not the whole row, another colour, another indent, or not under a running tool.
    let near = [
        "     cargo test (ctrl+b to run in background)",
        "     (ctrl+b to run in background) now",
        "     (ctrl+b to run in the background)",
    ];
    for text in near {
        let mut rows = running_bash();
        rows.push(dot(text, GREY));
        let parsed = parse_accounted(&rows).unwrap();
        assert!(!matches!(parsed.rows[2], RowAccount::Chrome(_)), "{text}");
    }
    let mut rows = running_bash();
    rows.push(dot(
        "     (ctrl+b to run in background)",
        Color::Rgb(255, 255, 255),
    ));
    assert!(!matches!(
        parse_accounted(&rows).unwrap().rows[2],
        RowAccount::Chrome(_)
    ));
    let mut rows = running_bash();
    rows.push(dot("  (ctrl+b to run in background)", GREY));
    assert!(!matches!(
        parse_accounted(&rows).unwrap().rows[2],
        RowAccount::Chrome(_)
    ));
    let after_answer = [assistant(), dot("     (ctrl+b to run in background)", GREY)];
    assert!(!matches!(
        parse_accounted(&after_answer).unwrap().rows[1],
        RowAccount::Chrome(_)
    ));
}

#[test]
fn a_running_label_names_the_form_that_replaces_it() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let key = |t: &str| Claude.call_key(t).into_iter().next();
    assert_eq!(
        key("Running 3 shell commands · 4s…").as_deref(),
        Some("Ran 3 shell command")
    );
    assert_eq!(
        key("Running 1 shell command…").as_deref(),
        Some("Ran 1 shell command")
    );
    assert_eq!(
        key("Calling toolhub 2 times · 3s…").as_deref(),
        Some("Called toolhub 2 times")
    );
    assert_eq!(key("Reading 1 file…").as_deref(), Some("Read 1 file"));
    assert_eq!(
        key("Searching for 1 pattern… (ctrl+o to expand)").as_deref(),
        Some("Searched for 1 pattern")
    );
    assert_eq!(key("✢ Pondering… (3s · ↓ 10 tokens)"), None);
    assert_eq!(key("Plain text"), None);
}

#[test]
fn a_running_tool_with_the_interrupt_line_inside_is_not_running_any_more() {
    // Claude Code keeps the grey dot, the user interrupted the call and nothing else follows.
    let rows = [
        dot("⏺ User answered Claude's questions:", GREY),
        plain("  ⎿  · Upload this way anyway? → I'll use the form"),
        plain("  ⎿ \u{a0}Interrupted · What should Claude do instead?"),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(
        parsed.blocks[0].kind,
        BlockKind::Tool(ToolState::Done),
        "{:?}",
        parsed.blocks
    );
    // Without the line it stays running.
    let running = parse_accounted(&rows[..2]).unwrap();
    assert_eq!(running.blocks[0].kind, BlockKind::Tool(ToolState::Running));
}

#[test]
fn a_running_shell_row_may_be_finished_as_its_command_or_folded_into_a_group_row() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let keys =
        Claude.call_key("Finding the config entries\n⎿ $ lsof -iTCP:18787 -sTCP:LISTEN -n -P");
    assert_eq!(
        keys,
        vec![
            "lsof -iTCP:18787 -sTCP:LISTEN -n -P".to_string(),
            "shell command".to_string()
        ]
    );
    // The drawn row has two spaces or a no-break space after the corner.
    for text in [
        "  Finding the config entries\n  ⎿  $ lsof -iTCP:18787 -sTCP:LISTEN -n -P",
        "Finding the config entries\n⎿\u{a0}$ lsof -iTCP:18787 -sTCP:LISTEN -n -P",
    ] {
        assert_eq!(Claude.call_key(text), keys, "{text:?}");
    }
    assert!(Claude.call_key("Plain text").is_empty());
}

fn failed_agent() -> Vec<Row> {
    vec![
        dot("⏺ Agent \"Fix it\" failed: Agent terminated early", GREY),
        plain("  ⎿  You've hit your individual spend limit · run /usage-credits to ask your admin"),
        plain("     (Europe/Berlin)"),
    ]
}

#[test]
fn usage_credits_hint_under_spend_limit_is_chrome() {
    let mut rows = failed_agent();
    rows.push(dot(
        "     /usage-credits to request more usage from your admin.",
        GREY,
    ));
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.rows[3], RowAccount::Chrome("usage-credits-hint"));
    assert!(
        !parsed.blocks[0].text.contains("request more usage"),
        "{:?}",
        parsed.blocks
    );
}

#[test]
fn usage_credits_text_elsewhere_stays() {
    let hint = "     /usage-credits to request more usage from your admin.";
    // Not under the spend limit row.
    let rows = [
        dot("⏺ Agent \"Fix it\" failed: boom", GREY),
        plain("  ⎿  Something else went wrong"),
        dot(hint, GREY),
    ];
    assert!(!matches!(
        parse_accounted(&rows).unwrap().rows[2],
        RowAccount::Chrome(_)
    ));
    // Another colour, another indent, more words.
    for row in [
        dot(hint, Color::Rgb(255, 255, 255)),
        dot(
            "  /usage-credits to request more usage from your admin.",
            GREY,
        ),
        dot(
            "     /usage-credits to request more usage from your admin. Thanks",
            GREY,
        ),
    ] {
        let mut rows = failed_agent();
        rows.push(row);
        assert!(!matches!(
            parse_accounted(&rows).unwrap().rows[3],
            RowAccount::Chrome(_)
        ));
    }
}

const RED: Color = Color::Rgb(255, 107, 128);
const ORG: &str = "Your organization may apply global configuration to Claude Code. These settings are centrally managed by your IT administrator.";
const HOOK_NOTE: &str = "  ⎿  UserPromptSubmit hook [Tracking ponytail mode...] timed out after 5s — output discarded. Raise the hook's \"timeout\" to allow more time.";

fn rule_of(rows: &[Row], at: usize) -> Option<&'static str> {
    match parse_accounted(rows).unwrap().rows[at] {
        RowAccount::Chrome(r) => Some(r),
        _ => None,
    }
}

#[test]
fn task_still_running_row_is_chrome() {
    let rows = [dot(
        "⏺ Task \"Restart the mock provider\" still running in background",
        GREY,
    )];
    assert_eq!(rule_of(&rows, 0), Some("task-still-running"));
}

#[test]
fn real_task_tool_turn_stays() {
    for text in [
        "⏺ Task(Restart the mock provider)",
        "⏺ Task \"Restart the mock provider\" still running",
        "⏺ Task \"Restart it\" still running in background now",
    ] {
        assert_eq!(rule_of(&[dot(text, GREY)], 0), None, "{text}");
    }
    assert_eq!(
        rule_of(
            &[dot(
                "⏺ Task \"x\" still running in background",
                Color::Rgb(78, 186, 101)
            )],
            0
        ),
        None
    );
}

#[test]
fn agent_finished_row_stays() {
    for text in [
        "⏺ Agent \"Review it\" finished · 3m 19s",
        "⏺ Agent \"Review it\" still running in background",
    ] {
        assert_eq!(rule_of(&[dot(text, GREY)], 0), None, "{text}");
    }
}

#[test]
fn agents_stopped_red_row_is_chrome() {
    assert_eq!(
        rule_of(&[dot("⏺ All background agents stopped", RED)], 0),
        Some("agents-stopped")
    );
}

#[test]
fn red_failed_tool_with_other_text_stays() {
    for text in [
        "⏺ Bash(ls)",
        "⏺ All background agents stopped now",
        "⏺ All background agents",
    ] {
        let rows = [dot(text, RED)];
        assert_eq!(rule_of(&rows, 0), None, "{text}");
        assert_eq!(
            parse_accounted(&rows).unwrap().blocks[0].kind,
            BlockKind::Tool(ToolState::Failed)
        );
    }
    // The same words in another colour are no notice.
    assert_eq!(
        rule_of(&[dot("⏺ All background agents stopped", GREY)], 0),
        None
    );
}

#[test]
fn org_config_notice_is_chrome_whole_cut_or_wrapped() {
    assert_eq!(
        rule_of(&[dot(&format!("⏺ {ORG}"), GREY)], 0),
        Some("org-config")
    );
    let cut = format!("⏺ {}…", &ORG[..60]);
    assert_eq!(rule_of(&[dot(&cut, GREY)], 0), Some("org-config"));
    let rows = [
        dot(&format!("⏺ {}", &ORG[..70]), GREY),
        plain(&format!("  {}", &ORG[71..])),
    ];
    assert_eq!(rule_of(&rows, 0), Some("org-config"));
    assert_eq!(rule_of(&rows, 1), Some("org-config"));
}

#[test]
fn org_config_cut_mid_word_without_ellipsis_stays_unknown() {
    let rows = [dot(&format!("⏺ {}", &ORG[..60]), GREY)];
    assert_eq!(rule_of(&rows, 0), None);
    let other = [dot("⏺ Your organization may apply a different rule", GREY)];
    assert_eq!(rule_of(&other, 0), None);
}

#[test]
fn hook_timeout_note_under_a_background_command_is_chrome() {
    let rows = [
        dot(
            "⏺ Background command \"Confirm it\" completed (exit code 0)",
            Color::Rgb(78, 186, 101),
        ),
        plain(HOOK_NOTE),
    ];
    assert_eq!(rule_of(&rows, 1), Some("hook-timeout-note"));
    assert_eq!(rule_of(&rows, 0), None, "the head stays a notification");
}

#[test]
fn hook_timeout_text_elsewhere_stays() {
    let green = Color::Rgb(78, 186, 101);
    // Under another tool row, or with other words.
    let rows = [dot("⏺ Bash(ls)", green), plain(HOOK_NOTE)];
    assert_eq!(rule_of(&rows, 1), None);
    let changed = HOOK_NOTE.replace("timed out after 5s", "failed after 5s");
    let rows = [
        dot(
            "⏺ Background command \"Confirm it\" completed (exit code 0)",
            green,
        ),
        plain(&changed),
    ];
    assert_eq!(rule_of(&rows, 1), None);
}

#[test]
fn org_config_cut_shorter_than_the_measured_shortest_cut_stays() {
    // The shortest cut in the archive is `Your organization may apply…` (27 characters shown).
    assert_eq!(
        rule_of(&[dot("⏺ Your organization may apply…", GREY)], 0),
        Some("org-config")
    );
    for text in ["⏺ Y…", "⏺ Your organization…", "⏺ Your organization may…"] {
        assert_eq!(rule_of(&[dot(text, GREY)], 0), None, "{text}");
    }
}

#[test]
fn a_dotless_running_group_row_after_a_blank_row_is_a_running_tool_block() {
    // The dot blinked off in the first frame the row was drawn, nothing before it to restore from.
    for label in ["Running 1 shell command…", "Running 2 shell commands · 3s…"] {
        let rows = [
            assistant(),
            plain(""),
            plain(&format!("  {label}")),
            plain("  ⎿  $ ls"),
        ];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[0].kind, BlockKind::Assistant);
        assert_eq!(blocks[1].kind, BlockKind::Tool(ToolState::Running));
        assert_eq!(blocks[1].text, format!("{label}\n⎿  $ ls"));
    }
}

#[test]
fn text_that_only_looks_like_a_running_group_row_stays_in_the_answer() {
    for row in [
        "  Running 1 shell command… and then I read the result",
        "  Running 1 shell command",
        "  I am Running 1 shell command…",
        "  Running 0 shell commands…",
        "    Running 1 shell command…",
    ] {
        let rows = [assistant(), plain(""), plain(row)];
        assert_eq!(parse_accounted(&rows).unwrap().blocks.len(), 1, "{row}");
    }
    // No blank row before it: a line of the answer.
    let rows = [assistant(), plain("  Running 1 shell command…")];
    assert_eq!(parse_accounted(&rows).unwrap().blocks.len(), 1);
}

#[test]
fn an_answer_that_narrates_a_running_group_text_stays_an_answer_without_a_result_row() {
    // Only a result row under it proves the group row, the answer goes on at indent 2 after it.
    let rows = [
        assistant(),
        plain(""),
        plain("  Running 1 shell command…"),
        plain("  and the rest of this answer goes on here"),
    ];
    let blocks = parse_accounted(&rows).unwrap().blocks;
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Assistant);
    assert!(blocks[0]
        .text
        .ends_with("and the rest of this answer goes on here"));
    // Alone at the end of the page it is an answer row as well.
    let rows = [assistant(), plain(""), plain("  Running 1 shell command…")];
    let blocks = parse_accounted(&rows).unwrap().blocks;
    assert_eq!((blocks.len(), blocks[0].kind), (1, BlockKind::Assistant));
}

#[test]
fn a_signed_count_is_no_running_group_row() {
    for row in [
        "  Running +1 shell command…",
        "  Running 1_0 shell commands…",
    ] {
        let rows = [assistant(), plain(""), plain(row), plain("  ⎿  $ ls")];
        let blocks = parse_accounted(&rows).unwrap().blocks;
        assert_eq!(blocks[0].kind, BlockKind::Assistant, "{row}");
        assert!(
            blocks
                .iter()
                .all(|b| b.kind != BlockKind::Tool(ToolState::Running)),
            "{row}: {blocks:?}"
        );
    }
}

fn queue_list_page(above: &[Row], box_text: &str) -> Vec<Row> {
    page_with_box(above, box_text)
}

#[test]
fn prompts_in_the_queue_list_above_the_hinted_one_are_marked_by_position() {
    // Measured on an archive recording at 1333.7 s: two messages typed while a workflow runs,
    // the hint stands only under the last, the queue box shows in the footer.
    let above = [
        assistant(),
        plain(""),
        user("❯ im saying this might need a track"),
        plain(""),
        user("❯ idk"),
        dot("  ctrl+x ctrl+s to send now", GREY),
    ];
    let rows = queue_list_page(&above, "❯ Press up to edit queued messages");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    assert_eq!(
        marks,
        vec![None, Some(Repeat::Inferred), Some(Repeat::Queued)]
    );
}

#[test]
fn a_submitted_prompt_above_a_hinted_one_without_the_queue_box_stays_a_prompt() {
    let above = [
        assistant(),
        plain(""),
        user("❯ submitted"),
        plain(""),
        user("❯ queued"),
        dot("  ctrl+x ctrl+s to send now", GREY),
    ];
    let rows = queue_list_page(&above, "❯");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    assert_eq!(marks, vec![None, None, Some(Repeat::Queued)]);
}

#[test]
fn an_answered_prompt_above_the_one_with_the_send_hint_is_not_marked() {
    let above = [
        user("❯ first"),
        plain(""),
        assistant(),
        plain(""),
        user("❯ second"),
        dot("  ctrl+x ctrl+s to send now", GREY),
    ];
    let rows = queue_list_page(&above, "❯ Press up to edit queued messages");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    assert_eq!(marks, vec![None, None, Some(Repeat::Queued)]);
}

fn running_bash() -> Vec<Row> {
    vec![
        dot("⏺ Checking the build", GREY),
        plain("  ⎿  $ cargo test --lib (3s)"),
    ]
}

#[test]
fn the_input_box_text_is_read_from_the_footer() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let page = |box_text: &str| page_with_box(&[assistant()], box_text);
    assert_eq!(
        Claude.input_text(&page("❯\u{a0}hello there")).as_deref(),
        Some("hello there")
    );
    assert_eq!(Claude.input_text(&page("❯")).as_deref(), Some(""));
    // The placeholder of a queue is no typed text.
    assert_eq!(
        Claude
            .input_text(&page("❯ Press up to edit queued messages"))
            .as_deref(),
        Some("")
    );
    assert_eq!(Claude.input_text(&[assistant()]), None);
}

#[test]
fn the_working_clock_is_read_from_the_spinner_row() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let clock = |text: &str| Claude.turn_clock(&[assistant(), plain(text)]);
    assert_eq!(
        clock("✻ Moonwalking… (running UserPromptSubmit hooks… 0/2 · 0s)"),
        Some(0)
    );
    assert_eq!(clock("✢ Ideating… (4m 23s · ↓ 2.4k tokens)"), Some(263));
    assert_eq!(clock("✳ Cogitating… (39s · ↓ 3.6k tokens)"), Some(39));
    // No bracket, no clock. An answer that mentions a time is no spinner.
    assert_eq!(clock("✻ Moonwalking…"), None);
    assert_eq!(clock("The build took (4m 23s)"), None);
    assert_eq!(
        clock("✻ Crunched for 46m 43s · done Tuesday 10:57 PM"),
        None
    );
}

#[test]
fn a_grey_prompt_under_the_queue_box_keeps_its_position_mark_with_the_colour_proof() {
    use agr::terminal::Color;
    let grey = |text: &str| {
        let g = style(Color::Rgb(153, 153, 153), BG);
        Row::new(text, g).with_after_marker(g)
    };
    let above = [
        user("❯ asked"),
        plain(""),
        assistant(),
        plain(""),
        grey("❯ queued one"),
    ];
    let rows = page_with_box(&above, "❯ Press up to edit queued messages");
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    let marks: Vec<Option<Repeat>> = parsed.blocks.iter().map(|b| b.repeat).collect();
    // `user()` rows have no text style, only the grey one carries the colour proof.
    assert_eq!(marks, vec![None, None, Some(Repeat::GreyInferred)]);
}

#[test]
fn a_sticky_style_prompt_lower_on_an_inline_screen_is_still_a_prompt_block_with_its_text() {
    // Inline rows have no header position: the mark only holds the block back for the ledger,
    // the text and the kind stay, so nothing is suppressed here.
    let rows = [
        assistant(),
        plain(""),
        prompt_in("❯ lower prompt", Color::Rgb(255, 255, 255)),
        plain("  second row"),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    let user = parsed
        .blocks
        .iter()
        .find(|b| b.kind == BlockKind::User)
        .expect("a prompt block");
    assert_eq!(user.text, "lower prompt\nsecond row");
    assert_eq!(user.repeat, Some(Repeat::Sticky));
}

/// The ledger key of a running group label (`Agent::call_key`) and the finished row the check
/// pairs it with must name the same call: the finished row starts with the key.
#[test]
fn the_ledger_key_of_a_running_group_label_starts_the_finished_row() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    let pairs = [
        ("Running 3 shell commands · 4s…", "Ran 3 shell commands"),
        ("Calling toolhub 2 times · 3s…", "Called toolhub 2 times"),
        ("Reading 1 file…", "Read 1 file"),
        ("Searching for 1 pattern…", "Searched for 1 pattern"),
        ("Listing 1 directory…", "Listed 1 directory"),
        (
            "Calling toolhub, running 1 shell command…",
            "Called toolhub, ran 1 shell command",
        ),
        (
            "Searching for 2 patterns, calling X 2 times, running 1 shell command…",
            "Searched for 2 patterns, called X 2 times, ran 1 shell command",
        ),
        (
            "Running 1 shell command, writing 2 memories…",
            "Ran 1 shell command, wrote 2 memories",
        ),
    ];
    for (running, finished) in pairs {
        let key = Claude.call_key(running).into_iter().next();
        let key = key.unwrap_or_else(|| panic!("no key for {running:?}"));
        assert!(
            finished.starts_with(&key),
            "{running:?} gives {key:?}, the finished row is {finished:?}"
        );
    }
    // A clause nobody drew is not turned into a past tense.
    let made_up = Claude.call_key("Calling X, flying 2 kites…");
    assert_eq!(made_up, vec!["Called X, flying 2 kites".to_string()]);
}
