//! Terminal dump for the A/B no-regression check (`cargo xtask ab-check`).
//!
//! Built as an example against two revisions, so it uses only API that exists on `main`:
//! every scrolled row, then the final screen, all cells with style, resize events applied.

use agr::terminal::{Cell, TerminalBuffer};
use agr::AsciicastFile;
use std::io::{BufWriter, Write};

/// One row as text, the style is written once per run of cells that share it.
fn put_row(out: &mut impl Write, tag: &str, cells: &[Cell]) -> std::io::Result<()> {
    write!(out, "{tag}")?;
    let mut prev = None;
    for cell in cells {
        if prev != Some(cell.style) {
            write!(out, "\u{1}{:?}\u{2}", cell.style)?;
            prev = Some(cell.style);
        }
        write!(out, "{}", cell.char)?;
    }
    writeln!(out)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: ab_term_dump <recording>")?;
    let file = AsciicastFile::parse(&path)?;
    let (cols, rows) = file.terminal_size();
    let mut buf = TerminalBuffer::new(cols as usize, rows as usize);
    let mut out = BufWriter::new(std::io::stdout().lock());
    for event in &file.events {
        if event.is_resize() {
            if let Some((c, r)) = event.parse_resize() {
                buf.resize(c as usize, r as usize);
            }
        } else if event.is_output() {
            let mut scrolled = Vec::new();
            buf.process(&event.data, Some(&mut |row| scrolled.push(row)));
            for row in &scrolled {
                put_row(&mut out, "S ", row)?;
            }
        }
    }
    for r in 0..buf.height() {
        put_row(&mut out, "F ", buf.row(r).unwrap_or(&[]))?;
    }
    writeln!(out, "C {} {}", buf.cursor_row(), buf.cursor_col())?;
    out.flush()?;
    Ok(())
}
