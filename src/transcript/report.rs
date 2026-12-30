//! The totals of one conversion, per step and per rule (ADR 7.3). Every count must close.

use super::{Counts, DropLog, RowAccount, ScrollbackDrop, Unshown};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Rows that scrolled off the whole screen and went to the parser.
    pub scrolled_rows: u64,
    /// Ignored: scrolls inside a partial scroll region are layout, not history.
    pub scrolled_partial: u64,
    /// Ignored: rows scrolled inside the alternate screen are layout rows.
    pub scrolled_in_alt: u64,
    /// Screen rows parsed at the end of an inline recording.
    pub end_rows: u64,
    /// Rows of the pages that were parsed.
    pub page_rows: u64,
    pub rows_in_blocks: u64,
    pub rows_in_gaps: u64,
    /// Rows left out, per measured chrome rule.
    pub chrome: BTreeMap<&'static str, u64>,
    pub pages: u64,
    pub pages_parsed: u64,
    /// Times the input box cleared while the working clock started again (a turn start).
    pub turn_starts: u64,
    /// Pages not read, per named rule.
    pub pages_skipped: BTreeMap<&'static str, u64>,
    /// Blocks handed to the ledger.
    pub blocks_fed: u64,
    pub ledger: Counts,
    /// Rows with text the ledger did not keep, per rule, counted every time they were dropped.
    pub lossy: BTreeMap<&'static str, u64>,
    /// The same, only the distinct texts that show nowhere in the output (ADR 7.3).
    pub lossy_unshown: BTreeMap<&'static str, u64>,
    /// Every distinct row text the cast drew, in every frame, for the check to tell what was on
    /// screen.
    pub screen_texts: Vec<String>,
    /// The distinct texts behind `lossy_unshown`, for the debug listing.
    pub unshown_texts: BTreeMap<&'static str, Vec<Unshown>>,
    /// Replaced window blocks by their fate, `uncategorised` ones came out as gaps (decision 40).
    pub dropped: BTreeMap<String, u64>,
    /// Every drop of every dropped text, for the gate listing (report only).
    pub drop_log: Vec<DropLog>,
    /// Every replaced window block with its fate and first time, for the gate listing.
    pub fated: Vec<(String, u64, String)>,
    /// Per `fated` row the seq of the first entry of the kept item that holds it (superseded and
    /// collapsed-detail rows), `None` otherwise (report only).
    pub fate_holders: Vec<Option<u64>>,
    /// Per `fated` row the window block id and the row position of a chrome row, `None` for every
    /// other fate.
    pub fate_places: Vec<Option<(String, usize)>>,
    /// Every block copy that left the output as a scroll-back redraw (decision 63).
    pub scrollback_redraw: Vec<ScrollbackDrop>,
    /// Rows erased in place less than 500 ms after they were set, so not kept (ADR 6.6.1).
    pub erased_unsettled: u64,
    /// Settled conversation rows overwritten with other text that shows nowhere else, not kept.
    pub overwritten_vanished: u64,
    /// Full-screen blocks that had three or more different texts, with the last one (ADR 6.4.1).
    pub versioned: Vec<(String, u32)>,
    /// The terminal widths of the recording, the first and every resize, for `--check`.
    pub widths: Vec<usize>,
    /// The agent version of the first startup banner on screen.
    pub version: Option<String>,
}

impl Report {
    /// The listing line of the replaced block `i` (`fated`), for the gate listing.
    pub fn fate_line(&self, i: usize) -> serde_json::Value {
        let (fate, time, text) = &self.fated[i];
        let holder = self.fate_holders.get(i).copied().flatten();
        let place = self.fate_places.get(i).cloned().flatten();
        let mut line = serde_json::json!({"kind": "fate", "fate": fate, "text": text, "time": time, "holder_seq": holder});
        // Only a chrome row has them: every other line stays as it was.
        if let Some((block, row)) = place {
            line["block"] = block.into();
            line["row"] = row.into();
        }
        line
    }

    /// Adds the accounts of parsed rows to the totals.
    pub(super) fn tally(&mut self, accounts: &[RowAccount]) {
        for account in accounts {
            match account {
                RowAccount::InBlock(_) => self.rows_in_blocks += 1,
                RowAccount::InGap(_) => self.rows_in_gaps += 1,
                RowAccount::Chrome(rule) => *self.chrome.entry(rule).or_default() += 1,
            }
        }
    }

    pub(super) fn skip_page(&mut self, rule: &'static str) {
        *self.pages_skipped.entry(rule).or_default() += 1;
    }

    /// Inputs equal outcomes at every step, else the result is wrong.
    pub fn check(&self) -> Result<(), String> {
        let rows_in = self.scrolled_rows + self.end_rows + self.page_rows;
        let rows_out = self.rows_in_blocks + self.rows_in_gaps + self.chrome.values().sum::<u64>();
        if rows_in != rows_out {
            return Err(format!(
                "rows do not close: {rows_in} in, {rows_out} accounted"
            ));
        }
        let pages_out = self.pages_parsed + self.pages_skipped.values().sum::<u64>();
        if self.pages != pages_out {
            return Err(format!(
                "pages do not close: {} in, {pages_out} outcomes",
                self.pages
            ));
        }
        if self.blocks_fed != self.ledger.blocks_in {
            return Err(format!(
                "blocks do not close: {} fed, {} in the ledger",
                self.blocks_fed, self.ledger.blocks_in
            ));
        }
        Ok(())
    }
}
