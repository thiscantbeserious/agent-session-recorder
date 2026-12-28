//! Inline rows: when each screen row showed its final text (ADR 6.6), and the rows that
//! scrolled off waiting to become blocks.

use crate::terminal::{Cell, TerminalBuffer};
use crate::transcript::Row;

/// A screen row as last seen and the time it was set.
struct Record {
    cells: Vec<Cell>,
    ms: u64,
}

pub(super) struct Inline {
    records: Vec<Record>,
    /// The parser rows of the records, kept in step so the screen is not converted per event.
    pub rows: Vec<Row>,
    /// Rows that scrolled off with their times, not yet turned into blocks.
    pub pending: Vec<(Row, u64)>,
    /// Rows that went blank in place: screen row, what it said and when it was set.
    pub erased: Vec<(usize, Row, u64)>,
    /// Rows overwritten with other text, not a longer or shorter version of it.
    pub overwritten: Vec<(usize, Row, u64)>,
    /// Every distinct row text the screen showed, trimmed (the check tells what was on screen).
    pub seen: std::collections::HashSet<String>,
}

/// One text is the other with more or less at the end: the row grew, or was cut shorter.
fn is_version(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn blank(width: usize) -> Vec<Cell> {
    vec![Cell::default(); width]
}

impl Inline {
    pub fn new(buf: &TerminalBuffer) -> Self {
        let records: Vec<Record> = (0..buf.height())
            .map(|r| Record {
                cells: buf.row(r).map(<[Cell]>::to_vec).unwrap_or_default(),
                ms: 0,
            })
            .collect();
        let rows = records.iter().map(|r| Row::from_cells(&r.cells)).collect();
        Self {
            records,
            rows,
            pending: Vec::new(),
            erased: Vec::new(),
            overwritten: Vec::new(),
            seen: std::collections::HashSet::new(),
        }
    }

    /// The record leaves with its row and a blank one enters at the region bottom, like the
    /// buffer. Returns the time of the scrolled row: its record's when the cells are the same,
    /// else now, it was written and scrolled in one event.
    pub fn scrolled(&mut self, row: &[Cell], top: usize, bottom: usize, now: u64) -> u64 {
        if top >= self.records.len() {
            return now;
        }
        let record = self.records.remove(top);
        self.rows.remove(top);
        let ms = if record.cells == row { record.ms } else { now };
        let at = bottom.min(self.records.len());
        self.records.insert(
            at,
            Record {
                cells: blank(row.len()),
                ms: now,
            },
        );
        self.rows.insert(at, Row::from_cells(&blank(row.len())));
        ms
    }

    /// A row that differs from its record was set by this event.
    pub fn update(&mut self, buf: &mut TerminalBuffer, now: u64) {
        for (r, record) in self.records.iter_mut().enumerate() {
            // A row the buffer did not write since the last call equals its record.
            if !buf.row_changed(r) {
                debug_assert!(buf.row(r).is_none_or(|c| c == record.cells.as_slice()));
                continue;
            }
            match buf.row(r) {
                Some(cells) if cells != record.cells.as_slice() => {
                    let new = Row::from_cells(cells);
                    let old = std::mem::replace(&mut self.rows[r], new);
                    let new = &self.rows[r].text;
                    if !new.is_empty() {
                        self.seen.insert(new.trim().to_string());
                    }
                    if new.is_empty() && !old.text.is_empty() {
                        self.erased.push((r, old, record.ms));
                    } else if !old.text.is_empty() && !is_version(&old.text, new) {
                        self.overwritten.push((r, old, record.ms));
                    }
                    *record = Record {
                        cells: cells.to_vec(),
                        ms: now,
                    };
                }
                _ => {}
            }
        }
        buf.clear_marks();
    }

    /// Like the buffer: content is kept where it fits, the rest is blank.
    pub fn resize(&mut self, width: usize, height: usize, now: u64) {
        let mut records: Vec<Record> = self
            .records
            .drain(..)
            .take(height)
            .map(|rec| {
                let mut cells = rec.cells;
                cells.resize(width, Cell::default());
                Record { cells, ms: rec.ms }
            })
            .collect();
        while records.len() < height {
            records.push(Record {
                cells: blank(width),
                ms: now,
            });
        }
        self.rows = records.iter().map(|r| Row::from_cells(&r.cells)).collect();
        self.records = records;
    }

    /// The screen row as a parser row with the time of its final text.
    pub fn screen_row(&self, buf: &TerminalBuffer, r: usize) -> Option<(Row, u64)> {
        let cells = buf.row(r)?;
        Some((
            Row::from_cells(cells),
            self.records.get(r).map_or(0, |rec| rec.ms),
        ))
    }
}
