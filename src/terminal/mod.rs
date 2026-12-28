//! Virtual terminal emulator module.
//!
//! Provides a VTE-based terminal buffer for replaying asciicast output.
//! Handles ANSI escape sequences and maintains terminal state.
//!
//! This module is designed as a general-purpose VT emulator that can be used
//! by the player, TUI widgets, and future analysis features.

mod grid;
mod handlers;
mod performer;
mod types;

pub use types::{Cell, CellStyle, Color, ScreenEvent, StyledLine};

use std::fmt;
use vte::Parser;

/// A virtual terminal buffer that processes ANSI escape sequences.
///
/// The buffer maintains a 2D grid of cells representing the terminal
/// screen state. It handles cursor movement, line wrapping, colors,
/// and basic ANSI escape sequences.
pub struct TerminalBuffer {
    /// Terminal width in columns
    width: usize,
    /// Terminal height in rows
    height: usize,
    /// The screen buffer - a 2D grid of cells
    buffer: grid::Grid,
    /// Current cursor column (0-indexed)
    cursor_col: usize,
    /// Current cursor row (0-indexed)
    cursor_row: usize,
    /// Current style for new characters
    current_style: CellStyle,
    /// VTE parser for handling ANSI sequences
    parser: Parser,
    /// Saved cursor position (for CSI s/u)
    saved_cursor: Option<(usize, usize)>,
    /// Top margin of scroll region (0-indexed, inclusive)
    scroll_top: usize,
    /// Bottom margin of scroll region (0-indexed, inclusive)
    scroll_bottom: usize,
}

impl TerminalBuffer {
    /// Create a new terminal buffer with the given dimensions.
    pub fn new(width: usize, height: usize) -> Self {
        let buffer = grid::Grid::new(vec![vec![Cell::default(); width]; height]);
        Self {
            width,
            height,
            buffer,
            cursor_col: 0,
            cursor_row: 0,
            current_style: CellStyle::default(),
            parser: Parser::new(),
            saved_cursor: None,
            scroll_top: 0,
            scroll_bottom: height.saturating_sub(1),
        }
    }

    /// Process output data through the terminal emulator.
    ///
    /// This parses ANSI escape sequences and updates the buffer state.
    pub fn process(&mut self, data: &str, scroll_callback: Option<&mut dyn FnMut(Vec<Cell>)>) {
        match scroll_callback {
            Some(cb) => self.process_with_events(data, &mut |event| {
                if let ScreenEvent::Scrolled { row, .. } = event {
                    cb(row);
                }
            }),
            None => self.run(data, None),
        }
    }

    /// Like `process`, but reports every screen event in order.
    pub fn process_with_events(&mut self, data: &str, sink: &mut dyn FnMut(ScreenEvent)) {
        self.run(data, Some(sink));
    }

    fn run<'a>(&'a mut self, data: &str, event_sink: Option<&'a mut dyn FnMut(ScreenEvent)>) {
        let mut perf = performer::TerminalPerformer {
            buffer: &mut self.buffer,
            width: self.width,
            height: self.height,
            cursor_col: &mut self.cursor_col,
            cursor_row: &mut self.cursor_row,
            current_style: &mut self.current_style,
            saved_cursor: &mut self.saved_cursor,
            scroll_top: self.scroll_top,
            scroll_bottom: self.scroll_bottom,
            event_sink,
        };
        self.parser.advance(&mut perf, data.as_bytes());
        // Update scroll region in case it was changed by DECSTBM
        self.scroll_top = perf.scroll_top;
        self.scroll_bottom = perf.scroll_bottom;
    }

    /// Resize the terminal buffer to new dimensions.
    ///
    /// Preserves existing content where possible, truncating or extending
    /// rows/columns as needed. Cursor position is clamped to the new bounds.
    pub fn resize(&mut self, new_width: usize, new_height: usize) {
        // Create new buffer with new dimensions
        let mut new_buffer = vec![vec![Cell::default(); new_width]; new_height];

        // Copy existing content, preserving as much as possible
        for (row_idx, row) in self.buffer.iter().enumerate() {
            if row_idx >= new_height {
                break;
            }
            for (col_idx, cell) in row.iter().enumerate() {
                if col_idx >= new_width {
                    break;
                }
                new_buffer[row_idx][col_idx] = *cell;
            }
        }

        self.buffer = grid::Grid::new(new_buffer);
        self.width = new_width;
        self.height = new_height;

        // Clamp cursor to new bounds
        self.cursor_col = self.cursor_col.min(new_width.saturating_sub(1));
        self.cursor_row = self.cursor_row.min(new_height.saturating_sub(1));

        // Reset scroll region to full screen on resize
        self.scroll_top = 0;
        self.scroll_bottom = new_height.saturating_sub(1);

        // Invalidate saved cursor if it's now out of bounds
        if let Some((row, col)) = self.saved_cursor {
            if row >= new_height || col >= new_width {
                self.saved_cursor = None;
            }
        }
    }

    /// Get the terminal width.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Get the terminal height.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Get the current cursor row (0-indexed).
    pub fn cursor_row(&self) -> usize {
        self.cursor_row
    }

    /// Get the current cursor column (0-indexed).
    pub fn cursor_col(&self) -> usize {
        self.cursor_col
    }

    /// Get styled lines for rendering with color support.
    pub fn styled_lines(&self) -> Vec<StyledLine> {
        self.buffer
            .iter()
            .map(|row| {
                // Trim trailing default cells
                let mut cells: Vec<Cell> = row.clone();
                while cells
                    .last()
                    .map(|c| c.char == ' ' && c.style == CellStyle::default())
                    .unwrap_or(false)
                {
                    cells.pop();
                }
                StyledLine { cells }
            })
            .collect()
    }

    /// Whether the row may have changed since `clear_marks`.
    pub fn row_changed(&self, row_idx: usize) -> bool {
        self.buffer.is_dirty(row_idx)
    }

    /// The rows are as the caller has them now.
    pub fn clear_marks(&mut self) {
        self.buffer.clear_marks();
    }

    /// Get a reference to a specific row's cells (no cloning).
    pub fn row(&self, row_idx: usize) -> Option<&[Cell]> {
        self.buffer.get(row_idx).map(|r| r.as_slice())
    }
}

impl fmt::Display for TerminalBuffer {
    /// Display the current screen content as a string (without colors).
    ///
    /// Returns the visible content with trailing whitespace trimmed from each line.
    /// Empty trailing lines are removed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut lines: Vec<String> = self
            .buffer
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| c.char)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect();

        // Remove empty trailing lines
        while lines.last().map(|s| s.is_empty()).unwrap_or(false) {
            lines.pop();
        }

        write!(f, "{}", lines.join("\n"))
    }
}
