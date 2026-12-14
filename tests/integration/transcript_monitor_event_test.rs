//! Integration tests for the `Monitor event` row: a task notification of a Monitor, drawn as a
//! white `⏺` row `Monitor event: <first line of the event> · <monitor name>`.

use crate::helpers::claude_rows::{kinds, parse, white};
use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, CheckReport};
use agr::transcript::{BlockKind, Entry, ToolState, TurnRole};

const END_MS: i64 = START_MS + 600_000;

fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
    check_against(entries, &lines.concat(), START_MS, END_MS).unwrap()
}

fn monitor(name: &str, event: &str, secs: i64) -> String {
    queued(
        &format!(
            "<task-notification>\n<task-id>b1</task-id>\n<summary>Monitor event: \"{name}\"</summary>\n<event>{event}</event>\n</task-notification>"
        ),
        secs,
    )
}

fn tool(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::Tool, text)
}

fn user(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::User, text)
}

#[test]
fn a_white_monitor_event_row_is_a_tool_block() {
    let blocks = parse(&[white(
        "⏺ Monitor event: 11:56:02 start left=58087 · cleanup",
    )]);
    assert_eq!(
        kinds(&blocks),
        vec![(
            BlockKind::Tool(ToolState::Done),
            "Monitor event: 11:56:02 start left=58087 · cleanup"
        )]
    );
}

#[test]
fn a_white_row_that_only_mentions_a_monitor_event_stays_an_answer() {
    let blocks = parse(&[white("⏺ The Monitor event: fired twice.")]);
    assert_eq!(
        kinds(&blocks),
        vec![(BlockKind::Assistant, "The Monitor event: fired twice.")]
    );
}

#[test]
fn a_monitor_event_row_matches_its_notification() {
    let lines = [
        typed("go", 1),
        monitor("log cleanup", "11:56:02 start left=58087", 2),
    ];
    let entries = [
        user("go"),
        tool("Monitor event: 11:56:02 start left=58087 · log cleanup"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn only_the_first_line_of_the_event_is_drawn_and_html_marks_are_decoded() {
    let event = "fetch a&amp;b failed\nno ids returned\n11:56:32 done";
    let lines = [typed("go", 1), monitor("log cleanup", event, 2)];
    let entries = [
        user("go"),
        tool("Monitor event: fetch a&b failed · log cleanup"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_row_cut_to_the_width_is_the_start_of_the_notification() {
    let long = "request gateway: Get http://127.0.0.1:18787/api/logs?end_time=2026-11-02T00%3A00%3A00Z&limit=500";
    let lines = [typed("go", 1), monitor("log cleanup", long, 2)];
    let cut = "Monitor event: request gateway: Get http://127.0.0.1:18787/api/logs?end_time=2026-11-02T00%3A00%3A00Z&limit=…";
    let r = check(&[user("go"), tool(cut)], &lines);
    assert!(r.ok(), "{} {:?}", r.line(), r.problems);
}

#[test]
fn a_monitor_event_the_transcript_never_had_is_wrong() {
    let lines = [typed("go", 1), monitor("log cleanup", "11:56:02 start", 2)];
    let entries = [
        user("go"),
        tool("Monitor event: 11:59:59 something else · log cleanup"),
    ];
    assert_eq!(check(&entries, &lines).wrong, 1);
}

#[test]
fn an_answer_that_starts_with_monitor_event_and_has_no_notification_is_wrong() {
    // The parser reads the row as a notification, the transcript has none.
    let lines = [
        typed("go", 1),
        assistant_text("Monitor event: fired twice today.", 2),
    ];
    let entries = [user("go"), tool("Monitor event: fired twice today.")];
    let r = check(&entries, &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}
