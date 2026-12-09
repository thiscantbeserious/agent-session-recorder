//! The row-accounting invariant: no row of a parse goes missing without a named rule.

use super::markers::CHROME_RULES;
use crate::transcript::{BlockKind, Parsed, Row, RowAccount};

/// Checks that every input row has one account and that the blocks hold exactly their rows.
///
/// Runs on every parse in debug builds and in the tests, over fixtures and real recordings.
pub fn check_accounting(rows: &[Row], parsed: &Parsed) -> Result<(), String> {
    if parsed.rows.len() != rows.len() {
        return Err(format!(
            "{} rows in, {} accounts",
            rows.len(),
            parsed.rows.len()
        ));
    }
    let mut per_block = vec![0usize; parsed.blocks.len()];
    for (i, account) in parsed.rows.iter().enumerate() {
        match *account {
            RowAccount::Chrome(rule) => check_rule(rule, &rows[i], i)?,
            RowAccount::InBlock(b) => count(&mut per_block, parsed, b, false, i)?,
            RowAccount::InGap(b) => count(&mut per_block, parsed, b, true, i)?,
        }
    }
    check_lines(parsed, &per_block)
}

fn check_rule(rule: &str, row: &Row, i: usize) -> Result<(), String> {
    if CHROME_RULES.contains(&rule) {
        return Ok(());
    }
    Err(format!(
        "row {i} ({:?}) left out by unknown rule '{rule}'",
        row.text
    ))
}

/// Each block holds exactly the rows accounted to it, one text line per row.
fn check_lines(parsed: &Parsed, per_block: &[usize]) -> Result<(), String> {
    for (b, block) in parsed.blocks.iter().enumerate() {
        let lines = block.text.split('\n').count();
        if per_block[b] != lines {
            return Err(format!(
                "block {b} has {} rows but {lines} text lines",
                per_block[b]
            ));
        }
    }
    Ok(())
}

fn count(
    per_block: &mut [usize],
    parsed: &Parsed,
    b: usize,
    gap: bool,
    row: usize,
) -> Result<(), String> {
    let block = parsed
        .blocks
        .get(b)
        .ok_or(format!("row {row} points at missing block {b}"))?;
    if (block.kind == BlockKind::Unknown) != gap {
        return Err(format!("row {row} is in block {b} with the wrong gap flag"));
    }
    per_block[b] += 1;
    Ok(())
}
