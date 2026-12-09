//! The `missing` rule of `--check` (ADR 8, decision 36): between two matched turns that stand
//! next to each other on screen, no transcript item may lie that is drawn nowhere.

use super::transcript::{collapse, Item};
use std::collections::HashSet;

/// What the converter made of one entry, in output order.
#[derive(Clone, Copy)]
pub(super) enum Event {
    /// A turn matched to the transcript items from the first to the last position.
    Matched(usize, usize),
    /// A gap, an unmatched turn or anything else that stands between turns.
    Break,
}

/// One line per prompt, answer part or call that lies between two adjacent matched turns and is
/// in no turn. `covered` holds the items some turn took, `folded` the runs whose calls are
/// reported as uncovered runs already.
pub(super) fn missing(
    items: &[Item],
    events: &[Event],
    covered: &HashSet<usize>,
    folded: &HashSet<usize>,
) -> Vec<String> {
    let mut lines = Vec::new();
    for pair in events.windows(2) {
        let [Event::Matched(_, last), Event::Matched(first, _)] = pair else {
            continue;
        };
        let between = items.iter().enumerate().take(*first).skip(last + 1);
        for (at, item) in between {
            if covered.contains(&at) || folded.contains(&at) {
                continue;
            }
            lines.extend(describe(item));
        }
    }
    lines
}

/// Items the screen never draws as a turn of their own (ADR 8, measured on the archive): the
/// two placeholder prompts of an interrupt (drawn as `⎿ Interrupted · What should Claude do
/// instead?`), `No response requested.` (in no recording) and the spend limit text, which is the
/// text of a tool turn's result row.
fn never_drawn(item: &Item) -> bool {
    match item {
        Item::Typed { text, .. } => matches!(
            collapse(text).as_str(),
            "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
        ),
        Item::Part { words, .. } => {
            words.join(" ") == "no response requested"
                || words
                    .join(" ")
                    .starts_with("you ve hit your individual spend limit")
        }
        _ => false,
    }
}

fn describe(item: &Item) -> Option<String> {
    if never_drawn(item) {
        return None;
    }
    let (what, text) = match item {
        Item::Typed { text, .. } => ("prompt", text.clone()),
        Item::Part { words, .. } => ("answer", words.join(" ")),
        Item::ToolUse { name, values, .. } => (
            "call",
            format!("{name}({})", values.first().map_or("", String::as_str)),
        ),
        _ => return None,
    };
    let head: String = collapse(&text).chars().take(70).collect();
    Some(format!("missing: {what} {head}"))
}
