//! The chrome table (ADR 3.4, decision 66): a whole UI row of an exact text, drawn in one
//! measured style at one place, is chrome. Each entry was measured over the 33 paired recordings:
//! one single style, and no Claude transcript entry holds its words, not even once. A form the
//! transcript holds stays out whatever its style (`✻ API error`, `⎿ Interrupted`).
//! `⎿ SessionStart:startup hook error` stays out too: it heads a notice whose next row is no
//! chrome, and taking the head alone moved a shell call from a turn to a gap (measured, 0to8abn).

use super::markers::{
    CLIPBOARD_TOAST, CLIPBOARD_TOAST_CONFIG, CTRL_B_HINT, EFFORT_HINT, IMAGE_PASTE_HINT, TIP_ROW,
    WAITING_AGENTS, WAITING_WORKFLOWS,
};
use super::rows::{first_fg, indent, is_side_hint};
use crate::terminal::Color;
use crate::transcript::Row;

const GREY: Color = Color::Rgb(153, 153, 153);
const TOAST: Color = Color::Rgb(177, 185, 249);
/// Leading spaces from which a row counts as right-aligned (measured 49 to 172).
const RIGHT: usize = 49;

#[derive(Clone, Copy)]
enum Place {
    /// No leading space.
    Column0,
    /// Exactly this many leading spaces.
    Exact(usize),
    /// At least `RIGHT` leading spaces.
    Right,
}

impl Place {
    fn holds(self, n: usize) -> bool {
        match self {
            Place::Column0 => n == 0,
            Place::Exact(k) => n == k,
            Place::Right => n >= RIGHT,
        }
    }
}

struct Form {
    rule: &'static str,
    fg: Color,
    place: Place,
    /// The row text with its white space collapsed to single spaces.
    text: fn(&str) -> bool,
    /// Chrome only while a tool block is running.
    under_running_tool: bool,
    /// The style of the last visible cell, `None` when the form does not pin it. A row of a tool
    /// result starts with the same grey `⎿`, its text decides nothing alone.
    last: Option<Color>,
}

const fn form(rule: &'static str, fg: Color, place: Place, text: fn(&str) -> bool) -> Form {
    Form {
        rule,
        fg,
        place,
        text,
        under_running_tool: false,
        last: None,
    }
}

/// `pre`, digits, `post`, nothing else.
fn counted(text: &str, pre: &str, post: &str) -> bool {
    text.strip_prefix(pre)
        .and_then(|rest| rest.strip_suffix(post))
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

const TOAST_TAIL: &str = " chars to clipboard";
const CONFIG_TAIL: &str = " · disable auto-copy in /config";

const FORMS: &[Form] = &[
    form(CLIPBOARD_TOAST, TOAST, Place::Right, |t| {
        counted(t, "copied ", TOAST_TAIL)
    }),
    form(CLIPBOARD_TOAST_CONFIG, TOAST, Place::Right, |t| {
        t.strip_suffix(CONFIG_TAIL)
            .is_some_and(|t| counted(t, "copied ", TOAST_TAIL))
    }),
    form(EFFORT_HINT, GREY, Place::Right, |t| {
        t.strip_prefix(['●', '◐'])
            .and_then(|r| r.strip_prefix(' '))
            .and_then(|r| r.strip_suffix(" · /effort"))
            .is_some_and(|w| !w.is_empty() && w.chars().all(char::is_alphabetic))
    }),
    form(IMAGE_PASTE_HINT, GREY, Place::Right, |t| {
        t == "Image in clipboard · ctrl+v to paste"
    }),
    form(WAITING_AGENTS, GREY, Place::Column0, |t| {
        counted(t, "✻ Waiting for ", " background agents to finish")
            || counted(t, "✻ Waiting for ", " background agent to finish")
    }),
    form(WAITING_WORKFLOWS, GREY, Place::Column0, |t| {
        counted(t, "✻ Waiting for ", " dynamic workflow to finish")
    }),
    Form {
        last: Some(TOAST),
        ..form(TIP_ROW, GREY, Place::Exact(2), |t| {
            t == "⎿ Tip: Want Claude to teach as it works? · /config outputStyle=explanatory"
        })
    },
    Form {
        under_running_tool: true,
        ..form(CTRL_B_HINT, GREY, Place::Exact(5), |t| {
            t == "(ctrl+b to run in background)"
        })
    },
];

fn find(row: &Row, under_running_tool: bool, only_running: bool) -> Option<&'static str> {
    // The side hint slot keeps its own rule (decision 45), the table adds the rows outside it.
    if is_side_hint(row) {
        return None;
    }
    let fg = first_fg(&row.first)?;
    let n = indent(&row.text);
    let text = row.text.split_whitespace().collect::<Vec<_>>().join(" ");
    FORMS
        .iter()
        .find(|f| {
            f.under_running_tool == only_running
                && f.fg == fg
                && f.place.holds(n)
                && (under_running_tool || !f.under_running_tool)
                && f.last
                    .is_none_or(|c| row.last.fg == c && row.last.bg == Color::Default)
                && (f.text)(&text)
        })
        .map(|f| f.rule)
}

/// The rule of a form the parser leaves out of the blocks: the hint under a running command.
pub fn parse_form(row: &Row, under_running_tool: bool) -> Option<&'static str> {
    find(row, under_running_tool, true)
}

/// The rule of a whole row drawn in the style of a table form. The parser keeps such a row in the
/// blocks, as the ledger aligns on it, the output leaves it out (`Ledger::finish_counted`).
pub fn drawn_form(row: &Row) -> Option<&'static str> {
    find(row, false, false)
}
