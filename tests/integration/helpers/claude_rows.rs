//! Row builders and parse wrappers for the Claude parser tests.

use agr::terminal::{CellStyle, Color};
use agr::transcript::claude::{parse_accounted, parse_page_accounted};
use agr::transcript::{Block, BlockKind, Row};

/// `parse_accounted` runs the row-accounting invariant itself and fails on a broken one.
pub fn parse(rows: &[Row]) -> Vec<Block> {
    parse_accounted(rows).unwrap().blocks
}

pub fn parse_page(rows: &[Row]) -> Option<Vec<Block>> {
    parse_page_accounted(rows).unwrap().map(|p| p.blocks)
}

pub const BG: Color = Color::Rgb(55, 55, 55);

pub fn style(fg: Color, bg: Color) -> CellStyle {
    CellStyle {
        fg,
        bg,
        ..CellStyle::default()
    }
}

pub fn plain(text: &str) -> Row {
    Row::new(text, CellStyle::default())
}

pub fn dot(text: &str, fg: Color) -> Row {
    Row::new(text, style(fg, Color::Default))
}

pub fn white(text: &str) -> Row {
    dot(text, Color::Rgb(255, 255, 255))
}

pub fn user(text: &str) -> Row {
    Row::new(text, style(Color::Rgb(153, 153, 153), BG))
}

pub fn rule() -> Row {
    plain(&"─".repeat(40))
}

pub fn kinds(blocks: &[Block]) -> Vec<(BlockKind, &str)> {
    blocks.iter().map(|b| (b.kind, b.text.as_str())).collect()
}
