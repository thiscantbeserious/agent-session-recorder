//! Full-screen pages: the screen at a complete frame.

use super::Replay;
use crate::transcript::{Page, Row};

impl Replay<'_> {
    /// A turn starts: the input box held text and is empty now, and the working indicator
    /// starts counting again (it is new, or its clock went down). A message sent while the agent
    /// works clears the box too, but the clock keeps counting up.
    fn note_submit(&mut self, rows: &[Row]) {
        let typed = self
            .agent
            .input_text(rows)
            .is_some_and(|text| !text.is_empty());
        let clock = self.agent.turn_clock(rows);
        let restarted = match (self.clock, clock) {
            (Some(before), Some(now)) => now < before,
            (None, Some(now)) => now == 0,
            _ => false,
        };
        if self.typed && !typed && restarted {
            self.ledger.note_submit();
            self.report.turn_starts += 1;
        }
        self.typed = typed;
        self.clock = clock;
    }

    /// Reads the screen as a page, or skips it by a named rule (ADR 6.3). Every page ends
    /// as exactly one of parsed or skipped.
    pub(super) fn page(&mut self) -> Result<(), String> {
        let mut rows: Vec<Row> = (0..self.buf.height())
            .filter_map(|r| self.buf.row(r))
            .map(Row::from_cells)
            .collect();
        if let Some(previous) = &self.prev_page {
            self.agent.restore_blinked(&mut rows, previous);
        }
        self.note_submit(&rows);
        self.report.pages += 1;
        self.note_version(&rows);
        self.watch_burst(&rows);
        // The conversation above the footer is what the last page had: nothing to parse. Typing in
        // the input box or a spinner changes the screen and not the conversation.
        let conversation = self.agent.end_rows(&rows);
        if conversation.len() < rows.len() && self.prev_page.as_deref() == Some(conversation) {
            self.report.skip_page("same-page");
            self.ledger.repeat_frame();
            return Ok(());
        }
        match self.agent.parse_page(&rows)? {
            Page::NoFooter => self.report.skip_page("no-footer"),
            Page::Overlay => self.report.skip_page("overlay"),
            Page::Blocks {
                parsed,
                conversation_rows,
            } => {
                let conversation = rows[..conversation_rows].to_vec();
                if self.prev_page.as_ref() == Some(&conversation) {
                    self.report.skip_page("same-page");
                    self.ledger.repeat_frame();
                    return Ok(());
                }
                self.prev_page = Some(conversation);
                self.report.pages_parsed += 1;
                self.report.page_rows += rows.len() as u64;
                self.report.tally(&parsed.rows);
                self.report.blocks_fed += parsed.blocks.len() as u64;
                let (held, blocks): (Vec<_>, Vec<_>) = parsed
                    .blocks
                    .iter()
                    .cloned()
                    .partition(|b| b.repeat.is_some());
                held.iter().for_each(|b| self.ledger.hold(b, self.now_ms));
                let agent = self.agent;
                self.ledger
                    .align_keyed(&blocks, self.now_ms, &|text| agent.call_key(text))?;
                self.look_for_resume();
            }
        }
        Ok(())
    }
}
