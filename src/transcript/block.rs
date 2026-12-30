//! Rows and blocks, the agent-neutral input and output of a parser.

use crate::terminal::{Cell, CellStyle, Color};

/// One screen row: its text, the style of its first visible cell, of the one after it and of
/// its last one.
#[derive(Debug, Clone)]
pub struct Row {
    pub text: String,
    pub first: CellStyle,
    /// The style of its last visible cell, which tells a grey tail from white text.
    pub last: CellStyle,
    /// The text of the cells that have a background colour, trimmed. Empty for plain rows.
    pub shaded: String,
    /// The style of the second visible cell: for a prompt row `❯ text` the first letter of the
    /// text, as the marker has its own colour. Default when a test builds the row by hand.
    pub after_marker: CellStyle,
}

/// Two rows are equal when their text and first style are: page equality must not change with
/// the style of the second cell or the last one, a prompt turning white is no new page.
impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.first == other.first
    }
}

impl Eq for Row {}

impl Row {
    /// `text` loses its trailing spaces, leading spaces stay (they carry the indent).
    pub fn new(text: &str, first: CellStyle) -> Self {
        Self {
            text: text.trim_end().to_string(),
            first,
            last: first,
            shaded: String::new(),
            after_marker: CellStyle::default(),
        }
    }

    /// The same row with the style of its second visible cell set.
    pub fn with_after_marker(mut self, style: CellStyle) -> Self {
        self.after_marker = style;
        self
    }

    pub fn from_cells(cells: &[Cell]) -> Self {
        // The trailing spaces are never copied.
        let end = cells
            .iter()
            .rposition(|c| c.char != ' ' && !c.char.is_whitespace())
            .map_or(0, |i| i + 1);
        let mut text = String::with_capacity(end);
        let mut shaded = String::new();
        // The styles of the first and the second cell that is no space.
        let mut marks = [None; 2];
        let note = |marks: &mut [Option<CellStyle>; 2], c: &Cell| {
            if c.char != ' ' {
                if let Some(slot) = marks.iter_mut().find(|m| m.is_none()) {
                    *slot = Some(c.style);
                }
            }
        };
        for c in &cells[..end] {
            text.push(c.char);
            if !matches!(c.style.bg, Color::Default) {
                shaded.push(c.char);
            }
            note(&mut marks, c);
        }
        // Whitespace other than a space past the end still counts for them.
        for c in &cells[end..] {
            if marks[1].is_some() {
                break;
            }
            note(&mut marks, c);
        }
        let [first, after_marker] = marks.map(Option::unwrap_or_default);
        let last = cells[..end].last().map_or(first, |c| c.style);
        let trimmed = shaded.trim();
        let shaded = if trimmed.len() == shaded.len() {
            shaded
        } else {
            trimmed.to_string()
        };
        Self {
            text,
            first,
            last,
            shaded,
            after_marker,
        }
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
    /// Thinking text the screen marks as such, not text that only looks like an answer.
    Thinking,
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
    /// The text of the prompt is drawn in the grey of a queued message. Only the agent that
    /// measured the colour for its version says so, the replay turns it into `Queued` when the
    /// recording proves the palette (ADR 3.4, decision 55).
    Grey,
    /// Grey text and also taken for queued by its position: queued when the grey is trusted,
    /// else only by position.
    GreyInferred,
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
