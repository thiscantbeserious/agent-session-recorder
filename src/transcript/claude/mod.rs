//! Everything specific to Claude Code recordings.

mod account;
mod blink;
mod check;
mod check_command;
mod check_missing;
mod check_plan;
mod check_repeat;
mod check_tool;
mod check_words;
mod chrome_table;
mod frame;
mod markers;
mod parse;
mod rows;
mod transcript;

pub use crate::transcript::CheckReport;
pub use account::check_accounting;
pub use check::{check_against, check_against_clock, check_against_full};
pub use markers::CHROME_RULES;
pub use parse::{above_footer, parse_accounted, parse_page_accounted};

use crate::transcript::{Agent, Block, BlockKind, NextEvent, Page, Parsed, Row, RowAccount};

/// The newest Claude Code version the rules were measured on (ADR 3.3).
const NEWEST_TESTED: &str = "2.1.322";

/// Claude Code, as the replay sees it.
/// Rows of text above the footer that count as conversation when no turn marker is on screen.
const IDLE_TEXT_ROWS: usize = 8;

pub struct Claude;

impl Agent for Claude {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    fn program(&self) -> &'static str {
        "claude"
    }

    fn check(
        &self,
        entries: &[crate::transcript::Entry],
        transcript: &str,
        clock: &crate::transcript::Clock,
        widths: &[usize],
        screen: &str,
    ) -> Result<crate::transcript::CheckReport, String> {
        check_against_clock(entries, transcript, clock, widths, screen)
    }

    fn parse(&self, rows: &[Row]) -> Result<Parsed, String> {
        parse_accounted(rows)
    }

    fn parse_page(&self, rows: &[Row]) -> Result<Page, String> {
        let Some(above) = above_footer(rows) else {
            return Ok(Page::NoFooter);
        };
        // The pill lies over the last row of the conversation, or the one above when a hint row
        // (`2% until auto-compact`, `copied 28 chars to clipboard`) stands under it (ADR 6.3).
        // Words of an answer that say the same higher up are no pill.
        let mut last = above.iter().rev().filter(|r| !r.text.is_empty());
        if last.by_ref().take(2).any(rows::has_new_messages_pill) {
            return Ok(Page::Overlay);
        }
        let parsed = parse_page_accounted(rows)?.ok_or("footer found twice differently")?;
        Ok(Page::Blocks {
            parsed,
            conversation_rows: above.len(),
        })
    }

    fn restore_blinked(&self, rows: &mut [Row], previous: &[Row]) {
        blink::restore_blinked(rows, previous);
    }

    fn call_key(&self, text: &str) -> Vec<String> {
        let first = text.lines().next().unwrap_or_default().trim_start();
        if let Some(done) = rows::finished_form(first) {
            return vec![done];
        }
        // The row is `⎿  $ command` with two spaces or a no-break space after the corner.
        let Some(row) = text.lines().find_map(|l| {
            l.trim_start()
                .strip_prefix('⎿')
                .and_then(|r| r.trim_start_matches(char::is_whitespace).strip_prefix("$ "))
        }) else {
            return Vec::new();
        };
        let key: String = row
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(40)
            .collect();
        // The finished call is drawn as `Bash(command)`, or folded into a group row that shows
        // no command.
        let mut keys = vec!["shell command".to_string()];
        if key.len() >= 12 {
            keys.insert(0, key);
        }
        keys
    }

    fn call_count(&self, head: &str) -> Option<u32> {
        rows::shell_count(head)
    }

    fn chrome_rule(&self, text: &str) -> Option<&'static str> {
        let rows: Vec<Row> = text
            .lines()
            .map(|l| Row::new(l, Default::default()))
            .collect();
        let parsed = parse_accounted(&rows).ok()?;
        let mut rules = parsed.rows.iter().filter_map(|a| match a {
            RowAccount::Chrome(rule) if *rule != markers::BLANK => Some(*rule),
            RowAccount::Chrome(_) => None,
            _ => Some(""),
        });
        let first = rules.next()?;
        (!first.is_empty() && rules.all(|r| r == first)).then_some(first)
    }

    fn drawn_forms(&self, rows: &[Row]) -> Vec<Option<&'static str>> {
        rows.iter().map(chrome_table::drawn_form).collect()
    }

    fn end_rows<'a>(&self, rows: &'a [Row]) -> &'a [Row] {
        above_footer(rows).unwrap_or(rows)
    }

    /// The pill alone on its row goes. A row it lies over keeps its visible text: dropping it
    /// could drop a prompt that only quotes the words.
    fn overlay_rows(&self, rows: &[Row]) -> Vec<Row> {
        rows.iter()
            .filter(|r| !rows::is_pill_only(r))
            .cloned()
            .collect()
    }

    fn hidden_row(&self, row: &Row) -> bool {
        rows::is_pill_only(row) || rows::is_clipboard_toast(row) || markers::is_sticky_prompt(row)
    }

    fn drawn_over(&self, row: &Row) -> Option<(String, String)> {
        rows::around_pill(row)
    }

    fn frame_complete(&self, data: &str, next: Option<&NextEvent>, height: usize) -> bool {
        frame::frame_complete(data, next, height)
    }

    fn single_park(&self, data: &str, next: Option<&NextEvent>, height: usize) -> bool {
        frame::single_park(data, next, height)
    }

    fn panel_focus(&self, rows: &[Row]) -> bool {
        // The hint stands right below the bottom rule of the input box: a conversation row that
        // starts the same way is no panel.
        rows.windows(2)
            .any(|w| parse::is_rule(&w[0]) && rows::is_panel_hint(&w[1].text))
    }

    fn is_resume(&self, block: &Block) -> bool {
        block.kind == BlockKind::User
            && (block.text == "/resume" || block.text.starts_with("/resume "))
    }

    fn mentions_resume(&self, data: &str) -> bool {
        data.contains("Resuming")
    }

    fn is_resuming(&self, rows: &[Row]) -> bool {
        rows.iter().any(|r| rows::is_resuming_spinner(&r.text))
    }

    fn input_empty(&self, rows: &[Row]) -> bool {
        parse::above_footer(rows).is_some_and(|above| {
            let box_empty = rows[above.len()..].iter().any(|r| {
                r.text
                    .trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}')
                    == "❯"
            });
            box_empty && !rows.iter().any(|r| rows::is_spinner(&r.text))
        })
    }

    fn input_idle(&self, rows: &[Row]) -> bool {
        let Some(above) = parse::above_footer(rows) else {
            return false;
        };
        let box_empty = rows[above.len()..].iter().any(|r| {
            r.text
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}')
                == "❯"
        });
        let running = rows.iter().any(|r| rows::is_spinner(&r.text));
        // Conversation is on screen: a turn marker, or a screen of text whose markers scrolled
        // past the top. A startup banner alone is not.
        let marker =
            |r: &Row| r.text.starts_with(markers::DOT) || r.text.starts_with(markers::PROMPT);
        let text_rows = above.iter().filter(|r| !r.text.is_empty()).count();
        let conversation = above.iter().any(marker) || text_rows >= IDLE_TEXT_ROWS;
        box_empty && !running && conversation
    }

    fn input_text(&self, rows: &[Row]) -> Option<String> {
        let above = parse::above_footer(rows)?;
        // The footer is a rule, the input box, a rule.
        let boxed = rows.get(above.len() + 1)?;
        let text = boxed
            .text
            .strip_prefix(markers::PROMPT)?
            .trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}');
        let placeholder = text == "Press up to edit queued messages";
        Some(if placeholder {
            String::new()
        } else {
            text.to_string()
        })
    }

    fn turn_clock(&self, rows: &[Row]) -> Option<u64> {
        rows.iter().find_map(|r| rows::spinner_clock(&r.text))
    }

    fn version(&self, rows: &[Row]) -> Option<String> {
        rows.iter().find_map(|r| rows::banner_version(&r.text))
    }

    fn grey_prompts_are_queued(&self, version: &str) -> bool {
        // Measured on the 35 archive recordings, 2026-12-09: zero idle-submitted prompts with
        // grey text in 2.1.309 (456) and 2.1.322 (651, one typed during a compaction).
        matches!(version, "2.1.309" | "2.1.322")
    }

    fn shows_submitted_prompt(&self, rows: &[Row]) -> bool {
        rows.iter().any(rows::is_submitted_white)
    }

    fn newest_tested(&self) -> &'static str {
        NEWEST_TESTED
    }

    fn resumes_at_start(&self, command: &str) -> bool {
        command
            .split_whitespace()
            .any(|a| a == "--resume" || a == "--continue")
    }
}
