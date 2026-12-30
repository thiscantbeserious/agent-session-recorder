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

    /// Match the turns against the agent's own session transcript (`--check`, ADR 8). `clock` is
    /// the wall clock of the recording, `widths` the terminal widths it had, `screen` every
    /// distinct row it drew.
    fn check(
        &self,
        entries: &[super::Entry],
        transcript: &str,
        clock: &super::Clock,
        widths: &[usize],
        screen: &str,
    ) -> Result<super::CheckReport, String>;

    /// The text of a block is chrome by a named rule of the agent, `None` when no rule holds all
    /// of it.
    fn chrome_rule(&self, text: &str) -> Option<&'static str>;

    /// Per row of a screen the rule of the agent's chrome table when the row itself is drawn as a
    /// table form (style, place and exact text measured), `None` for every other row. Rows count
    /// by position, never by text.
    fn drawn_forms(&self, _rows: &[super::Row]) -> Vec<Option<&'static str>> {
        Vec::new()
    }

    /// The text that names the call a progress row belongs to (`⎿ $ cmd` of a running shell
    /// call), so a kept block that holds it supersedes the row.
    fn call_key(&self, text: &str) -> Vec<String>;

    /// How many calls the first row of a tool block says ran (`Running 2 shell commands…`), when
    /// it counts them.
    fn call_count(&self, head: &str) -> Option<u32>;

    /// Blocks of rows that hold no footer, like the rows that scrolled off the screen.
    fn parse(&self, rows: &[Row]) -> Result<Parsed, String>;

    fn parse_page(&self, rows: &[Row]) -> Result<Page, String>;

    /// Puts back what the screen blinks away, using the screen before it (ADR 3.4).
    fn restore_blinked(&self, rows: &mut [Row], previous: &[Row]);

    /// The rows of an inline screen at the end of the recording that count as conversation.
    fn end_rows<'a>(&self, rows: &'a [Row]) -> &'a [Row];

    /// The rows of an overlay page without what the agent draws over the conversation alone on a
    /// row (the pill).
    fn overlay_rows(&self, rows: &[Row]) -> Vec<Row>;

    /// The row is drawn over the scrolled conversation at a fixed place and says nothing about
    /// what lies under it (the pill alone on a row, the prompt that stays on top of an answer).
    fn hidden_row(&self, row: &Row) -> bool;

    /// The agent drew something over part of the row (the pill inside a text row), its text is
    /// not what the row said: the row's words before and after the drawing, `None` for a row as
    /// drawn.
    fn drawn_over(&self, row: &Row) -> Option<(String, String)>;

    /// The event completes a drawn frame, so the screen is a page.
    fn frame_complete(&self, data: &str, next: Option<&NextEvent>, height: usize) -> bool;

    /// The event ends a frame with one cursor position only, no park pair (the input cursor is
    /// hidden). It is a page only when the screen says why, see `panel_focus`.
    fn single_park(&self, data: &str, next: Option<&NextEvent>, height: usize) -> bool;

    /// The agents panel has the focus, so the input cursor is hidden and a frame ends with one
    /// park only: such a frame is a complete screen.
    fn panel_focus(&self, rows: &[Row]) -> bool;

    /// The block is the user asking to resume a session.
    fn is_resume(&self, block: &Block) -> bool;

    /// A row of the screen says the agent is loading a resumed conversation. Its history is
    /// drawn next.
    fn is_resuming(&self, rows: &[Row]) -> bool;

    /// The input box waits for the user: footer found, input row empty, nothing is running and
    /// conversation is on screen.
    fn input_idle(&self, rows: &[Row]) -> bool;

    /// The same without the conversation: a banner and an empty input box. A resumed session that
    /// has no history ends up on such a screen.
    fn input_empty(&self, rows: &[Row]) -> bool;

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

    /// The grey text of a prompt row means a queued message in this version, measured with no
    /// counterexample (ADR 3.4, decision 55). An unmeasured version uses the other marks.
    fn grey_prompts_are_queued(&self, version: &str) -> bool;

    /// A prompt row among the rows is drawn the way a submitted prompt is, which proves that the
    /// recording uses the palette the grey rule was measured on.
    fn shows_submitted_prompt(&self, rows: &[Row]) -> bool;

    /// The recorded command resumes a session at start.
    fn resumes_at_start(&self, command: &str) -> bool;
}
