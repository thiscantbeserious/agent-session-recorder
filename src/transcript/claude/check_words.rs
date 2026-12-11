//! How the words of a drawn answer are found in a transcript text part (ADR 8).
//!
//! Prose keeps its order. A table is drawn either box-drawn or, when too wide, as `Key: value`
//! records between rules. Both read differently from the markdown (wrapped cells interleave, the
//! header words repeat per record), so its words only have to be there, after the text before.

use super::transcript::words;

enum Segment {
    Prose(Vec<String>),
    Table(Vec<String>),
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.chars().count() >= 3 && line.chars().all(|c| c == '─')
}

fn is_box_line(line: &str) -> bool {
    line.trim_start().starts_with(['┌', '├', '└', '│'])
}

/// For each line whether it belongs to a table: a box line, or any line of a paragraph with a
/// rule, or of an indented paragraph that follows one (a cell wrapped over a blank row).
fn table_lines(text: &str) -> Vec<(bool, &str)> {
    let paragraphs: Vec<&str> = text.split("\n\n").collect();
    let ruled: Vec<bool> = paragraphs.iter().map(|p| p.lines().any(is_rule)).collect();
    let indented = |i: usize| paragraphs.get(i).is_some_and(|p| p.starts_with("  "));
    let mut out = Vec::new();
    let mut before = false;
    for (i, paragraph) in paragraphs.iter().enumerate() {
        let after = i + 1 < paragraphs.len() && indented(i + 1) && ruled[i + 1];
        let records = ruled[i] || after || (before && indented(i));
        before = records;
        out.extend(paragraph.lines().map(|l| (records || is_box_line(l), l)));
    }
    out
}

fn segments(text: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    for (table, line) in table_lines(text) {
        let more = words(line);
        match out.last_mut() {
            Some(Segment::Table(w)) if table => w.extend(more),
            Some(Segment::Prose(w)) if !table => w.extend(more),
            _ if table => out.push(Segment::Table(more)),
            _ => out.push(Segment::Prose(more)),
        }
    }
    out
}

/// Each word in order, from `from`. The index after the last one used.
fn in_order(needle: &[String], hay: &[String], from: usize) -> Option<usize> {
    let mut at = from;
    for word in needle {
        at += hay.get(at..)?.iter().position(|h| h == word)? + 1;
    }
    Some(at)
}

/// Each word, anywhere from `from`. The index after the furthest one used.
fn anywhere(needle: &[String], hay: &[String], from: usize) -> Option<usize> {
    let mut end = from;
    for word in needle {
        end = end.max(from + hay.get(from..)?.iter().position(|h| h == word)? + 1);
    }
    Some(end)
}

/// Whether the drawn text says nothing the part does not, in the part's order.
pub(super) fn fits(text: &str, hay: &[String]) -> bool {
    let mut at = 0;
    let mut any = false;
    for segment in segments(text) {
        let found = match &segment {
            Segment::Prose(w) => in_order(w, hay, at),
            Segment::Table(w) => anywhere(w, hay, at),
        };
        match found {
            Some(end) => at = end,
            None => return false,
        }
        any |= match &segment {
            Segment::Prose(w) | Segment::Table(w) => !w.is_empty(),
        };
    }
    any
}
