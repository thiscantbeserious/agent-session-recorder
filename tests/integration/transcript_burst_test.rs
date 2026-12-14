//! Integration tests for the redraw burst (ADR 6.7): a resume trigger opens it, the first frame
//! with an idle input box closes it, a `Resuming conversation…` spinner is a trigger.

use crate::helpers::claude_cast::*;
use agr::transcript::{convert, Entry, Role};
use tempfile::TempDir;

fn flags(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter(|e| e.role() != Role::Gap)
        .map(|e| {
            format!(
                "{}{}",
                e.text().unwrap_or(""),
                if e.is_redrawn() { "*" } else { "" }
            )
        })
        .collect()
}

fn run(cast: &Cast, name: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    flags(&convert(&cast.write(dir.path(), name)).unwrap())
}

fn page(parts: &[String]) -> String {
    frame(40, 12, &rows(parts))
}

const SPINNER: &str = "\x1b[38;2;215;119;87m✻ Resuming conversation…\x1b[0m\r\n";

#[test]
fn burst_ends_at_idle_input_box() {
    let mut cast = Cast::new(40, 12).command("claude --resume abc");
    cast.out(0.1, "\x1b[?1049h");
    let old = [user("old q"), answer("old a")];
    cast.out(0.3, page(&old));
    let new = [user("old q"), answer("old a"), user("new q")];
    cast.out(0.3, page(&new));
    let all = run(&cast, "idle.cast");
    assert_eq!(all, vec!["old q*", "old a*", "new q"], "{all:?}");
}

#[test]
fn spinner_on_screen_keeps_burst_open() {
    let mut cast = Cast::new(40, 12).command("claude --resume abc");
    cast.out(0.1, "\x1b[?1049h");
    let busy = [user("old q"), answer("old a"), row("✻ Working…\r\n")];
    cast.out(0.3, page(&busy));
    let more = [
        user("old q"),
        answer("old a"),
        user("old q2"),
        answer("old a2"),
    ];
    cast.out(3.0, page(&more));
    let all = run(&cast, "busy.cast");
    assert_eq!(
        all,
        vec!["old q*", "old a*", "old q2*", "old a2*"],
        "{all:?}"
    );
}

#[test]
fn long_inline_redraw_over_several_events_is_all_flagged() {
    let mut cast = Cast::new(40, 8).command("claude --resume abc");
    cast.out(0.3, user("old q1"));
    cast.out(1.5, answer("old a1"));
    cast.out(1.5, user("old q2"));
    cast.out(1.5, answer("old a2"));
    cast.out(0.3, footer(40));
    let all = run(&cast, "long.cast");
    assert_eq!(
        all,
        vec!["old q1*", "old a1*", "old q2*", "old a2*"],
        "{all:?}"
    );
}

#[test]
fn resuming_spinner_on_a_dialog_page_triggers() {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    cast.out(0.5, page(&[user("hi"), answer("hello")]));
    cast.out(0.5, page(&[user("hi"), answer("hello"), row(SPINNER)]));
    cast.out(0.5, page(&[user("old q"), answer("old a")]));
    cast.out(0.5, page(&[user("old q"), answer("old a"), user("new q")]));
    let all = run(&cast, "dialog.cast");
    assert_eq!(
        all,
        vec!["hi", "hello", "old q*", "old a*", "new q"],
        "{all:?}"
    );
}

#[test]
fn resuming_spinner_inline_triggers() {
    let mut cast = Cast::new(40, 8);
    cast.out(0.5, user("hi"));
    cast.out(0.5, answer("hello"));
    cast.out(0.5, SPINNER);
    // The row is replaced once the history is drawn.
    cast.out(0.6, "\x1b[1A\x1b[2K");
    cast.out(0.5, user("old q"));
    cast.out(0.1, answer("old a"));
    cast.out(0.5, footer(40));
    let all = run(&cast, "inline.cast");
    assert_eq!(all, vec!["hi", "hello", "old q*", "old a*"], "{all:?}");
}

#[test]
fn an_answer_quoting_the_spinner_text_does_not_trigger() {
    let mut cast = Cast::new(40, 8);
    cast.out(0.5, user("what does it say"));
    cast.out(0.5, answer("It says Resuming conversation… then loads."));
    cast.out(0.5, user("thanks"));
    cast.out(0.5, footer(40));
    let all = run(&cast, "quote.cast");
    assert!(all.iter().all(|t| !t.ends_with('*')), "{all:?}");
}

#[test]
fn a_plain_scroll_never_triggers() {
    let mut cast = Cast::new(40, 4);
    for i in 0..6 {
        cast.out(0.5, user(&format!("q{i}")));
        cast.out(0.5, answer(&format!("a{i}")));
    }
    cast.out(0.5, footer(40));
    let all = run(&cast, "plain.cast");
    assert_eq!(all.len(), 12);
    assert!(all.iter().all(|t| !t.ends_with('*')), "{all:?}");
}

