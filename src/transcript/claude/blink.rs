//! The marker of a running tool blinks (ADR 3.4): in every other frame the row is drawn with two
//! spaces where the `⏺` was. Without a marker the row after a blank row reads as the next
//! paragraph of the answer above it.

use super::markers::{classify, Class, DOT};
use crate::transcript::{Row, ToolState};

/// `Running 1 shell command · 2s…` and `Running 1 shell command…` are the same label: the text
/// without a trailing `…` and without a running counter ` · 6s`, ` · 1m 4s`.
fn label_of(text: &str) -> &str {
    let text = text.trim_end().trim_end_matches('…');
    match text.rsplit_once(" · ") {
        Some((head, tail)) if is_counter(tail) => head,
        _ => text,
    }
}

fn is_counter(tail: &str) -> bool {
    tail.split(' ').all(|part| {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && part.len() == digits.len() + 1
    })
}

/// Puts back the marker of a running tool row that the screen drew blank. The row must be the
/// previous screen's running tool row at the same position, with the same label (its counter may
/// have gone up or appeared), so a paragraph that never had a marker is never changed.
pub fn restore_blinked(rows: &mut [Row], previous: &[Row]) {
    for (row, before) in rows.iter_mut().zip(previous) {
        let running = classify(DOT, &before.first) == Some(Class::Tool(ToolState::Running));
        let Some(rest) = before.text.strip_prefix(DOT).filter(|_| running) else {
            continue;
        };
        // The marker cell and the space after it are blank, the label starts where it did.
        let Some(now) = row.text.strip_prefix("  ") else {
            continue;
        };
        if !now.starts_with(' ') && label_of(now) == label_of(rest.trim_start()) {
            row.text = format!("{DOT} {now}");
            row.first = before.first;
        }
    }
}
