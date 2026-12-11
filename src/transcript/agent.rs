//! What the replay needs to know about one agent. A new agent implements this in a sibling
//! folder of `claude/` and gets one match arm in `convert`.

use super::{Block, Parsed, Row};

/// The next event of a recording, for the frame rule.
pub struct NextEvent<'a> {
    pub delay_ms: u64,
    pub data: &'a str,
}

/// A full-screen page, or why it is not read.
pub enum Page {
    NoFooter,
    Overlay,
    /// `conversation_rows` rows above the footer, the footer text changes while typing.
    Blocks {
        parsed: Parsed,
        conversation_rows: usize,
    },
}

pub trait Agent: Sync {
    /// How the agent is called to a person, as in `Claude Code`.
    fn name(&self) -> &'static str;

    /// The program a recording of this agent was started with, as in `claude`.
    fn program(&self) -> &'static str;

    /// Match the turns against the agent's own session transcript (`--check`, ADR 8). `start_ms`
    /// and `end_ms` are the wall clock of the recording.
    fn check(
        &self,
        entries: &[super::Entry],
        transcript: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<super::CheckReport, String>;

    /// The text of a block is chrome by a named rule of the agent, `None` when no rule holds all
    /// of it.
    fn chrome_rule(&self, text: &str) -> Option<&'static str>;

    /// The text that names the call a progress row belongs to (`⎿ $ cmd` of a running shell
    /// call), so a kept block that holds it supersedes the row.
    fn call_key(&self, text: &str) -> Vec<String>;

    /// Blocks of rows that hold no footer, like the rows that scrolled off the screen.
    fn parse(&self, rows: &[Row]) -> Result<Parsed, String>;

    fn parse_page(&self, rows: &[Row]) -> Result<Page, String>;

    /// Puts back what the screen blinks away, using the screen before it (ADR 3.4).
    fn restore_blinked(&self, rows: &mut [Row], previous: &[Row]);

    /// The rows of an inline screen at the end of the recording that count as conversation.
    fn end_rows<'a>(&self, rows: &'a [Row]) -> &'a [Row];

    /// The event completes a drawn frame, so the screen is a page.
    fn frame_complete(&self, data: &str, next: Option<&NextEvent>, height: usize) -> bool;

    /// The block is the user asking to resume a session.
    fn is_resume(&self, block: &Block) -> bool;

    /// A row of the screen says the agent is loading a resumed conversation. Its history is
    /// drawn next.
    fn is_resuming(&self, rows: &[Row]) -> bool;

    /// The input box waits for the user: footer found, input row empty, nothing is running and
    /// conversation is on screen.
    fn input_idle(&self, rows: &[Row]) -> bool;

    /// The output may draw the loading of a resumed conversation. A cheap look at the bytes, so
    /// the screen is only read for it when it can be there.
    fn mentions_resume(&self, data: &str) -> bool;

    /// The text in the input box of the footer, empty when the box is empty or only holds a
    /// placeholder, `None` without a footer. A box that held text and is empty on the next
    /// screen shows a submit.
    fn input_text(&self, rows: &[Row]) -> Option<String>;

    /// The elapsed seconds the working indicator shows, `None` when nothing is working. It
    /// counts up during a turn and starts again at the next one.
    fn turn_clock(&self, rows: &[Row]) -> Option<u64>;

    /// The agent's version from a startup banner among the rows, as `2.1.322`.
    fn version(&self, rows: &[Row]) -> Option<String>;

    /// The newest version this agent's rules were measured on.
    fn newest_tested(&self) -> &'static str;

    /// The recorded command resumes a session at start.
    fn resumes_at_start(&self, command: &str) -> bool;
}
