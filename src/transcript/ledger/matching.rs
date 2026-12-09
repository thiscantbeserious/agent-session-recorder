//! When a block is the same as a ledger item, has grown from it, or stitches onto it.

use crate::transcript::{Block, BlockKind, ToolState};

/// Whitespace-collapsed text, so a rewrap after a resize still matches, and its first row
/// (the tool call). Computed once per block, the matching compares them many times.
#[derive(Clone)]
pub(super) struct Key {
    pub norm: String,
    pub head: String,
    /// What names the call of a running tool, for the finished form that replaces it (the
    /// agent says, `CallKey`). Empty for every other block.
    pub calls: Vec<String>,
}

impl Key {
    pub fn of(block: &Block) -> Self {
        Self {
            calls: Vec::new(),
            norm: collapse(&block.text),
            head: block
                .text
                .lines()
                .next()
                .map(collapse)
                .map(|head| match block.kind {
                    BlockKind::Tool(_) => without_counter(&head),
                    _ => head,
                })
                .unwrap_or_default(),
        }
    }
}

/// A running tool labelled by its description counts time in its first row, `Gates · 1m 56s`.
/// The same call must stay the same block while the counter ticks.
pub(super) fn without_counter(head: &str) -> String {
    let Some((label, tail)) = head.rsplit_once(" · ") else {
        return head.to_string();
    };
    let is_duration = |part: &str| {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && part != digits
    };
    if tail.split(' ').all(is_duration) {
        label.to_string()
    } else {
        head.to_string()
    }
}

/// A block of the page with its key.
pub(super) struct Cand<'a> {
    pub block: &'a Block,
    pub key: Key,
}

impl<'a> Cand<'a> {
    /// With the call keys of a running tool.
    pub fn keyed(block: &'a Block, calls: super::CallKey) -> Self {
        let mut cand = Self::new(block);
        if block.kind == BlockKind::Tool(ToolState::Running) {
            cand.key.calls = calls(&block.text);
        }
        cand
    }

    pub fn new(block: &'a Block) -> Self {
        Self {
            block,
            key: Key::of(block),
        }
    }
}

pub(super) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Same kind and same collapsed text.
pub(super) fn equal(old: (&Block, &Key), new: (&Block, &Key)) -> bool {
    old.0.kind == new.0.kind && old.1.norm == new.1.norm
}

/// `new` is the block `old` of the previous page, possibly changed in place: a tool whose
/// call is the same (grey to green, result rows), or a text that grew or was cut shorter.
pub(super) fn same_block(old: (&Block, &Key), new: (&Block, &Key)) -> bool {
    if equal(old, new) {
        return true;
    }
    match (old.0.kind, new.0.kind) {
        (BlockKind::Tool(_), BlockKind::Tool(_)) => old.1.head == new.1.head,
        (a, b) if a == b && !matches!(a, BlockKind::Unknown | BlockKind::Cut) => {
            let (short, long) = if old.1.norm.len() <= new.1.norm.len() {
                (&old.1.norm, &new.1.norm)
            } else {
                (&new.1.norm, &old.1.norm)
            };
            !short.is_empty() && long.starts_with(short.as_str())
        }
        _ => false,
    }
}

/// Rows that occur exactly once in `old` and once in `new`.
fn unique_rows(rows: &[&str], old: &[&str], new: &[&str]) -> usize {
    let once =
        |all: &[&str], row: &str| all.iter().filter(|r| collapse(r) == collapse(row)).count() == 1;
    rows.iter()
        .filter(|r| !r.trim().is_empty() && once(old, r) && once(new, r))
        .count()
}

/// Known text plus the rows of `cut` that go beyond it. The last rows of the known text must
/// be the first rows of `cut` in one way only, and at least 2 of the overlap rows must be
/// non-blank and not repeated anywhere else in either text, else it is no anchor.
pub(super) fn stitch(known: &str, cut: &str) -> Option<String> {
    let (old, new): (Vec<&str>, Vec<&str>) = (known.lines().collect(), cut.lines().collect());
    let same = |k: usize| {
        let overlap = &old[old.len() - k..];
        overlap
            .iter()
            .zip(&new[..k])
            .all(|(a, b)| collapse(a) == collapse(b))
    };
    let fits: Vec<usize> = (1..=old.len().min(new.len()))
        .filter(|&k| same(k))
        .collect();
    let [k] = fits[..] else {
        return None;
    };
    if unique_rows(&old[old.len() - k..], &old, &new) < 2 {
        return None;
    }
    let mut text = known.to_string();
    for row in &new[k..] {
        text.push('\n');
        text.push_str(row);
    }
    Some(text)
}

/// The text of a block as a frame shows it, whitespace collapsed and a running counter in the
/// first row of a tool left out: two frames with the same identity are the same version.
pub(super) fn identity(block: &Block) -> String {
    match block.kind {
        BlockKind::Tool(_) => {
            let (first, rest) = block.text.split_once('\n').unwrap_or((&block.text, ""));
            collapse(&format!("{}\n{rest}", without_counter(&collapse(first))))
        }
        _ => collapse(&block.text),
    }
}

/// The rows under the label of a running tool, the command the label stands for.
pub(super) fn running_rows(block: &Block) -> Option<String> {
    if block.kind != BlockKind::Tool(ToolState::Running) {
        return None;
    }
    let (_, rest) = block.text.split_once('\n')?;
    Some(collapse(rest)).filter(|r| !r.is_empty())
}
