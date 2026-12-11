//! Integration tests for `TerminalBuffer::process_with_events`.

use agr::terminal::{Cell, ScreenEvent, TerminalBuffer};

fn text(cells: &[Cell]) -> String {
    cells
        .iter()
        .map(|c| c.char)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn events(buf: &mut TerminalBuffer, data: &str) -> Vec<ScreenEvent> {
    let mut out = Vec::new();
    buf.process_with_events(data, &mut |e| out.push(e));
    out
}

const FEED: &str = "a\r\nb\r\nc\r\nd\r\ne\r\n";

#[test]
fn scrolled_rows_match_scroll_callback() {
    let mut with_cb = TerminalBuffer::new(10, 3);
    let mut via_callback = Vec::new();
    with_cb.process(FEED, Some(&mut |row| via_callback.push(text(&row))));

    let mut with_events = TerminalBuffer::new(10, 3);
    let via_events: Vec<String> = events(&mut with_events, FEED)
        .into_iter()
        .filter_map(|e| match e {
            ScreenEvent::Scrolled { row, .. } => Some(text(&row)),
            _ => None,
        })
        .collect();

    assert_eq!(via_callback, vec!["a", "b", "c"]);
    assert_eq!(via_events, via_callback);
    assert_eq!(with_cb.to_string(), with_events.to_string());
}

#[test]
fn scrollback_clear_is_raised_before_clear() {
    let mut buf = TerminalBuffer::new(10, 2);
    let got = events(&mut buf, "a\r\nb\r\nc\x1b[3J");
    assert_eq!(got.len(), 2);
    assert!(matches!(&got[0], ScreenEvent::Scrolled { row, .. } if text(row) == "a"));
    assert_eq!(got[1], ScreenEvent::ScrollbackCleared);
    assert_eq!(buf.to_string(), "");
}

#[test]
fn erase_display_2_raises_nothing() {
    let mut buf = TerminalBuffer::new(10, 3);
    let got = events(&mut buf, "abc\x1b[2J");
    assert!(got.is_empty());
    assert_eq!(buf.to_string(), "");
}

#[test]
fn alt_screen_on_and_off() {
    let mut plain = TerminalBuffer::new(10, 3);
    plain.process("hi", None);
    let mut buf = TerminalBuffer::new(10, 3);
    let got = events(&mut buf, "\x1b[?1049hhi\x1b[?1049l");
    assert_eq!(
        got,
        vec![ScreenEvent::AltScreen(true), ScreenEvent::AltScreen(false)]
    );
    assert_eq!(buf.to_string(), plain.to_string());
}

#[test]
fn sequence_split_across_calls() {
    let mut buf = TerminalBuffer::new(10, 3);
    let mut got = events(&mut buf, "\x1b[?10");
    got.extend(events(&mut buf, "49h"));
    assert_eq!(got, vec![ScreenEvent::AltScreen(true)]);
}

#[test]
fn scrolled_carries_region() {
    let mut buf = TerminalBuffer::new(10, 6);
    // Region rows 2..=5 (1-indexed), cursor to its bottom, one line feed.
    let got = events(&mut buf, "\x1b[2;5r\x1b[5;1Hx\n");
    assert_eq!(got.len(), 1);
    assert!(matches!(
        &got[0],
        ScreenEvent::Scrolled {
            top: 1,
            bottom: 4,
            ..
        }
    ));
}

#[test]
fn alt_screen_with_several_params() {
    let mut buf = TerminalBuffer::new(10, 3);
    let got = events(&mut buf, "\x1b[?25;1049h\x1b[?1049;25l");
    assert_eq!(
        got,
        vec![ScreenEvent::AltScreen(true), ScreenEvent::AltScreen(false)]
    );
}