#[test]
fn a_dialog_frame_without_the_park_pair_still_triggers() {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    cast.out(0.5, page(&[user("hi"), answer("hello")]));
    cast.out(0.2, page(&[user("hi"), answer("hello")]));
    // The dialog frame ends with one cursor position only.
    let dialog = format!("\x1b[H\x1b[2J{}\x1b[12;1H", SPINNER);
    cast.out(0.5, dialog);
    cast.out(0.5, page(&[user("old q"), answer("old a")]));
    cast.out(0.5, page(&[user("old q"), answer("old a"), user("new q")]));
    let all = run(&cast, "nopark.cast");
    assert_eq!(
        all,
        vec!["hi", "hello", "old q*", "old a*", "new q"],
        "{all:?}"
    );
}

#[test]
fn history_scrolled_past_its_markers_still_ends_at_the_idle_input_box() {
    let mut cast = Cast::new(40, 14).command("claude --resume abc");
    cast.out(0.1, "\x1b[?1049h");
    // The visible history is the tail of one long answer, no marker row on screen.
    let tail: Vec<String> = (1..=9)
        .map(|i| row(&format!("  line {i} of the long answer")))
        .collect();
    cast.out(0.3, frame(40, 14, &tail));
    let mut next = tail.clone();
    next.remove(0);
    next.push(user("new q"));
    cast.out(0.3, frame(40, 14, &next));
    let all = run(&cast, "scrolled.cast");
    assert_eq!(all.last().unwrap(), "new q", "{all:?}");
}

#[test]
fn an_idle_frame_that_is_no_page_does_not_end_the_burst_before_its_history_is_read() {
    let mut cast = Cast::new(40, 12).command("claude --resume abc");
    cast.out(0.1, "\x1b[?1049h");
    let old = [user("old q"), answer("old a")];
    // The history is drawn with an idle input box, but the frame has no park pair: no page yet.
    let unparked = page(&old).replace(&park(12), "");
    cast.out(0.3, unparked);
    // Seconds later the same screen is a complete page, the history is read now.
    cast.out(9.0, page(&old));
    let new = [user("old q"), answer("old a"), user("new q")];
    cast.out(0.5, page(&new));
    let all = run(&cast, "unparked.cast");
    assert_eq!(all, vec!["old q*", "old a*", "new q"], "{all:?}");
}

#[test]
fn a_resumed_session_without_history_ends_the_burst_at_the_empty_input_box() {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    let banner = banner("2.1.322");
    cast.out(0.5, page(std::slice::from_ref(&banner)));
    // The resume picker closes: the loading row, then the banner and an empty input box, no history.
    let dialog = format!("\x1b[H\x1b[2J{}\x1b[12;1H", SPINNER);
    cast.out(0.5, dialog);
    cast.out(0.5, page(std::slice::from_ref(&banner)));
    cast.out(5.0, page(&[banner.clone(), user("typed after the resume")]));
    let all = run(&cast, "empty-resume.cast");
    assert_eq!(all, vec!["typed after the resume"], "{all:?}");
}

#[test]
fn an_idle_frame_that_is_skipped_as_overlay_does_not_end_the_burst() {
    let mut cast = Cast::new(40, 12).command("claude --resume abc");
    cast.out(0.1, "\x1b[?1049h");
    let overlay = [
        user("old q"),
        answer("old a"),
        // The pill as Claude Code draws it, white on the dark prompt background (ADR 3.4).
        row("\x1b[48;2;55;55;55mJump to bottom (click) ↓\x1b[49m"),
    ];
    cast.out(0.3, page(&overlay));
    let more = [
        user("old q"),
        answer("old a"),
        user("old q2"),
        answer("old a2"),
    ];
    cast.out(3.0, page(&more));
    let all = run(&cast, "overlay-idle.cast");
    assert_eq!(
        all,
        vec!["old q*", "old a*", "old q2*", "old a2*"],
        "{all:?}"
    );
}

#[test]
fn an_empty_input_box_after_a_loading_row_on_an_unread_frame_does_not_end_the_burst() {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    let banner = banner("2.1.322");
    cast.out(0.5, page(std::slice::from_ref(&banner)));
    let dialog = format!("\x1b[H\x1b[2J{}\x1b[12;1H", SPINNER);
    cast.out(0.5, dialog);
    // The banner and an empty box without the park pair: no page, the history is not read yet.
    let unparked = page(std::slice::from_ref(&banner)).replace(&park(12), "");
    cast.out(0.5, unparked);
    let history = [banner.clone(), user("old q"), answer("old a")].concat();
    cast.out(5.0, page(&[history]));
    let all = run(&cast, "loading-unread.cast");
    assert_eq!(all, vec!["old q*", "old a*"], "{all:?}");
}
