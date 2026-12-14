//! Marker glyphs and their colours, the one place a Claude Code look change is edited.
//!
//! Colours measured 2026-12-03: Claude Code v2.1.322 full-screen (ADR 3.4), inline
//! recordings of Feb (256-colour palette) and Apr to Aug (RGB, user prompt grey on dark).

use crate::terminal::{CellStyle, Color};
use crate::transcript::{Row, ToolState};

pub const DOT: char = '⏺';
pub const PROMPT: char = '❯';
pub const RESULT: char = '⎿';
pub const RULE: char = '─';

// Chrome rules, each from a measured style (ADR 3.4) or a decision (ADR 12.3, row table 6.5).
pub const QUEUED: &str = "queued-message";
pub const SLASH_MENU: &str = "slash-menu";
pub const NOTICE: &str = "system-notice";
pub const LOCAL_OUTPUT: &str = "local-command-output";
pub const BLANK: &str = "blank-row";
pub const FOOTER: &str = "footer";
// Stage 5b, shapes measured 2026-12-03 and cited in ADR 3.4 (stage 5b table).
pub const SPINNER: &str = "spinner";
pub const TIMING: &str = "timing";
pub const STATUS: &str = "status";
pub const SIDE_HINT: &str = "side-hint";
pub const BANNER: &str = "banner";
pub const WARNING: &str = "warning-notice";
pub const SEND_HINT: &str = "send-hint";
pub const CTRL_B_HINT: &str = "ctrl-b-hint";
pub const USAGE_CREDITS_HINT: &str = "usage-credits-hint";
pub const TASK_STILL_RUNNING: &str = "task-still-running";
pub const AGENTS_STOPPED: &str = "agents-stopped";
pub const ORG_CONFIG: &str = "org-config";
pub const HOOK_TIMEOUT_NOTE: &str = "hook-timeout-note";
pub const THOUGHT: &str = "thought";
pub const THINKING_SUMMARY: &str = "thinking-summary";
pub const NEW_TASK_HINT: &str = "new-task-hint";
pub const PILL: &str = "new-messages-pill";

/// The only names a `RowAccount::Chrome` may carry.
pub const CHROME_RULES: &[&str] = &[
    QUEUED,
    SLASH_MENU,
    NOTICE,
    LOCAL_OUTPUT,
    BLANK,
    FOOTER,
    SPINNER,
    TIMING,
    STATUS,
    SIDE_HINT,
    BANNER,
    WARNING,
    SEND_HINT,
    CTRL_B_HINT,
    USAGE_CREDITS_HINT,
    TASK_STILL_RUNNING,
    AGENTS_STOPPED,
    ORG_CONFIG,
    HOOK_TIMEOUT_NOTE,
    THOUGHT,
    THINKING_SUMMARY,
    NEW_TASK_HINT,
    PILL,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    User,
    Assistant,
    Tool(ToolState),
    /// Left out, the name is the measured rule (see `CHROME_RULES`).
    Chrome(&'static str),
    /// Slash command menu row, chrome only when the prompt glyph is indented.
    Menu,
}

/// `fg` of `None` matches any foreground.
struct Marker {
    glyph: char,
    fg: Option<Color>,
    bg: Color,
    class: Class,
}

const DARK: Color = Color::Rgb(55, 55, 55);
const DARK_256: Color = Color::Indexed(237);
const D: Color = Color::Default;

const fn m(glyph: char, fg: Option<Color>, bg: Color, class: Class) -> Marker {
    Marker {
        glyph,
        fg,
        bg,
        class,
    }
}

const fn dot(fg: Color, class: Class) -> Marker {
    m(DOT, Some(fg), D, class)
}

const fn prompt(fg: Color, class: Class) -> Marker {
    m(PROMPT, Some(fg), D, class)
}

const TABLE: &[Marker] = &[
    m(PROMPT, None, DARK, Class::User),
    m(PROMPT, None, DARK_256, Class::User),
    // Measured chrome only (ADR 3.4). Any other prompt style stays unknown.
    prompt(Color::Rgb(255, 255, 255), Class::Chrome(QUEUED)),
    prompt(Color::Rgb(177, 185, 249), Class::Menu),
    // The 256-colour twin, measured on live recordings of Claude Code 2.1.322 in tmux.
    prompt(Color::Indexed(153), Class::Menu),
    dot(Color::Rgb(255, 255, 255), Class::Assistant),
    dot(Color::Indexed(231), Class::Assistant),
    dot(Color::Rgb(78, 186, 101), Class::Tool(ToolState::Done)),
    dot(Color::Indexed(114), Class::Tool(ToolState::Done)),
    dot(Color::Rgb(255, 107, 128), Class::Tool(ToolState::Failed)),
    dot(Color::Indexed(211), Class::Tool(ToolState::Failed)),
    dot(Color::Rgb(153, 153, 153), Class::Tool(ToolState::Running)),
    dot(Color::Indexed(246), Class::Tool(ToolState::Running)),
    // System notice, left out as chrome (ADR 12.3).
    dot(Color::Rgb(255, 193, 7), Class::Chrome(NOTICE)),
];

/// The class of a marker glyph in this style, `None` for a style not in the table.
pub fn classify(glyph: char, style: &CellStyle) -> Option<Class> {
    TABLE
        .iter()
        .find(|t| t.glyph == glyph && t.bg == style.bg && t.fg.is_none_or(|fg| fg == style.fg))
        .map(|t| t.class)
}

/// Folded tool calls, drawn by full-screen Claude Code as `  Called Slack 6 times, ran 1 shell
/// command` in grey at column 2 after a blank row (ADR 3.4, 6.5).
const GROUP_GREY: Color = Color::Rgb(153, 153, 153);
/// The same grey in the 256-colour palette (live recordings of Claude Code 2.1.322 in tmux).
const GROUP_GREY_256: Color = Color::Indexed(246);
const GROUP_STARTS: [&str; 2] = ["Called ", "ran "];

/// A row indented by exactly 2 spaces whose first cell is the measured grey.
pub fn is_grey_summary_row(style: &CellStyle, text: &str) -> bool {
    let two_spaces = text.starts_with("  ") && !text[2..].starts_with(' ');
    two_spaces
        && (style.fg == GROUP_GREY || style.fg == GROUP_GREY_256)
        && style.bg == Color::Default
}

/// The grey row after a blank row is a tool group, not a continuation of the block above.
pub fn is_tool_group(text: &str) -> bool {
    let body = text.trim_start();
    GROUP_STARTS.iter().any(|start| body.starts_with(start)) || super::rows::is_counted_group(text)
}

/// The first cell has the background of a submitted prompt (ADR 6.4.1, decision 25).
pub fn is_prompt_bg(style: &CellStyle) -> bool {
    style.bg == DARK || style.bg == DARK_256
}

/// The first row of a page when the view is scrolled inside an answer: the prompt of that answer
/// stays on top, in white (Dec) or `Rgb(80,80,80)` (Nov) on the prompt background. Real prompts
/// of these versions are drawn in grey 153 (measured 2026-12-04 on 35 recordings: this style
/// only ever sat on page row 1).
pub fn is_sticky_prompt(row: &Row) -> bool {
    row.text.starts_with(PROMPT)
        && is_prompt_bg(&row.first)
        && (row.first.fg == Color::Rgb(255, 255, 255) || row.first.fg == Color::Rgb(80, 80, 80))
}
