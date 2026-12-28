//! How the words of a drawn answer are found in a transcript text part (ADR 8).
//!
//! Prose keeps its order. A table is drawn either box-drawn or, when too wide, as `Key: value`
//! records between rules. Both read differently from the markdown (wrapped cells interleave, the
//! header words repeat per record), so its words only have to be there, after the text before.

use super::transcript::words;

/// A drawn word. `glue` is set on the first word of a row whose row above was as wide as the
/// terminal and in the same paragraph: the terminal may have broken one word between them.
struct Word {
    text: String,
    glue: bool,
}

enum Segment {
    Prose(Vec<Word>),
    Table(Vec<Word>),
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.chars().count() >= 3 && line.chars().all(|c| c == '─')
}

fn is_box_line(line: &str) -> bool {
    line.trim_start().starts_with(['┌', '├', '└', '│'])
}

/// One line of the drawn text.
struct Line<'a> {
    table: bool,
    text: &'a str,
    /// The first line of its paragraph, no blank row above it is skipped over.
    first: bool,
}

/// For each line whether it belongs to a table: a box line, or any line of a paragraph with a
/// rule, or of an indented paragraph that follows one (a cell wrapped over a blank row).
fn table_lines(text: &str) -> Vec<Line<'_>> {
    let paragraphs: Vec<&str> = text.split("\n\n").collect();
    let ruled: Vec<bool> = paragraphs.iter().map(|p| p.lines().any(is_rule)).collect();
    let indented = |i: usize| paragraphs.get(i).is_some_and(|p| p.starts_with("  "));
    let mut out = Vec::new();
    let mut before = false;
    for (i, paragraph) in paragraphs.iter().enumerate() {
        let after = i + 1 < paragraphs.len() && indented(i + 1) && ruled[i + 1];
        let records = ruled[i] || after || (before && indented(i));
        before = records;
        out.extend(paragraph.lines().enumerate().map(|(n, l)| Line {
            table: records || is_box_line(l),
            text: l,
            first: n == 0,
        }));
    }
    out
}

/// The row is as wide as one of the terminal widths the recording had. The 2 columns of the
/// marker or indent are not in the text.
fn is_full(line: &str, widths: &[usize]) -> bool {
    widths.contains(&(line.chars().count() + 2))
}

fn segments(text: &str, widths: &[usize]) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut full = false;
    for line in table_lines(text) {
        let glue = full && !line.first && !line.table;
        full = is_full(line.text, widths);
        let mut more: Vec<Word> = words(line.text)
            .into_iter()
            .map(|text| Word { text, glue: false })
            .collect();
        if let Some(first) = more.first_mut() {
            first.glue = glue;
        }
        match out.last_mut() {
            Some(Segment::Table(w)) if line.table => w.extend(more),
            Some(Segment::Prose(w)) if !line.table => w.extend(more),
            _ if line.table => out.push(Segment::Table(more)),
            _ => out.push(Segment::Prose(more)),
        }
    }
    out
}

/// The longest piece run of a broken word the terminal can make: a word cut at the width twice.
const MAX_PIECES: usize = 3;

/// `needle[k..]` starts with a word of `hay` at or after `from`: the word itself, or with `join`
/// 2 or 3 pieces of it across row breaks at the full width. The hay index after it and the
/// needle words used.
fn find_word(
    needle: &[Word],
    k: usize,
    hay: &[String],
    from: usize,
    join: bool,
) -> Option<(usize, usize)> {
    let pieces = if join { MAX_PIECES } else { 1 };
    for used in 1..=pieces.min(needle.len() - k) {
        if !needle[k + 1..k + used].iter().all(|w| w.glue) {
            break;
        }
        let word: String = needle[k..k + used]
            .iter()
            .map(|w| w.text.as_str())
            .collect();
        if let Some(p) = hay.get(from..)?.iter().position(|h| *h == word) {
            return Some((from + p + 1, used));
        }
    }
    None
}

