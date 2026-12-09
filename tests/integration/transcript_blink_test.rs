//! The marker of a running tool blinks, the frames in between draw the row without it (ADR 3.4).

use crate::helpers::claude_cast::*;
use agr::transcript::{convert, Role};
use tempfile::TempDir;

const COLS: usize = 40;
const ROWS: usize = 12;

fn cast() -> Cast {
    let mut cast = Cast::new(COLS as u32, ROWS as u32);
    cast.out(0.1, "\x1b[?1049h");
    cast
}

const GREY: &str = "\x1b[38;2;153;153;153m";

/// The marker of a running tool blinks, the frames in between draw the row without it.
fn running_row(marker: bool) -> String {
    match marker {
        true => format!("{GREY}⏺{RESET} Calling bifrost…"),
        false => "  Calling bifrost…".to_string(),
    }
}

/// A page whose top is the tail of a long answer, so the row above the blank one is a cut block.
fn blink_page(marker: bool) -> Vec<String> {
    vec![
        "  the end of a long answer that".to_string(),
        "  scrolled off the top".to_string(),
        String::new(),
        running_row(marker),
    ]
}

#[test]
fn a_running_tool_whose_marker_blinks_off_is_one_tool_turn_and_never_joins_the_answer() {
    let mut c = cast();
    for marker in [true, false, true, false, false, true, false, true] {
        c.out(0.5, frame(COLS, ROWS, &blink_page(marker)));
    }
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "blink.cast")).unwrap();
    let texts: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}",
                e.role(),
                e.text().unwrap_or("").replace('\n', "|")
            )
        })
        .collect();
    let tools = texts
        .iter()
        .filter(|t| *t == "Tool:Calling bifrost…")
        .count();
    assert_eq!(tools, 1, "{texts:?}");
    assert!(
        texts.iter().all(|t| !t.contains("scrolled off the top|")),
        "{texts:?}"
    );
}

#[test]
fn a_paragraph_that_only_looks_like_a_blinked_row_stays_an_answer() {
    // Same text at the same row, but the row never carried a running marker.
    let mut c = cast();
    let page = frame(
        COLS,
        ROWS,
        &[
            row(&user("hello")),
            String::new(),
            row(&answer("Hi there.")),
            String::new(),
            "  Calling bifrost…".to_string(),
        ],
    );
    c.out(0.5, page.clone());
    c.out(0.5, page);
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "para.cast")).unwrap();
    let kinds: Vec<(Role, String)> = entries
        .iter()
        .map(|e| (e.role(), e.text().unwrap_or("").replace('\n', "|")))
        .collect();
    assert!(
        kinds.contains(&(Role::Assistant, "Hi there.||Calling bifrost…".to_string())),
        "{kinds:?}"
    );
    assert!(kinds.iter().all(|(r, _)| *r != Role::Tool), "{kinds:?}");
}

#[test]
fn labelled_bash_with_hint_pairs_by_command() {
    use crate::helpers::transcript_lines::*;
    let mut c = cast();
    let page = frame(
        COLS,
        ROWS,
        &[
            row(&user("go")),
            String::new(),
            format!("{GREY}⏺{RESET} Checking the build"),
            "  ⎿  $ cargo test --lib (3s)".to_string(),
            format!("{GREY}     (ctrl+b to run in background){RESET}"),
        ],
    );
    c.out(0.5, page.clone());
    c.out(0.5, page);
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "hint.cast")).unwrap();
    let tool_text = entries
        .iter()
        .find(|e| e.role() == Role::Tool)
        .and_then(|e| e.text())
        .unwrap_or("");
    assert!(!tool_text.contains("ctrl+b"), "{tool_text:?}");
    let lines = [typed("go", 1), bash("b1", "cargo test --lib", 2)];
    let r = agr::transcript::claude::check_against(
        &entries,
        &lines.concat(),
        START_MS,
        START_MS + 600_000,
    )
    .unwrap();
    assert_eq!(r.wrong, 0, "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_blinked_off_running_row_that_gained_its_counter_is_still_the_tool() {
    // The dot is hidden and the label counts seconds from this frame on.
    let page = |row: String| {
        frame(
            COLS,
            ROWS,
            &[
                "  the end of a long answer that".to_string(),
                "  scrolled off the top".to_string(),
                String::new(),
                row,
            ],
        )
    };
    let on = |label: &str| format!("{GREY}⏺{RESET} {label}");
    let mut c = cast();
    c.out(0.5, page(on("Running 1 shell command…")));
    c.out(0.5, page("  Running 1 shell command · 2s…".to_string()));
    c.out(0.5, page(on("Running 1 shell command · 3s…")));
    c.out(0.5, page("  Running 1 shell command · 4s…".to_string()));
    c.out(0.5, page(on("Running 1 shell command · 5s…")));
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "counter.cast")).unwrap();
    let texts: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{:?}:{}",
                e.role(),
                e.text().unwrap_or("").replace('\n', "|")
            )
        })
        .collect();
    assert!(
        texts.iter().all(|t| !t.contains("scrolled off the top|")),
        "the row joined the answer above: {texts:?}"
    );
    let tools = texts
        .iter()
        .filter(|t| t.starts_with("Tool:Running 1 shell command"))
        .count();
    assert_eq!(tools, 1, "{texts:?}");
}

#[test]
fn an_answer_line_with_the_text_of_a_label_but_no_running_row_before_stays_an_answer() {
    // The previous frame has the same words as an answer paragraph, no dot, so nothing blinked.
    let mut c = cast();
    let page = |text: &str| {
        frame(
            COLS,
            ROWS,
            &[
                row(&user("hello")),
                String::new(),
                row(&answer("Hi there.")),
                String::new(),
                format!("  {text}"),
            ],
        )
    };
    c.out(0.5, page("Checking the folder…"));
    c.out(0.5, page("Checking the folder · 2s…"));
    c.out(0.5, page("Checking the folder · 2s…"));
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "plain.cast")).unwrap();
    let kinds: Vec<(Role, String)> = entries
        .iter()
        .map(|e| (e.role(), e.text().unwrap_or("").replace('\n', "|")))
        .collect();
    assert!(kinds.iter().all(|(r, _)| *r != Role::Tool), "{kinds:?}");
    assert!(
        kinds
            .iter()
            .any(|(r, t)| *r == Role::Assistant && t.contains("Checking the folder")),
        "{kinds:?}"
    );
}
