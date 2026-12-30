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
// The chrome table (decision 66), forms measured 2026-12-30 over the 33 paired recordings.
pub const CLIPBOARD_TOAST: &str = "clipboard-toast";
pub const CLIPBOARD_TOAST_CONFIG: &str = "clipboard-toast-config";
pub const EFFORT_HINT: &str = "effort-hint";
pub const IMAGE_PASTE_HINT: &str = "image-paste-hint";
pub const WAITING_AGENTS: &str = "waiting-agents";
pub const WAITING_WORKFLOWS: &str = "waiting-workflows";
pub const TIP_ROW: &str = "tip-row";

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
    CLIPBOARD_TOAST,
    CLIPBOARD_TOAST_CONFIG,
    EFFORT_HINT,
    IMAGE_PASTE_HINT,
    WAITING_AGENTS,
    WAITING_WORKFLOWS,
    TIP_ROW,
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

/// Folded tool calls, drawn by full-screen Claude Code as `  Called Hubix 6 times, ran 1 shell
/// command` in grey at column 2 after a blank row (ADR 3.4, 6.5).
/// The dialog grey of a permission list row (`1. Yes` …) and its `Esc to cancel · Tab to amend`
/// footer, measured on 0tbzs5j (2.1.76, PLAN 8.19). Never the colour of an answer row.
const DIALOG_GREY: Color = Color::Indexed(246);

const GROUP_GREY: Color = Color::Rgb(153, 153, 153);
/// The same grey in the 256-colour palette (live recordings of Claude Code 2.1.322 in tmux).
const GROUP_GREY_256: Color = Color::Indexed(246);
const GROUP_STARTS: [&str; 2] = ["Called ", "ran "];

/// A row in the dialog grey (Indexed 246). 246 is also the 256-colour grey of tmux answer rows,
/// so the colour alone never decides (PLAN 8.19), see `dialog_rows`.
pub fn is_dialog_row(style: &CellStyle) -> bool {
    style.fg == DIALOG_GREY && style.bg == Color::Default
}

fn is_option_row(text: &str) -> bool {
    let t = text.trim_start();
    let t = t.strip_prefix('❯').map_or(t, str::trim_start);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && t[digits..].starts_with(". ")
}

/// Per row: it sits in a permission dialog left in the scrollback. The block, the rows up to the
/// next blank row, must hold a grey numbered option row (`3. No`) AND the grey `Esc to cancel`
/// footer, in one block or in two blocks right after each other (a blank row between options and
/// footer). An answer can list `1. Yes` `2. No` too, so options alone prove nothing.
pub fn dialog_rows(rows: &[Row]) -> Vec<bool> {
    let mut out = vec![false; rows.len()];
    let grey = |r: &&Row| is_dialog_row(&r.first);
    let has = |block: &[Row], f: fn(&str) -> bool| block.iter().filter(grey).any(|r| f(&r.text));
    let is_footer = |t: &str| t.trim_start().starts_with("Esc to cancel");
    // Blocks split at blank rows, as (start, end, options, footer).
    let mut blocks = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let end = rows[start..]
            .iter()
            .position(|r| r.text.trim().is_empty())
            .map_or(rows.len(), |n| start + n);
        let block = &rows[start..end];
        blocks.push((start, end, has(block, is_option_row), has(block, is_footer)));
        start = end + 1;
    }
    for (n, &(s, e, options, footer)) in blocks.iter().enumerate() {
        if options && footer {
            out[s..e].fill(true);
        }
        // Blank rows between the options and the footer: the footer block opens with its row.
        let split = options && !footer;
        if let Some(&(s2, e2, _, true)) = blocks.get(n + 1).filter(|_| split) {
            if is_footer(&rows[s2].text) && is_dialog_row(&rows[s2].first) {
                out[s..e].fill(true);
                out[s2..e2].fill(true);
            }
        }
    }
    out
}

/// The first cell is the 256-colour grey, the colour of tmux answer rows and of tool groups.
pub fn is_grey_256(style: &CellStyle) -> bool {
    style.fg == GROUP_GREY_256
}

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
