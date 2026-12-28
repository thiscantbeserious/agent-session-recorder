//! Integration tests for the frames that end with one cursor position only (ADR 6.3). While the
//! agents panel has focus the input cursor is hidden, so every frame ends with the single park
//! `ESC[<rows>;1H`. Such a frame is a screen like any other: a call head drawn in it must end up
//! in an output row or a gap, never nowhere.

use crate::helpers::claude_cast::*;
use agr::transcript::convert;
use tempfile::TempDir;

const COLS: usize = 60;
const ROWS: usize = 16;
const GREY: &str = "\x1b[38;2;153;153;153m";

/// A running call head: grey dot, no body yet.
fn running(head: &str) -> String {
    format!("{GREY}⏺{RESET} {head}\r\n")
}

/// A full-screen frame whose bottom rows are the agents panel, parked with one position only.
fn panel_frame(conversation: &[String]) -> String {
    let panel = [
        "─".repeat(COLS),
        "❯ ".to_string(),
        "─".repeat(COLS),
        "  Enter to view · x to stop".to_string(),
        "  ⏺ main".to_string(),
        "❯ ◯ toolhub-planner  Reading the plan".to_string(),
    ];
    let mut out = String::from("\x1b[H");
    for r in 1..=ROWS {
        out.push_str(&format!("\x1b[{r};1H\x1b[2K"));
        let text = if ROWS - r < panel.len() {
            panel[panel.len() - 1 - (ROWS - r)].clone()
        } else {
            conversation.get(r - 1).cloned().unwrap_or_default()
        };
        out.push_str(&text);
    }
    out.push_str(&format!("\x1b[{ROWS};1H"));
    out
}

fn texts(cast: &Cast, name: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    convert(&cast.write(dir.path(), name))
        .unwrap()
        .iter()
        .map(|e| e.text().unwrap_or("").to_string())
        .collect()
}

#[test]
fn a_call_head_drawn_only_while_the_agents_panel_has_focus_is_kept() {
    let mut cast = Cast::new(COLS as u32, ROWS as u32);
    cast.out(0.1, "\x1b[?1049h");
    cast.out(
        0.5,
        frame(COLS, ROWS, &rows(&[user("plan the toolhub release")])),
    );
    let head = running("Agent(toolhub-planner candidate)");
    let busy = rows(&[user("plan the toolhub release"), head]);
    cast.out(0.5, panel_frame(&busy));
    cast.out(0.5, panel_frame(&busy));
    // The head is replaced in place by the next running line, the panel keeps the focus.
    let later = rows(&[
        user("plan the toolhub release"),
        running("Running 2 agents…"),
    ]);
    cast.out(2.0, panel_frame(&later));
    cast.out(0.5, panel_frame(&later));
    // The input box takes the focus back, the call is done.
    let done = rows(&[
        user("plan the toolhub release"),
        tool("Ran 2 agents", "done"),
        answer("The plan is ready."),
    ]);
    cast.out(2.0, frame(COLS, ROWS, &done));
    let all = texts(&cast, "panel.cast");
    assert!(
        all.iter().any(|t| t.contains("toolhub-planner candidate")),
        "the drawn head is in no row and no gap: {all:?}"
    );
}

#[test]
fn a_conversation_row_that_starts_like_the_panel_hint_makes_no_frame_complete() {
    let mut cast = Cast::new(COLS as u32, ROWS as u32);
    cast.out(0.1, "\x1b[?1049h");
    cast.out(
        0.5,
        frame(COLS, ROWS, &rows(&[user("plan the toolhub release")])),
    );
    // The input box has no hint row below it: only a conversation row says `Enter to view`, the
    // frame ends with a single park.
    let modal = rows(&[
        user("plan the toolhub release"),
        running("Agent(toolhub-modal candidate)"),
        "  Enter to view the toolhub plan".to_string(),
    ]);
    let mut out = String::from("\x1b[H");
    let boxed = ["─".repeat(COLS), "❯ ".to_string(), "─".repeat(COLS)];
    for r in 1..=ROWS {
        out.push_str(&format!("\x1b[{r};1H\x1b[2K"));
        let text = if ROWS - r < boxed.len() {
            boxed[boxed.len() - 1 - (ROWS - r)].as_str()
        } else {
            modal.get(r - 1).map_or("", String::as_str)
        };
        out.push_str(text);
    }
    out.push_str(&format!("\x1b[{ROWS};1H"));
    cast.out(0.5, out.clone());
    cast.out(2.0, out);
    let done = rows(&[
        user("plan the toolhub release"),
        answer("The plan is ready."),
    ]);
    cast.out(2.0, frame(COLS, ROWS, &done));
    let all = texts(&cast, "modal.cast");
    assert!(
        !all.iter().any(|t| t.contains("toolhub-modal candidate")),
        "a modal screen was taken for a page: {all:?}"
    );
}
