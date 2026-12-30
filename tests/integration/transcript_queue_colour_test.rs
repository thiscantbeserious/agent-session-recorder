//! The grey text of a queued prompt (ADR 3.4, decision 55): in Claude Code 2.1.309 and 2.1.322 a
//! prompt typed while the agent works is drawn with grey text and turns white when it is
//! delivered, a prompt submitted from idle is white from its first frame.

use crate::helpers::claude_cast::*;
use crate::helpers::claude_rows::{style, BG};
use agr::terminal::Color;
use agr::transcript::claude::parse_accounted;
use agr::transcript::{convert_report, Repeat, Role, Row};
use tempfile::TempDir;

const GREY: Color = Color::Rgb(153, 153, 153);
const WHITE: Color = Color::Rgb(255, 255, 255);

/// A prompt row as the screen shows it: the marker in grey, the text in `text_fg`.
fn prompt(text: &str, text_fg: Color) -> Row {
    Row::new(&format!("❯ {text}"), style(GREY, BG)).with_after_marker(style(text_fg, BG))
}

#[test]
fn a_prompt_with_grey_text_is_marked_grey_and_white_or_dim_text_is_not() {
    let marked = |fg: Color| parse_accounted(&[prompt("hello", fg)]).unwrap().blocks[0].repeat;
    assert_eq!(marked(GREY), Some(Repeat::Grey));
    assert_eq!(marked(WHITE), None, "submitted from idle");
    assert_eq!(
        marked(Color::Rgb(80, 80, 80)),
        None,
        "history of older versions"
    );
    assert_eq!(marked(Color::Default), None);
}

/// `❯` in grey, the text in `fg`, on the dark background, as one frame row.
fn drawn_prompt(text: &str, fg: &str) -> String {
    format!("\x1b[38;2;153;153;153m\x1b[48;2;55;55;55m❯ {fg}{text}{RESET}")
}

const TEXT_GREY: &str = "\x1b[38;2;153;153;153m";
const TEXT_WHITE: &str = "\x1b[38;2;255;255;255m";
const HINT: &str = "\x1b[38;2;153;153;153m  ctrl+x ctrl+s to send now\x1b[0m";

/// Banner, a first prompt submitted from idle, a running tool and a queued prompt, with or
/// without the hint row, and at the end the delivered prompt.
fn queue_cast(version: &str, proof: bool, with_hint: bool, delivered: bool) -> Cast {
    let mut c = Cast::new(60, 16);
    c.out(0.1, "\x1b[?1049h");
    let page = |c: &mut Cast, conv: Vec<String>| {
        c.out(0.6, frame(60, 16, &conv));
    };
    let mut head: Vec<String> = banner(version)
        .trim_end()
        .split("\r\n")
        .map(str::to_string)
        .collect();
    head.push(String::new());
    if proof {
        head.push(drawn_prompt("first prompt", TEXT_WHITE));
        head.push(String::new());
    }
    let running = format!("\x1b[38;2;153;153;153m⏺{RESET} Running 1 shell command…");
    let mut busy = head.clone();
    busy.push(running);
    busy.push(String::new());
    busy.push(drawn_prompt("second thing to do", TEXT_GREY));
    if with_hint {
        busy.push(HINT.to_string());
    }
    page(&mut c, busy.clone());
    page(&mut c, busy.clone());
    page(&mut c, busy.clone());
    if delivered {
        let mut done = head.clone();
        done.push(drawn_prompt("second thing to do", TEXT_WHITE));
        done.push(String::new());
        done.push(row(&answer("Done.")));
        page(&mut c, done.clone());
        page(&mut c, done);
    }
    c
}

fn entries_of(c: &Cast) -> Vec<agr::transcript::Entry> {
    let dir = TempDir::new().unwrap();
    convert_report(&c.write(dir.path(), "q.cast"))
        .unwrap()
        .entries
}

fn about_second(entries: &[agr::transcript::Entry]) -> Vec<(Role, bool)> {
    entries
        .iter()
        .filter(|e| e.text().is_some_and(|t| t.contains("second thing to do")))
        .map(|e| (e.role(), e.is_queue_preview()))
        .collect()
}

#[test]
fn grey_text_is_a_queued_preview_without_the_hint_row() {
    // Its delivered copy is the one user turn, the preview leaves no gap of its own.
    let got = about_second(&entries_of(&queue_cast("2.1.322", true, false, true)));
    assert_eq!(got, vec![(Role::User, false)], "{got:?}");
}

#[test]
fn grey_text_is_a_queued_preview_with_the_hint_row_as_before() {
    let got = about_second(&entries_of(&queue_cast("2.1.322", true, true, true)));
    assert_eq!(got, vec![(Role::User, false)], "{got:?}");
}

#[test]
fn a_grey_only_prompt_is_a_flagged_gap_with_its_text() {
    let got = about_second(&entries_of(&queue_cast("2.1.309", true, false, false)));
    assert_eq!(got, vec![(Role::Gap, true)], "{got:?}");
}

