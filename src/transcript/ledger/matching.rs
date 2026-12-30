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
    /// The rule of the agent's chrome table when every row of the block was itself drawn as a
    /// table form on this page (by row, never by text). The output leaves such a block out.
    pub drawn: Option<&'static str>,
}

impl Key {
    pub fn of(block: &Block) -> Self {
        let norm = collapse(&block.text);
        // A text of one row is its own first row.
        let first = if block.text.contains('\n') {
            block.text.lines().next().map(collapse)
        } else {
            Some(norm.clone())
        };
        Self {
            calls: Vec::new(),
            drawn: None,
            head: first
                .map(|head| match block.kind {
                    BlockKind::Tool(_) => without_counter(&head),
                    _ => head,
                })
                .unwrap_or_default(),
            norm,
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

pub(super) use crate::transcript::collapse;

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
            !short.is_empty()
                && (long.starts_with(short.as_str()) || cut_with_ellipsis(short, long))
        }
        _ => false,
    }
}

/// `cut` is the start of `whole` followed by the ellipsis Claude Code draws where it cuts a long
/// prompt.
pub(super) fn cut_with_ellipsis(cut: &str, whole: &str) -> bool {
    cut.strip_suffix('\u{2026}')
        .map(str::trim_end)
        .is_some_and(|stem| !stem.is_empty() && whole.len() > stem.len() && whole.starts_with(stem))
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

/// Two blocks have the same `identity`, each with its key made by `Key::of`: the collapsed text
/// is the identity of anything but a tool, so only tools are collapsed again.
pub(super) fn same_identity(a: (&Block, &Key), b: (&Block, &Key)) -> bool {
    let tool = |block: &Block| matches!(block.kind, BlockKind::Tool(_));
    match (tool(a.0), tool(b.0)) {
        (false, false) => a.1.norm == b.1.norm,
        _ => identity(a.0) == identity(b.0),
    }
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

/// The identity of one screen row, the same rule as `identity`: whitespace collapsed and a
/// trailing running counter left out (decision 30), so a ticking row is one row in two frames.
pub(crate) fn screen_row_identity(text: &str) -> String {
    without_counter(&collapse(text))
}

/// The rows of a tool block, each collapsed, the counter of the first row left out: two frames of
/// one call have the same rows.
pub(super) fn row_identity(block: &Block) -> Vec<String> {
    let mut rows: Vec<String> = block.text.lines().map(collapse).collect();
    if let Some(first) = rows.first_mut() {
        *first = without_counter(first);
    }
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// The base of a block after a page showed it with `new` where it had `old`: a strict prefix is
/// the text un-growing, the block was that text and the rest was something else.
pub(super) fn shrink_base(old: &Key, new: &Key, base: Option<String>) -> Option<String> {
    if !new.norm.is_empty() && new.norm != old.norm && old.norm.starts_with(new.norm.as_str()) {
        Some(new.norm.clone())
    } else {
        base
    }
}

/// An assistant block that un-grew to `base` and is drawn longer again: the paragraphs after the
/// base are cut off when a page drew a tool block with exactly that first row right after the
/// base block (`labels`), a label that blinks, not part of the answer. A paragraph that only equals
/// the head of a tool somewhere else stays. A tail
/// that is no paragraph of its own is part of a sentence and stays.
pub(super) fn cut_to_base(
    block: &Block,
    key: &Key,
    base: &Option<String>,
    labels: &std::collections::HashSet<(String, String)>,
) -> (Block, Key) {
    let Some(base) = base
        .as_deref()
        .filter(|_| block.kind == BlockKind::Assistant)
    else {
        return (block.clone(), key.clone());
    };
    if key.norm == base || !key.norm.starts_with(base) {
        return (block.clone(), key.clone());
    }
    let paragraphs: Vec<&str> = block.text.split("\n\n").collect();
    for k in 1..paragraphs.len() {
        let head = paragraphs[..k].join("\n\n");
        let tail = without_counter(&collapse(&paragraphs[k..].join(" ")));
        // The cut needs the tail to be a row that a tool block showed as its own, with its dot.
        if collapse(&head) == base && labels.contains(&(base.to_string(), tail)) {
            let cut = Block {
                text: head,
                ..block.clone()
            };
            let cut_key = Key::of(&cut);
            return (cut, cut_key);
        }
    }
    (block.clone(), key.clone())
}

/// The rows under the label of a running tool, the command the label stands for.
pub(super) fn running_rows(block: &Block) -> Option<String> {
    if block.kind != BlockKind::Tool(ToolState::Running) {
        return None;
    }
    let (_, rest) = block.text.split_once('\n')?;
    Some(collapse(rest)).filter(|r| !r.is_empty())
}
