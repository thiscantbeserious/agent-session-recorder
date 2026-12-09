//! Integration tests for `convert` on full-screen recordings: pages at complete frames.

use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use agr::transcript::{convert, convert_report, Entry};
use tempfile::TempDir;

const COLS: usize = 40;
const ROWS: usize = 12;

fn cast() -> Cast {
    let mut cast = Cast::new(COLS as u32, ROWS as u32);
    cast.out(0.1, "\x1b[?1049h");
    cast
}

fn page(cast: &mut Cast, delay: f64, parts: &[String]) {
    cast.out(delay, frame(COLS, ROWS, &rows(parts)));
}

#[test]
fn fullscreen_session_gives_turns() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    page(&mut c, 1.0, &[user("hello"), answer("Hi there.")]);
    page(
        &mut c,
        1.0,
        &[
            user("hello"),
            answer("Hi there."),
            tool("Read(a)", "Read 1 file"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "fs.cast")).unwrap();
    assert_eq!(
        shape(&entries),
        vec![
            "User:hello@1100",
            "Assistant:Hi there.@2100",
            "Tool:Read(a)\n⎿  Read 1 file@3100"
        ]
    );
}

/// A frame in 3 events with no delay, the middle state holds a row that never exists whole.
fn split_frame_cast() -> Cast {
    let mut c = cast();
    let (hello, ghost, real) = (
        row(&user("hello")),
        row(&answer("ghost row")),
        row(&answer("real row")),
    );
    let full = frame(COLS, ROWS, &[hello.clone(), real.clone()]);
    let rest = &full[full.find("\x1b[3;1H").unwrap()..];
    let first = format!("\x1b[H\x1b[1;1H\x1b[2K{hello}\x1b[2;1H\x1b[2K{ghost}");
    let fix = format!("\x1b[2;1H\x1b[2K{real}");
    c.split(1.0, &[&first, &fix, rest]);
    c.out(1.0, "\x1b[?25h");
    c
}

#[test]
fn split_frame_is_never_read() {
    let dir = TempDir::new().unwrap();
    let entries = convert(&split_frame_cast().write(dir.path(), "split.cast")).unwrap();
    let texts: Vec<&str> = entries.iter().map(|e| e.text().unwrap()).collect();
    assert_eq!(texts, vec!["hello", "real row"]);
}

#[test]
fn page_without_footer_is_skipped() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    let dialog: Vec<String> = (1..=ROWS)
        .map(|r| format!("\x1b[{r};1H\x1b[2KDo you want to proceed {r}?"))
        .collect();
    c.out(1.0, format!("\x1b[H{}{}", dialog.concat(), park(ROWS)));
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "dialog.cast")).unwrap();
    assert_eq!(shape(&got.entries), vec!["User:hello@1100"]);
    assert_eq!(got.report.pages_skipped.get("no-footer"), Some(&1));
}

#[test]
fn overlay_page_is_skipped() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello"), answer("one")]);
    page(
        &mut c,
        1.0,
        &[answer("older rows"), "Jump to bottom".to_string() + "\r\n"],
    );
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "overlay.cast")).unwrap();
    assert_eq!(got.entries.len(), 2);
    assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1));
}

#[test]
fn a_page_with_the_new_messages_pill_is_skipped() {
    // The user scrolled up, the pill lies over the bottom row and hides part of its text.
    for pill in ["1 new message (click) ↓", "3 new messages (click) ↓"] {
        let mut c = cast();
        page(&mut c, 1.0, &[user("hello"), answer("one")]);
        page(
            &mut c,
            1.0,
            &[
                answer("older rows"),
                format!("text before {pill} text after\r\n"),
            ],
        );
        let dir = TempDir::new().unwrap();
        let got = convert_report(&c.write(dir.path(), "pill.cast")).unwrap();
        assert_eq!(got.entries.len(), 2, "{pill}");
        assert_eq!(got.report.pages_skipped.get("overlay"), Some(&1), "{pill}");
    }
}

#[test]
fn a_new_message_text_without_the_pill_shape_is_no_overlay() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hi")]);
    for text in [
        "a new message (click) ↓ is no pill",
        "1 new message (click) is no pill",
        "1 new messages ↓ is no pill",
    ] {
        page(&mut c, 1.0, &[user("hi"), answer(text)]);
    }
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "near.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("overlay"), None);
}

#[test]
fn equal_page_is_skipped() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    page(&mut c, 1.0, &[user("hello")]);
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "same.cast")).unwrap();
    assert_eq!(got.report.pages_skipped.get("same-page"), Some(&1));
    assert_eq!(got.report.pages_parsed, 1);
}

#[test]
fn rows_scrolled_in_alt_screen_are_ignored() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hello")]);
    c.out(1.0, lines(30));
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "scroll.cast")).unwrap();
    assert_eq!(shape(&got.entries), vec!["User:hello@1100"]);
    assert!(got.report.scrolled_in_alt > 0 && got.report.scrolled_rows == 0);
}

