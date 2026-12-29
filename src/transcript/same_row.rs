//! Same-row proof for a row the screen cut with `…` (PLAN R.10.1a, labels H2).

/// One drawn row at its place: the window block it belongs to, its row index in that block and
/// its text as drawn.
#[derive(Debug, Clone, Copy)]
pub struct RowAt<'a> {
    pub block: u64,
    pub row: usize,
    pub text: &'a str,
}

/// Whether the cut row is an earlier frame of the kept row. The proof is the place: the same
/// window block at the same row. The text only checks that the cut row is a truncation of that
/// place (its part before `…` starts the kept row), it never proves anything alone (decision 48).
pub fn same_row(cut: RowAt<'_>, kept: RowAt<'_>) -> bool {
    if cut.block != kept.block || cut.row != kept.row {
        return false;
    }
    match cut.text.strip_suffix('…') {
        Some(shown) => !shown.trim().is_empty() && kept.text.starts_with(shown),
        None => cut.text == kept.text,
    }
}
