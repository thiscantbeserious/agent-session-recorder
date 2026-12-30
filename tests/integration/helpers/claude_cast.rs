//! Synthetic casts that draw like Claude Code, inline rows and full-screen frames.
//!
//! No real session text, the colours are the measured ones (ADR 3.4).

use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const RESET: &str = "\x1b[0m";
const USER: &str = "\x1b[38;2;153;153;153m\x1b[48;2;55;55;55m";
const WHITE: &str = "\x1b[38;2;255;255;255m";
const GREEN: &str = "\x1b[38;2;78;186;101m";

/// A recording under construction, events are `[delay, code, data]`.
pub struct Cast {
    cols: u32,
    rows: u32,
    command: String,
    events: Vec<(f64, &'static str, String)>,
}

impl Cast {
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            command: "claude".into(),
            events: Vec::new(),
        }
    }

    pub fn command(mut self, command: &str) -> Self {
        self.command = command.into();
        self
    }

    /// Output `delay` seconds after the previous event.
    pub fn out(&mut self, delay: f64, data: impl Into<String>) -> &mut Self {
        self.events.push((delay, "o", data.into()));
        self
    }

    pub fn resize(&mut self, delay: f64, cols: u32, rows: u32) -> &mut Self {
        self.events.push((delay, "r", format!("{cols}x{rows}")));
        self
    }

    /// Several events with no delay between them, the way large frames arrive.
    pub fn split(&mut self, delay: f64, parts: &[&str]) -> &mut Self {
        for (i, part) in parts.iter().enumerate() {
            self.out(if i == 0 { delay } else { 0.0 }, *part);
        }
        self
    }

    pub fn text(&self) -> String {
        let header = json!({
            "version": 3,
            "term": {"cols": self.cols, "rows": self.rows},
            "timestamp": 1_700_000_000,
            "command": self.command,
        });
        let mut text = format!("{header}\n");
        for (delay, code, data) in &self.events {
            text.push_str(&format!("{}\n", json!([delay, code, data])));
        }
        text
    }

    /// Writes `<dir>/<name>`, gzip when the name ends in `.gz`.
    pub fn write(&self, dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        if name.ends_with(".gz") {
            let mut gz = flate2::write::GzEncoder::new(
                std::fs::File::create(&path).unwrap(),
                flate2::Compression::default(),
            );
            gz.write_all(self.text().as_bytes()).unwrap();
            gz.finish().unwrap();
        } else {
            std::fs::write(&path, self.text()).unwrap();
        }
        path
    }
}

/// A submitted prompt row.
pub fn user(text: &str) -> String {
    format!("{USER}❯ {text}{RESET}\r\n")
}

pub fn answer(text: &str) -> String {
    format!("{WHITE}⏺{RESET} {text}\r\n")
}

/// A finished tool call with one result row.
pub fn tool(call: &str, result: &str) -> String {
    format!("{GREEN}⏺{RESET} {call}\r\n  ⎿  {result}\r\n")
}

pub fn lines(n: usize) -> String {
    "\r\n".repeat(n)
}

fn rule(cols: usize) -> String {
    "─".repeat(cols)
}

/// Rule, input box, rule: the footer of an inline screen, without a final newline.
pub fn footer(cols: usize) -> String {
    format!("{0}\r\n❯ \r\n{0}", rule(cols))
}

/// Cursor home, then every row of a full-screen frame, then the park pair.
/// `conversation` are the rows from the top, the footer sits on the last 4 rows.
pub fn frame(cols: usize, rows: usize, conversation: &[String]) -> String {
    let mut out = String::from("\x1b[H");
    for r in 1..=rows {
        out.push_str(&format!("\x1b[{r};1H\x1b[2K"));
        out.push_str(&row_text(cols, rows, r, conversation));
    }
    out.push_str(&park(rows));
    out
}

fn row_text(cols: usize, rows: usize, r: usize, conversation: &[String]) -> String {
    match rows - r {
        3 => rule(cols),
        2 => "❯ ".into(),
        1 => rule(cols),
        0 => "  ? for shortcuts".into(),
        _ => conversation.get(r - 1).cloned().unwrap_or_default(),
    }
}

/// The cursor parks on the last row, then on the input box.
pub fn park(rows: usize) -> String {
    format!("\x1b[{rows};1H\x1b[{};3H", rows - 2)
}

/// A conversation row of a frame: no trailing newline.
pub fn row(styled: &str) -> String {
    styled.trim_end_matches("\r\n").to_string()
}

/// The rows of several styled snippets, for the conversation of a frame.
pub fn rows(parts: &[String]) -> Vec<String> {
    parts
        .concat()
        .split("\r\n")
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .collect()
}

/// A finished tool call whose output Claude Code did not draw.
pub fn tool_collapsed(call: &str, result: &str) -> String {
    format!("{GREEN}⏺{RESET} {call}\r\n  ⎿  {result} (ctrl+o to expand)\r\n")
}

/// The 3-row startup banner of Claude Code, as drawn inline.
pub fn banner(version: &str) -> String {
    let orange = "\x1b[38;2;215;119;87m";
    let grey = "\x1b[38;2;153;153;153m";
    format!(
        "{orange}▗ ▗   ▖ ▖  Claude Code v{version}{RESET}\r\n{grey}{}z-ai/x · Claude Team{RESET}\r\n{orange} ▘▘   ▝▝   ~/git/x{RESET}\r\n",
        " ".repeat(11)
    )
}
