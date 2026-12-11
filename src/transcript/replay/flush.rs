//! Turning pending inline rows into blocks for the ledger.

use super::Replay;
use crate::transcript::{Block, Row, RowAccount};

/// The index of the first row of every block.
fn first_rows(accounts: &[RowAccount], blocks: usize) -> Vec<usize> {
    let mut firsts: Vec<usize> = Vec::with_capacity(blocks);
    for (i, account) in accounts.iter().enumerate() {
        if let RowAccount::InBlock(b) | RowAccount::InGap(b) = account {
            if *b == firsts.len() {
                firsts.push(i);
            }
        }
    }
    firsts
}

impl Replay<'_> {
    /// Parses the pending rows. The last block may still grow, so it stays pending unless
    /// `all` is set. Each block goes to the ledger with the time of its first row.
    pub(super) fn flush(&mut self, all: bool) -> Result<(), String> {
        let rows: Vec<Row> = self
            .inline
            .pending
            .iter()
            .map(|(row, _)| row.clone())
            .collect();
        if rows.is_empty() {
            return Ok(());
        }
        self.note_version(&rows);
        let parsed = self.agent.parse(&rows)?;
        let firsts = first_rows(&parsed.rows, parsed.blocks.len());
        let feed = if all {
            parsed.blocks.len()
        } else {
            parsed.blocks.len().saturating_sub(1)
        };
        let keep_from = match (all, firsts.get(feed)) {
            (true, _) => rows.len(),
            (false, Some(first)) => *first,
            // No block yet: keep the last rows, a banner or notice may continue in the next ones.
            (false, None) => rows.len().saturating_sub(6),
        };
        for (block, first) in parsed.blocks.iter().zip(&firsts).take(feed) {
            let time = self.inline.pending[*first].1;
            self.feed_follow(block, time)?;
        }
        self.report.tally(&parsed.rows[..keep_from]);
        self.inline.pending.drain(..keep_from);
        Ok(())
    }

    fn feed_follow(&mut self, block: &Block, time_ms: u64) -> Result<(), String> {
        if block.repeat.is_some() {
            self.ledger.hold(block, time_ms);
        } else {
            self.ledger.follow(std::slice::from_ref(block), time_ms)?;
        }
        self.report.blocks_fed += 1;
        self.look_for_resume();
        Ok(())
    }

    /// A new `/resume` turn starts a redraw burst at the next page.
    pub(super) fn look_for_resume(&mut self) {
        for (block, at_ms) in self.ledger.take_new_timed() {
            if self.agent.is_resume(&block) {
                self.ledger.trigger_redraw_at(at_ms);
            }
        }
    }
}

impl Replay<'_> {
    /// The first banner on screen tells the agent version.
    pub(super) fn note_version(&mut self, rows: &[Row]) {
        if self.report.version.is_none() {
            self.report.version = self.agent.version(rows);
        }
    }
}

impl Replay<'_> {
    /// The screen only has to be read for a resume when a burst is open or the output may draw
    /// the loading row.
    pub(super) fn burst_matters(&self, data: &str) -> bool {
        self.ledger.burst_open() || self.agent.mentions_resume(data)
    }

    /// A frame ended with these rows on screen: a resuming spinner opens a redraw burst, an idle
    /// input box closes it (ADR 6.7).
    pub(super) fn watch_burst(&mut self, rows: &[Row]) {
        if self.agent.is_resuming(rows) {
            self.ledger.trigger_redraw_at(self.now_ms);
        } else if self.agent.input_idle(rows) {
            self.ledger.end_burst(self.now_ms);
        }
    }
}
