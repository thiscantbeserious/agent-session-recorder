//! Repeats of a continued session (PLAN 8.5): after its `This session is being continued` prompt
//! a session may repeat earlier items. A copy counts as a repeat only by its place, never by text
//! alone: it sits after the continuation prompt, and a neighbour of it repeats the same neighbour
//! of exactly one earlier copy, so the run mirrors the earlier run in order.

use super::transcript::Item;
use std::collections::{HashMap, HashSet};

const CONTINUED: &str = "This session is being continued from a previous conversation";

/// The repeat of an earlier item: where it is and the continuation prompt before it.
#[derive(Clone, Copy)]
pub(super) struct Repeat {
    pub at: usize,
    pub after: usize,
}

/// What makes two drawn items the same item, `None` for what the screen draws no row of.
fn key(item: &Item) -> Option<String> {
    Some(match item {
        Item::Typed { text, .. } => format!("p{text}"),
        Item::Part { words, .. } => format!("a{}", words.join(" ")),
        Item::ToolUse { name, values, .. } => format!("c{name}\u{1f}{}", values.join("\u{1f}")),
        Item::Notice { summary, .. } => format!("n{summary}"),
        Item::Result { .. } | Item::Thinking { .. } => return None,
    })
}

fn is_continuation(item: &Item) -> bool {
    matches!(item, Item::Typed { text, .. } if text.starts_with(CONTINUED))
}

/// Every earlier item that a continued session repeats, by its position. An item with two
/// possible earlier copies, or an earlier copy with two possible repeats, has none.
pub(super) fn repeats(items: &[Item]) -> HashMap<usize, Repeat> {
    let drawn: Vec<usize> = (0..items.len())
        .filter(|&i| key(&items[i]).is_some())
        .collect();
    let keys: Vec<String> = drawn.iter().filter_map(|&i| key(&items[i])).collect();
    let conts: Vec<usize> = (0..drawn.len())
        .filter(|&d| is_continuation(&items[drawn[d]]))
        .collect();
    let mut out = HashMap::new();
    let mut doubt = HashSet::new();
    for (n, &c) in conts.iter().enumerate() {
        let end = conts.get(n + 1).copied().unwrap_or(drawn.len());
        let mut earlier: HashMap<&str, Vec<usize>> = HashMap::new();
        for (d, k) in keys.iter().enumerate().take(c) {
            earlier.entry(k.as_str()).or_default().push(d);
        }
        for r in c + 1..end {
            let mirrors = |e: usize| {
                (r - 1 > c && e > 0 && keys[r - 1] == keys[e - 1])
                    || (r + 1 < end && e + 1 < c && keys[r + 1] == keys[e + 1])
            };
            let copies = earlier.get(keys[r].as_str()).map_or(&[][..], Vec::as_slice);
            let found: Vec<usize> = copies.iter().copied().filter(|&e| mirrors(e)).collect();
            let [e] = found[..] else { continue };
            let repeat = Repeat {
                at: drawn[r],
                after: drawn[c],
            };
            if out.insert(drawn[e], repeat).is_some() {
                doubt.insert(drawn[e]);
            }
        }
    }
    out.retain(|e, _| !doubt.contains(e));
    out
}
