//! A frame taller than the terminal is repainted in place (ADR 6.6): the cursor goes home, every
//! row is erased and the last rows of the frame are drawn. The rows above never scroll into the
//! history, so the rows the screen showed before are the ones that left.

use super::Replay;
use crate::transcript::Row;

/// Cursor home and an erase of (nearly) every row in one event.
pub(super) fn is_full_repaint(data: &str, height: usize) -> bool {
    data.contains("\x1b[H") && data.matches("\x1b[2K").count() >= height.saturating_sub(2)
}

fn common_suffix(old: &[String], new: &[String]) -> usize {
    old.iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
}

/// The old rows that are drawn again: at the same place, or all moved up or down by the same
/// number of rows, when the screen scrolled or the frame now shows its top again.
fn kept_rows(old: &[String], new: &[String], end: usize) -> Vec<bool> {
    let same = |i: usize, j: usize| !old[j].is_empty() && new.get(i) == Some(&old[j]);
    let mut kept: Vec<bool> = (0..end).map(|i| same(i, i)).collect();
    let matches = |d: isize| {
        (0..new.len())
            .filter(|&i| {
                i.checked_add_signed(d)
                    .is_some_and(|j| j < end && same(i, j))
            })
            .count()
    };
    let height = new.len() as isize;
    let best = (-height..height)
        .filter(|&d| d != 0)
        .max_by_key(|&d| (matches(d), std::cmp::Reverse(d.abs())));
    if let Some(d) = best.filter(|&d| matches(d) >= 2) {
        for i in 0..new.len() {
            if let Some(j) = i.checked_add_signed(d).filter(|&j| j < end && same(i, j)) {
                kept[j] = true;
            }
        }
    }
    kept
}

/// The old rows that left the screen. The rows after the last one that differs are the input
/// box, they stay. The rows drawn again stay, and so do the rows below the last of those, which
/// are the live region and were never final.
fn rows_left(old: &[String], new: &[String]) -> Vec<usize> {
    if old.iter().all(|r| r.is_empty()) {
        return Vec::new();
    }
    let end = old.len().saturating_sub(common_suffix(old, new));
    let kept = kept_rows(old, new, end);
    let limit = kept.iter().rposition(|k| *k).unwrap_or(end);
    let gone = |i: usize| !old[i].is_empty() && !kept[i];
    let before = |i: usize| (0..i).rev().find(|&j| !old[j].is_empty());
    let after = |i: usize| (i..limit).find(|&j| !old[j].is_empty());
    (0..limit)
        .filter(|&i| {
            let blank_between = before(i).is_some_and(gone) || after(i).is_some_and(gone);
            gone(i) || (old[i].is_empty() && blank_between)
        })
        .collect()
}

impl Replay<'_> {
    /// The screen rows with their times, taken before an event that may repaint.
    pub(super) fn screen_rows(&self) -> Vec<(Row, u64)> {
        (0..self.buf.height())
            .filter_map(|r| self.inline.screen_row(&self.buf, r))
            .collect()
    }

    /// After a full repaint: the rows that left go on as scrolled rows.
    pub(super) fn repainted(&mut self, before: Vec<(Row, u64)>) -> Result<(), String> {
        let text =
            |rows: &[(Row, u64)]| rows.iter().map(|(r, _)| r.text.clone()).collect::<Vec<_>>();
        let after = self.screen_rows();
        let left = rows_left(&text(&before), &text(&after));
        self.report.scrolled_rows += left.len() as u64;
        let rows = before.into_iter().enumerate();
        self.inline
            .pending
            .extend(rows.filter(|(i, _)| left.contains(i)).map(|(_, r)| r));
        self.flush(false)
    }
}

/// A row set less than this long before it is erased was being drawn, not settled.
const SETTLED_MS: u64 = 500;

impl Replay<'_> {
    /// A settled conversation row that is still blank once the event is drawn was erased in
    /// place and never scrolled, what it said goes on as a scrolled row. The input box is no
    /// conversation, and a row drawn again was only updated. Rows that are not kept are counted.
    pub(super) fn keep_erased(&mut self) -> Result<(), String> {
        if self.inline.erased.is_empty() && self.inline.overwritten.is_empty() {
            return Ok(());
        }
        let erased = std::mem::take(&mut self.inline.erased);
        let overwritten = std::mem::take(&mut self.inline.overwritten);
        let screen = self.screen_rows();
        let rows: Vec<Row> = screen.iter().map(|(r, _)| r.clone()).collect();
        let conversation = self.agent.end_rows(&rows).len();
        let settled = |ms: u64| self.now_ms.saturating_sub(ms) >= SETTLED_MS;
        let mut kept = Vec::new();
        let mut unsettled = 0;
        for (r, row, ms) in erased {
            if r >= conversation || !rows[r].text.is_empty() {
                continue;
            }
            if settled(ms) {
                kept.push((row, ms));
            } else {
                unsettled += 1;
            }
        }
        let vanished = overwritten
            .into_iter()
            .filter(|(r, row, ms)| {
                *r < conversation
                    && settled(*ms)
                    && !rows
                        .iter()
                        .any(|shown| shown.text.contains(row.text.trim()))
            })
            .count();
        self.report.erased_unsettled += unsettled;
        self.report.overwritten_vanished += vanished as u64;
        self.report.scrolled_rows += kept.len() as u64;
        let any = !kept.is_empty();
        self.inline.pending.extend(kept);
        if any {
            self.flush(false)?;
        }
        Ok(())
    }
}
