//! When a full-screen frame is complete (ADR 6.3). Claude Code parks the cursor at the end of
//! a frame, another agent parks it differently, so the rule lives here.

use crate::transcript::NextEvent;

/// `(text before, (row, column))` of a cursor position `ESC[row;colH` at the end of `text`.
fn last_cursor_position(text: &str) -> Option<(&str, (usize, usize))> {
    let body = text.strip_suffix('H')?;
    let start = body.rfind("\x1b[")?;
    let (row, col) = body[start + 2..].split_once(';')?;
    Some((&body[..start], (row.parse().ok()?, col.parse().ok()?)))
}

/// The data ends with `ESC[<height>;1H ESC[<row>;<col>H`.
fn ends_with_park_pair(data: &str, height: usize) -> bool {
    let Some((head, _)) = last_cursor_position(data) else {
        return false;
    };
    matches!(last_cursor_position(head), Some((_, (row, 1))) if row == height)
}

/// Synchronized output ends a frame, Claude Code 2.1.322 wraps each frame in it.
const SYNC_END: &str = "\x1b[?2026l";

/// The park pair ends the event and the next event starts a new frame: after a pause of at
/// least 1 ms, with `ESC[H`, or there is none.
pub fn frame_complete(data: &str, next: Option<&NextEvent>, height: usize) -> bool {
    let data = data.strip_suffix(SYNC_END).unwrap_or(data);
    ends_with_park_pair(data, height)
        && next.is_none_or(|n| n.delay_ms >= 1 || n.data.starts_with("\x1b[H"))
}

/// The data ends with the single park `ESC[<height>;1H`: the input cursor is hidden. The next
/// event starts a new frame as for the park pair.
pub fn single_park(data: &str, next: Option<&NextEvent>, height: usize) -> bool {
    let data = data.strip_suffix(SYNC_END).unwrap_or(data);
    matches!(last_cursor_position(data), Some((_, (row, 1))) if row == height)
        && next.is_none_or(|n| n.delay_ms >= 1 || n.data.starts_with("\x1b[H"))
}