/// Each word in order, from `from`. The index after the last one used.
fn in_order(needle: &[Word], hay: &[String], from: usize, join: bool) -> Option<usize> {
    let (mut at, mut k) = (from, 0);
    while k < needle.len() {
        let (end, used) = find_word(needle, k, hay, at, join)?;
        (at, k) = (end, k + used);
    }
    Some(at)
}

/// Each word, anywhere from `from`. The index after the furthest one used.
fn anywhere(needle: &[Word], hay: &[String], from: usize, join: bool) -> Option<usize> {
    let (mut end, mut k) = (from, 0);
    while k < needle.len() {
        let (found, used) = find_word(needle, k, hay, from, join)?;
        (end, k) = (end.max(found), k + used);
    }
    Some(end)
}

/// The drawn text split once, to be held against many parts.
pub(super) struct Drawn(Vec<Segment>);

impl Drawn {
    pub(super) fn new(text: &str, widths: &[usize]) -> Self {
        Self(segments(text, widths))
    }

    /// Whether the drawn text says nothing the part does not, in the part's order. `widths` are
    /// the terminal widths of the recording: a word broken at one of them is found in its pieces.
    pub(super) fn fits(&self, hay: &[String]) -> bool {
        // Words the terminal broke at the width only count when the text does not fit without them.
        self.fits_with(hay, false) || self.fits_with(hay, true)
    }

    fn fits_with(&self, hay: &[String], join: bool) -> bool {
        let mut at = 0;
        let mut any = false;
        for segment in &self.0 {
            let found = match segment {
                Segment::Prose(w) => in_order(w, hay, at, join),
                Segment::Table(w) => anywhere(w, hay, at, join),
            };
            match found {
                Some(end) => at = end,
                None => return false,
            }
            any |= match segment {
                Segment::Prose(w) | Segment::Table(w) => !w.is_empty(),
            };
        }
        any
    }
}

/// Whether the drawn gap text holds every word of the item as one unbroken run (R.10.1a). A word
/// the terminal broke at the width is joined from its pieces, the way `find_word` joins them. With
/// today's fit this reads "whole" both ways: a gap that draws a share of the item holds nothing.
pub(super) fn holds_whole(text: &str, widths: &[usize], item: &[String]) -> bool {
    let drawn: Vec<Word> = segments(text, widths)
        .into_iter()
        .flat_map(|s| match s {
            Segment::Prose(w) | Segment::Table(w) => w,
        })
        .collect();
    item.is_empty() || (0..drawn.len()).any(|start| run_at(&drawn, start, item))
}

/// The item words follow each other in `drawn` from `at` on.
fn run_at(drawn: &[Word], mut at: usize, item: &[String]) -> bool {
    item.iter().all(|word| {
        let mut joined = String::new();
        for used in 0..MAX_PIECES {
            match drawn.get(at + used) {
                Some(w) if used == 0 || w.glue => joined.push_str(&w.text),
                _ => return false,
            }
            if joined == *word {
                at += used + 1;
                return true;
            }
        }
        false
    })
}

/// An answer shorter than this may be any words of a thinking block, so it is no answer from it.
const MIN_RUN: usize = 3;

/// Whether the drawn answer is a run of consecutive words of one thinking block (ADR 8, decision
/// 41). It needs `MIN_RUN` words that are exactly the block's words. The first and last drawn word
/// may be cut on top of them: the first ends a word of the block and the last starts one.
pub(super) fn is_answer_run(text: &str, hay: &[String]) -> bool {
    let needle = words(text);
    let n = needle.len();
    n >= MIN_RUN
        && hay.windows(n).any(|w| {
            let whole =
                (n - 2) + usize::from(w[0] == needle[0]) + usize::from(w[n - 1] == needle[n - 1]);
            w[0].ends_with(needle[0].as_str())
                && w[n - 1].starts_with(needle[n - 1].as_str())
                && w[1..n - 1] == needle[1..n - 1]
                && whole >= MIN_RUN
        })
}

/// Whether the drawn thinking text, which the screen proved is thinking, is consecutive whole
/// words of one block.
pub(super) fn is_run(text: &str, hay: &[String]) -> bool {
    let needle = words(text);
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle.as_slice())
}