#[test]
fn a_prompt_submitted_from_idle_stays_a_user_turn() {
    let got = about_second(&entries_of(&queue_cast("2.1.322", true, false, true)));
    assert!(got.contains(&(Role::User, false)), "{got:?}");
    let all = entries_of(&queue_cast("2.1.322", true, false, true));
    let first = all
        .iter()
        .filter(|e| e.text() == Some("first prompt"))
        .count();
    assert_eq!(first, 1);
    assert!(all
        .iter()
        .all(|e| e.text() != Some("first prompt") || !e.is_queue_preview()));
}

#[test]
fn without_a_white_prompt_in_the_recording_or_with_an_unmeasured_version_grey_is_not_trusted() {
    // No submitted prompt proves the palette: the grey prompt stays a normal user TURN, not a gap.
    let got = about_second(&entries_of(&queue_cast("2.1.322", false, false, false)));
    assert_eq!(got, vec![(Role::User, false)], "{got:?}");
    // A version nobody measured.
    let got = about_second(&entries_of(&queue_cast("2.1.100", true, false, false)));
    assert_eq!(got, vec![(Role::User, false)], "{got:?}");
}

/// Pages of one recording: each item is a list of conversation rows, shown for two frames.
fn pages_cast(version: &str, pages: &[Vec<String>]) -> Cast {
    let mut c = Cast::new(60, 24);
    c.out(0.1, "\x1b[?1049h");
    let head: Vec<String> = banner(version)
        .trim_end()
        .split("\r\n")
        .map(str::to_string)
        .collect();
    for page in pages {
        let mut conv = head.clone();
        conv.push(String::new());
        conv.extend(page.iter().cloned());
        c.out(0.6, frame(60, 24, &conv));
        c.out(0.6, frame(60, 24, &conv));
    }
    c
}

fn running() -> String {
    format!("\x1b[38;2;153;153;153m⏺{RESET} Running 1 shell command…")
}

fn about(entries: &[agr::transcript::Entry], text: &str) -> Vec<(Role, bool)> {
    entries
        .iter()
        .filter(|e| e.text() == Some(text))
        .map(|e| (e.role(), e.is_queue_preview()))
        .collect()
}

#[test]
fn a_kept_prompt_that_stands_before_a_grey_one_does_not_cover_it() {
    // `go on` was submitted from idle, later `go on` is queued and never delivered.
    let pages = vec![
        vec![drawn_prompt("go on", TEXT_WHITE)],
        vec![
            drawn_prompt("go on", TEXT_WHITE),
            String::new(),
            running(),
            String::new(),
            drawn_prompt("go on", TEXT_GREY),
        ],
    ];
    let got = about(&entries_of(&pages_cast("2.1.322", &pages)), "go on");
    assert_eq!(got, vec![(Role::User, false), (Role::Gap, true)], "{got:?}");
}

#[test]
fn one_kept_prompt_covers_one_occurrence_of_an_equal_grey_prompt() {
    // The same text is queued twice, 3 pages apart, and delivered once: one preview is its copy,
    // the other stays a flagged gap.
    let first = drawn_prompt("first prompt", TEXT_WHITE);
    let busy = |extra: Vec<String>| {
        let mut v = vec![first.clone(), String::new(), running(), String::new()];
        v.extend(extra);
        v
    };
    let pages = vec![
        busy(vec![drawn_prompt("go on", TEXT_GREY)]),
        busy(vec![]),
        busy(vec![]),
        busy(vec![drawn_prompt("go on", TEXT_GREY)]),
        vec![
            first.clone(),
            String::new(),
            drawn_prompt("go on", TEXT_WHITE),
            String::new(),
            row(&answer("Done.")),
        ],
    ];
    let got = about(&entries_of(&pages_cast("2.1.322", &pages)), "go on");
    assert_eq!(got, vec![(Role::Gap, true), (Role::User, false)], "{got:?}");
}

#[test]
fn an_equal_kept_prompt_much_later_does_not_cover_a_grey_preview_that_was_never_delivered() {
    let first = drawn_prompt("first prompt", TEXT_WHITE);
    let ok = row(&answer("Ok."));
    let other = drawn_prompt("another thing", TEXT_WHITE);
    let pages = vec![
        vec![
            first.clone(),
            String::new(),
            running(),
            String::new(),
            drawn_prompt("go on", TEXT_GREY),
        ],
        vec![
            first.clone(),
            String::new(),
            ok.clone(),
            String::new(),
            other.clone(),
        ],
        vec![
            first,
            String::new(),
            ok,
            String::new(),
            other,
            String::new(),
            row(&answer("Done.")),
            String::new(),
            drawn_prompt("go on", TEXT_WHITE),
        ],
    ];
    let all = entries_of(&pages_cast("2.1.322", &pages));
    let got = about(&all, "go on");
    // The next kept prompt after the preview is `another thing`, so `go on` later is a new one.
    assert_eq!(got, vec![(Role::Gap, true), (Role::User, false)], "{got:?}");
}
