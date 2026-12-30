//! Scroll region handlers.
//!
//! Handles CSI sequences for scroll region control:
//! - r: DECSTBM - Set Top and Bottom Margins
//! - S: Scroll Up (pan down)
//! - T: Scroll Down (pan up)
//! - ESC M: Reverse Index

use super::super::performer::TerminalPerformer;
use super::super::types::{Cell, ScreenEvent};

impl TerminalPerformer<'_> {
    /// Handle DECSTBM - Set Top and Bottom Margins (CSI r).
    /// Parameters are 1-indexed, converted to 0-indexed internally.
    /// Parameter 0 means "use default" (1 for top, height for bottom).
    /// After setting, cursor moves to top of scroll region (not absolute row 0).
    pub fn handle_set_scroll_region(&mut self, top: usize, bottom: usize) {
        // Treat 0 as "use default": top defaults to 1, bottom defaults to height
        let effective_top = if top == 0 { 1 } else { top };
        let effective_bottom = if bottom == 0 { self.height } else { bottom };

        // Convert from 1-indexed to 0-indexed
        let new_top = effective_top.saturating_sub(1);
        let new_bottom = effective_bottom
            .saturating_sub(1)
            .min(self.height.saturating_sub(1));

        // Validate: top must be less than bottom, both must be in bounds
        if new_top < new_bottom && new_bottom < self.height {
            self.scroll_top = new_top;
            self.scroll_bottom = new_bottom;
            // Move cursor to top of scroll region (DECSTBM spec)
            *self.cursor_row = self.scroll_top;
            *self.cursor_col = 0;
        }
    }

    /// Handle Scroll Up (CSI S) - pan down.
    /// Scrolls the scroll region up by n lines.
    pub fn handle_scroll_up(&mut self, n: usize) {
        self.scroll_up_region(n);
    }

    /// Handle Scroll Down (CSI T) - pan up.
    /// Scrolls the scroll region down by n lines.
    pub fn handle_scroll_down(&mut self, n: usize) {
        self.scroll_down_region(n);
    }

    /// Handle Reverse Index (ESC M).
    /// Moves cursor up, scrolling the scroll region down if at top.
    pub fn handle_reverse_index(&mut self) {
        if *self.cursor_row > self.scroll_top {
            *self.cursor_row -= 1;
        } else if *self.cursor_row == self.scroll_top {
            // At top of scroll region - scroll the region down
            self.scroll_down_region(1);
        } else {
            // Above scroll region - just move up if possible
            if *self.cursor_row > 0 {
                *self.cursor_row -= 1;
            }
        }
    }
}

impl TerminalPerformer<'_> {
    /// Raise an event when a sink is registered.
    pub(crate) fn emit(&mut self, event: ScreenEvent) {
        if let Some(sink) = self.event_sink.as_mut() {
            sink(event);
        }
    }

    /// Scroll the scroll region up by n lines.
    /// Removes lines from scroll_top and adds empty lines at scroll_bottom.
    pub(crate) fn scroll_up_region(&mut self, n: usize) {
        for _ in 0..n {
            if self.scroll_top < self.height && self.scroll_bottom < self.height {
                // Remove the line at scroll_top
                let line = self.buffer.remove(self.scroll_top);

                let (top, bottom) = (self.scroll_top, self.scroll_bottom);
                self.emit(ScreenEvent::Scrolled {
                    row: line,
                    top,
                    bottom,
                });

                // Insert a new blank line at scroll_bottom
                self.buffer
                    .insert(self.scroll_bottom, vec![Cell::default(); self.width]);
            }
        }
    }

    /// Scroll the scroll region down by n lines.
    /// Removes lines from scroll_bottom and adds empty lines at scroll_top.
    pub(crate) fn scroll_down_region(&mut self, n: usize) {
        for _ in 0..n {
            if self.scroll_top < self.height && self.scroll_bottom < self.height {
                // Remove the line at scroll_bottom
                self.buffer.remove(self.scroll_bottom);
                // Insert a new blank line at scroll_top
                self.buffer
                    .insert(self.scroll_top, vec![Cell::default(); self.width]);
            }
        }
    }

    /// Delete n lines at cursor, scrolling up within scroll region.
    pub(crate) fn delete_lines(&mut self, n: usize) {
        // Only operates if cursor is within scroll region
        if *self.cursor_row >= self.scroll_top && *self.cursor_row <= self.scroll_bottom {
            for _ in 0..n {
                if *self.cursor_row <= self.scroll_bottom {
                    // Remove the line at cursor position
                    self.buffer.remove(*self.cursor_row);
                    // Insert a new blank line at scroll_bottom
                    self.buffer
                        .insert(self.scroll_bottom, vec![Cell::default(); self.width]);
                }
            }
        }
    }

    /// Insert n blank lines at cursor, scrolling down within scroll region.
    pub(crate) fn insert_lines(&mut self, n: usize) {
        // Only operates if cursor is within scroll region
        if *self.cursor_row >= self.scroll_top && *self.cursor_row <= self.scroll_bottom {
            for _ in 0..n {
                if *self.cursor_row <= self.scroll_bottom {
                    // Remove the line at scroll_bottom
                    self.buffer.remove(self.scroll_bottom);
                    // Insert a new blank line at cursor position
                    self.buffer
                        .insert(*self.cursor_row, vec![Cell::default(); self.width]);
                }
            }
        }
    }
}
