//! Rows and blocks, the agent-neutral input and output of a parser.

use crate::terminal::{Cell, CellStyle};

/// One screen row: its text and the style of its first visible cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub first: CellStyle,
}

impl Row {
    /// `text` loses its trailing spaces, leading spaces stay (they carry the indent).
    pub fn new(text: &str, first: CellStyle) -> Self {
        Self {
            text: text.trim_end().to_string(),
            first,
        }
    }

    pub fn from_cells(cells: &[Cell]) -> Self {
        // One allocation: the trailing spaces are never copied.
        let end = cells
            .iter()
            .rposition(|c| c.char != ' ' && !c.char.is_whitespace())
            .map_or(0, |i| i + 1);
        let text: String = cells[..end].iter().map(|c| c.char).collect();
        let first = cells
            .iter()
            .find(|c| c.char != ' ')
            .map(|c| c.style)
            .unwrap_or_default();
        Self { text, first }
    }
}

/// How far a tool call has come, from the colour of its marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    User,
    Assistant,
    Tool(ToolState),
    /// A marker in a style the parser does not know, `text` keeps the raw rows.
    Unknown,
    /// Continuation rows whose start was never seen.
    Cut,
}

/// Why a prompt block may repeat another prompt. The ledger decides when the conversion ends,
/// only a kept prompt that is its copy lets it go (ADR 3.4, decision 40).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Repeat {
    /// Not submitted yet as far as the screen shows, its delivered copy comes later as its own
    /// prompt.
    Queued,
    /// A copy shown on a page header of a prompt that is kept elsewhere.
    Sticky,
    /// The last prompt above a marker that says something is queued, taken for the queued one
    /// by its position alone, a submitted prompt looks the same.
    Inferred,
}

/// A prompt, an answer or a tool call with its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub text: String,
    /// The agent did not draw the full tool output.
    pub collapsed: bool,
    /// Set on a prompt that may repeat another one, never on other kinds.
    pub repeat: Option<Repeat>,
}

/// Where one input row went. Every row of a parse has exactly one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAccount {
    /// Row of `blocks[i]`, a block that is not `Unknown`.
    InBlock(usize),
    /// Row of `blocks[i]`, an `Unknown` block (a gap later).
    InGap(usize),
    /// Left out by the named measured rule.
    Chrome(&'static str),
}

/// Blocks of one parse and the account of every input row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub blocks: Vec<Block>,
    pub rows: Vec<RowAccount>,
}