#[test]
fn slash_resume_marks_the_burst_fullscreen() {
    let mut c = cast();
    page(&mut c, 1.0, &[user("hi")]);
    page(&mut c, 1.0, &[user("hi"), answer("hello")]);
    page(&mut c, 1.0, &[user("hi"), answer("hello"), user("/resume")]);
    page(
        &mut c,
        0.5,
        &[
            user("hi"),
            answer("hello"),
            user("/resume"),
            user("old q"),
            answer("old a"),
        ],
    );
    let all = [
        user("hi"),
        answer("hello"),
        user("/resume"),
        user("old q"),
        answer("old a"),
        user("new q"),
    ];
    page(&mut c, 5.0, &all);
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "fsresume.cast")).unwrap();
    let flags: Vec<bool> = entries.iter().map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![false, false, false, true, true, false]);
}

#[test]
fn fullscreen_group_row_is_a_collapsed_tool_turn() {
    let mut c = cast();
    let group = "\x1b[38;2;153;153;153m  Called Slack 6 times\x1b[0m".to_string();
    let conversation = vec![row(&answer("Here it is.")), String::new(), group];
    c.out(1.0, frame(COLS, ROWS, &conversation));
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "group.cast")).unwrap();
    assert_eq!(
        shape(&entries),
        vec![
            "Assistant:Here it is.@1100",
            "Tool:Called Slack 6 times@1100",
            "Gap:@1100"
        ]
    );
}

#[test]
fn titled_footer_rule_gives_turns() {
    let mut c = cast();
    let titled = format!(
        "\x1b[38;2;136;136;136m{} my session ─\x1b[0m",
        "─".repeat(COLS - 14)
    );
    let page = frame(COLS, ROWS, &rows(&[user("hello"), answer("Hi there.")]));
    c.out(1.0, page.replacen(&"─".repeat(COLS), &titled, 1));
    let dir = TempDir::new().unwrap();
    let entries = convert(&c.write(dir.path(), "titled.cast")).unwrap();
    assert_eq!(
        shape(&entries),
        vec!["User:hello@1100", "Assistant:Hi there.@1100"]
    );
}

#[test]
fn a_changing_unknown_row_below_the_conversation_adds_no_gap_per_frame() {
    let mut c = cast();
    for i in 0..30 {
        let animated = format!("{i} some animated status");
        c.out(
            0.5,
            frame(
                COLS,
                ROWS,
                &[
                    row(&user("hello")),
                    row(&answer("Hi")),
                    String::new(),
                    animated,
                ],
            ),
        );
    }
    let dir = TempDir::new().unwrap();
    let got = convert_report(&c.write(dir.path(), "anim.cast")).unwrap();
    let gaps = got
        .entries
        .iter()
        .filter(|e| e.text().is_some() && e.role() == agr::transcript::Role::Gap)
        .count();
    // Each distinct text no rule holds is one unclassified gap and counts as uncategorised
    // (decision 40), a text a rule holds is chrome and leaves none.
    assert_eq!(gaps, 30);
    assert_eq!(got.report.ledger.replaced, 29);
    assert_eq!(got.report.dropped.get("uncategorised"), Some(&29));
}

/// Claude Code 2.1.322 wraps each frame in synchronized output, the park pair is followed by
/// `ESC[?2026l`.
#[test]
fn frames_wrapped_in_synchronized_output_are_complete() {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    let sync = |parts: &[String]| format!("\x1b[?2026h{}\x1b[?2026l", frame(40, 12, &rows(parts)));
    cast.out(1.0, sync(&[user("list the files")]));
    cast.out(1.0, sync(&[user("list the files"), answer("Three files.")]));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "sync.cast")).unwrap();
    let all = shape(&entries);
    assert!(
        all.iter().any(|s| s.starts_with("User:list the files")),
        "{all:?}"
    );
    assert!(
        all.iter().any(|s| s.starts_with("Assistant:Three files.")),
        "{all:?}"
    );
}

/// A page whose input box holds `typed` and whose conversation ends in a spinner row.
fn working_page(cast: &mut Cast, delay: f64, typed: &str, seconds: u32) {
    let spinner = format!("✻ Working… ({seconds}s · ↓ 1k tokens)\r\n");
    let mut frame = frame(COLS, ROWS, &rows(&[user("hi"), answer("one"), spinner]));
    let box_row = format!("\x1b[{};1H\x1b[2K❯ {typed}", ROWS - 2);
    let at = frame.rfind(&park(ROWS)).unwrap();
    frame.insert_str(at, &box_row);
    cast.out(delay, frame);
}

fn turn_starts(cast: &Cast, name: &str) -> u64 {
    let dir = TempDir::new().unwrap();
    convert_report(&cast.write(dir.path(), name))
        .unwrap()
        .report
        .turn_starts
}

#[test]
fn a_turn_starts_when_the_box_clears_and_the_clock_starts_again() {
    let mut c = cast();
    working_page(&mut c, 1.0, "go on", 12);
    working_page(&mut c, 1.0, "", 0);
    assert_eq!(turn_starts(&c, "turn.cast"), 1);
}

#[test]
fn a_message_sent_while_the_agent_works_is_no_turn_start() {
    let mut c = cast();
    working_page(&mut c, 1.0, "go on", 12);
    working_page(&mut c, 1.0, "", 13);
    assert_eq!(turn_starts(&c, "queued.cast"), 0);
}
