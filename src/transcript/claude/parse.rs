//! Rows to blocks, per the row table of ADR 6.5.
//!
//! Nothing is dropped without a rule: chrome is only what ADR 3.4 and 12.3 measured, every
//! other row that is not part of an open block ends up in an `Unknown` block (a gap later).
//! `Unknown` text is the raw screen rows, marker and indent kept.
//! Every input row gets a `RowAccount`, `check_accounting` proves none is missing.

use super::account::check_accounting;
use super::chrome_table::parse_form;
use super::markers::{
    classify, dialog_rows, is_dialog_row, is_grey_256, is_grey_summary_row, is_prompt_bg,
    is_sticky_prompt, is_tool_group, Class, AGENTS_STOPPED, BANNER, BLANK, DOT, FOOTER,
    HOOK_TIMEOUT_NOTE, LOCAL_OUTPUT, NEW_TASK_HINT, ORG_CONFIG, PILL, PROMPT, RESULT, RULE,
    SEND_HINT, SIDE_HINT, SLASH_MENU, SPINNER, STATUS, TASK_STILL_RUNNING, THINKING_SUMMARY,
    THOUGHT, TIMING, USAGE_CREDITS_HINT, WARNING,
};
use super::rows;
use crate::transcript::{Block, BlockKind, Parsed, Repeat, Row, RowAccount, ToolState};

/// What the rows being read belong to. Chrome is one row, so no rows are stored.
enum Cur {
    Chrome,
    Open(BlockKind, Vec<(usize, String)>),
}

struct Builder {
    /// Per row: part of a permission dialog block, see `markers::dialog_rows`.
    dialog: Vec<bool>,
    done: Vec<Block>,
    cur: Cur,
    account: Vec<Option<RowAccount>>,
    /// The row before was blank.
    prev_blank: bool,
    /// The open block is a tool group, which is always collapsed.
    group: bool,
    /// The row before was a warning notice or one of its continuation rows.
    notice: bool,
    /// Rows that belong to the 3-row startup banner.
    banner: Vec<bool>,
    /// Rows whose last visible cell is grey, the thinking summary tail is.
    grey_end: Vec<bool>,
    /// The open prompt has a row wrapped to column 0.
    col0_prompt: bool,
    /// The row fed last is a dotless running group row (and the one fed before it).
    dotless: Option<usize>,
    dotless_prev: Option<usize>,
    /// The mark the open prompt gets when it closes.
    mark: Option<Repeat>,
    /// The footer shows the queue box.
    box_up: bool,
    /// Per row: the input box stands directly below it, only blank rows between. A box far below
    /// or none in the rows at hand (a page parse has its footer cut off) is no screen evidence.
    box_below: Vec<bool>,
    /// Rows of an inline session: a sticky header can be on any of them, on a page only on the
    /// first.
    inline: bool,
}

/// Blocks of rows that hold no footer, like the rows that scrolled off in an inline session.
///
/// Fails when a row has no account, in every build.
pub fn parse_accounted(rows: &[Row]) -> Result<Parsed, String> {
    parse_rows(rows, false, false, true)
}

/// `queued`: the input box says there are queued messages, so the prompts at the bottom of the
/// conversation are not submitted yet. `sticky`: the first row is the sticky prompt of a page
/// scrolled inside an answer, the rows below it go on a block whose start is not on the page.
fn parse_rows(rows: &[Row], queued: bool, sticky: bool, inline: bool) -> Result<Parsed, String> {
    let mut b = Builder {
        done: Vec::new(),
        cur: Cur::Open(BlockKind::Cut, Vec::new()),
        account: vec![None; rows.len()],
        prev_blank: false,
        group: false,
        notice: false,
        banner: banner_rows(rows),
        grey_end: rows.iter().map(rows::has_grey_end).collect(),
        dialog: dialog_rows(rows),
        col0_prompt: false,
        dotless: None,
        dotless_prev: None,
        mark: None,
        box_up: queued,
        box_below: box_below(rows),
        inline,
    };
    for (i, r) in rows.iter().enumerate() {
        b.feed(i, r);
        if i == 0 && sticky {
            // One row, the rows below go on a block whose start is not on the page.
            b.mark = Some(Repeat::Sticky);
            b.switch(Cur::Open(BlockKind::Cut, Vec::new()));
        }
    }
    b.close();
    if queued {
        b.queue_trailing_prompts();
    }
    let parsed = Parsed {
        blocks: b.done,
        // A row without account names a rule that does not exist, so the check fails on it.
        rows: b
            .account
            .into_iter()
            .map(|a| a.unwrap_or(RowAccount::Chrome("unaccounted")))
            .collect(),
    };
    check_accounting(rows, &parsed)?;
    Ok(parsed)
}

/// Blocks of a screen, the footer rows are chrome. `None` when it has no footer (editor, dialog, pager).
pub fn parse_page_accounted(rows: &[Row]) -> Result<Option<Parsed>, String> {
    let Some(above) = above_footer(rows) else {
        return Ok(None);
    };
    let sticky = above.first().is_some_and(is_sticky_prompt);
    let mut parsed = parse_rows(above, has_queue_box(&rows[above.len()..]), sticky, false)?;
    parsed.rows.resize(rows.len(), RowAccount::Chrome(FOOTER));
    check_accounting(rows, &parsed)?;
    Ok(Some(parsed))
}

/// The rows above the footer, which is the last `rule, input box, rule` triple.
pub fn above_footer(rows: &[Row]) -> Option<&[Row]> {
    let rules: Vec<usize> = (0..rows.len()).filter(|&i| is_rule(&rows[i])).collect();
    let start = rules.windows(2).rev().find_map(|w| {
        let between = &rows[w[0] + 1..w[1]];
        let box_rows = !between.is_empty() && between.iter().all(|r| !r.text.is_empty());
        (box_rows && between[0].text.starts_with(PROMPT)).then_some(w[0])
    })?;
    Some(&rows[..start])
}

/// Per row: the next row that is not blank opens an input box (`rule, box rows, rule`).
fn box_below(rows: &[Row]) -> Vec<bool> {
    let opens_box = |i: usize| {
        is_rule(&rows[i])
            && rows[i + 1..].iter().position(is_rule).is_some_and(|n| {
                let between = &rows[i + 1..i + 1 + n];
                !between.is_empty()
                    && between.iter().all(|r| !r.text.is_empty())
                    && between[0].text.starts_with(PROMPT)
            })
    };
    let mut below = vec![false; rows.len()];
    let mut next_opens = false;
    for i in (0..rows.len()).rev() {
        below[i] = next_opens;
        if !rows[i].text.trim().is_empty() {
            next_opens = opens_box(i);
        }
    }
    below
}

/// The input box of the footer reads `Press up to edit queued messages`.
fn has_queue_box(footer: &[Row]) -> bool {
    footer.get(1).is_some_and(|r| {
        r.text.strip_prefix(PROMPT).map(|t| t.trim()) == Some("Press up to edit queued messages")
    })
}

pub(super) fn is_rule(row: &Row) -> bool {
    (row.text.starts_with(RULE) && row.text.chars().all(|c| c == RULE)) || rows::is_titled_rule(row)
}

/// Marks the rows of every 3-row startup banner, it is chrome only as a whole run.
fn banner_rows(rows: &[Row]) -> Vec<bool> {
    let mut marks = vec![false; rows.len()];
    for start in 0..rows.len().saturating_sub(2) {
        if rows::is_banner(&rows[start..start + 3]) {
            marks[start..start + 3].fill(true);
        }
    }
    marks
}

const MONITOR_EVENT: &str = "Monitor event: ";

/// The interrupt result row, an `Unknown` gap under a tool block (not measured as chrome).
const INTERRUPT_ROW: &str = "⎿  Interrupted · What should Claude do instead?";

/// The interrupt row under a tool, whatever spaces (a no-break one among them) the screen draws.
fn is_interrupted(row: &str) -> bool {
    row.split_whitespace().collect::<Vec<_>>().join(" ")
        == INTERRUPT_ROW
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
}

fn is_interrupt_result(trimmed: &str) -> bool {
    trimmed == INTERRUPT_ROW
}

impl Builder {
    fn feed(&mut self, i: usize, row: &Row) {
        let blank_before = std::mem::replace(&mut self.prev_blank, row.text.is_empty());
        self.dotless_prev = self.dotless.take();
        let in_notice = std::mem::take(&mut self.notice);
        if self.banner[i] {
            return self.chrome(i, BANNER);
        }
        if rows::is_pill_only(row) {
            return self.chrome(i, PILL);
        }
        // The hint under a running command leaves the blocks, a row inside a warning notice keeps
        // its own rule, the notice chain goes on.
        let running = matches!(&self.cur, Cur::Open(BlockKind::Tool(ToolState::Running), _));
        if let Some(rule) = parse_form(row, running).filter(|_| !in_notice) {
            // The block stays open, the row is accounted directly.
            self.account[i] = Some(RowAccount::Chrome(rule));
            return;
        }
        match row.text.chars().next() {
            None => self.blank(i),
            Some(g @ (DOT | PROMPT)) => self.start_marker(i, g, row),
            Some(' ' | '\u{a0}') => self.feed_indented(i, row, blank_before, in_notice),
            Some(_) => self.feed_column_0(i, row, blank_before),
        }
    }

    /// A row at column 0 without a marker: a measured chrome shape, else unknown.
    fn feed_column_0(&mut self, i: usize, row: &Row, blank_before: bool) {
        // Claude Code 2.1.76 wraps a submitted prompt at the screen edge and draws the wrapped
        // rows at column 0 on the prompt background (never indented, see `continues_prompt`).
        // A row with its own `❯` starts a new prompt before this, so the block is open here.
        if !blank_before
            && is_prompt_bg(&row.first)
            && matches!(&self.cur, Cur::Open(BlockKind::User, _))
        {
            self.push_row(i, &row.text);
            self.col0_prompt = true;
            return;
        }
        if rows::is_spinner(&row.text)
            || rows::is_resuming_spinner(&row.text)
            || rows::is_spinner_with_text(&row.text)
            || rows::is_retry_notice(&row.text)
            || rows::is_spinner_tail(&row.text)
        {
            self.chrome(i, SPINNER);
        } else if rows::is_timing(row) {
            self.chrome(i, TIMING);
        } else if rows::is_warning(row) {
            self.chrome(i, WARNING);
            self.notice = true;
        } else if rows::is_full_width_rule(&row.text) {
            self.chrome(i, FOOTER);
        } else if !blank_before && self.in_notification() {
            self.push_row(i, &row.text);
        } else {
            self.switch(open(BlockKind::Unknown, i, &row.text));
        }
    }

    /// The open block is a background task notification, which wraps to column 0.
    fn in_notification(&self) -> bool {
        matches!(&self.cur, Cur::Open(BlockKind::Tool(_), rows) if rows::is_notification_head(&rows[0].1))
    }

    fn blank(&mut self, i: usize) {
        match &mut self.cur {
            Cur::Open(_, rows) => rows.push((i, String::new())),
            Cur::Chrome => self.account[i] = Some(RowAccount::Chrome(BLANK)),
        }
    }

    fn chrome(&mut self, i: usize, rule: &'static str) {
        self.switch(Cur::Chrome);
        self.account[i] = Some(RowAccount::Chrome(rule));
    }

    fn start_marker(&mut self, i: usize, glyph: char, row: &Row) {
        if glyph == DOT && rows::is_spinner_with_text(&row.text) {
            return self.chrome(i, SPINNER);
        }
        let rest = row.text[glyph.len_utf8()..].trim_start();
        match classify(glyph, &row.first) {
            Some(Class::Chrome(rule)) => self.chrome(i, rule),
            Some(Class::User) => {
                self.switch(open(BlockKind::User, i, rest));
                // The text is drawn in the grey of a queued message (decision 55), the replay
                // trusts it only for a version that was measured and a recording that proves it.
                if rows::is_queued_grey(row) {
                    self.mark = Some(Repeat::Grey);
                }
                // The header of a scrolled answer shows the prompt again in a style no submitted
                // prompt has (ADR 6.4.1).
                if self.inline && is_sticky_prompt(row) {
                    self.mark = Some(Repeat::Sticky);
                }
            }
            // A Monitor's task notification is drawn white like an answer (ADR 3.4).
            Some(Class::Assistant) if rest.starts_with(MONITOR_EVENT) => {
                self.switch(open(BlockKind::Tool(ToolState::Done), i, rest))
            }
            Some(Class::Assistant) => self.switch(open(BlockKind::Assistant, i, rest)),
            Some(Class::Tool(ToolState::Running)) if rows::is_task_still_running(rest) => {
                self.chrome(i, TASK_STILL_RUNNING)
            }
            Some(Class::Tool(ToolState::Failed)) if rows::is_agents_stopped(rest) => {
                self.chrome(i, AGENTS_STOPPED)
            }
            Some(Class::Tool(state)) => self.switch(open(BlockKind::Tool(state), i, rest)),
            // A menu-coloured prompt at column 0 is not measured, only the indented row is.
            Some(Class::Menu) | None => self.switch(open(BlockKind::Unknown, i, &row.text)),
        }
    }

    /// The row before `i` is a dotless running group row (set when it was fed).
    fn dotless_above(&self, i: usize) -> bool {
        self.dotless_prev == Some(i.wrapping_sub(1))
    }

    /// Moves the last row of the open answer, the dotless group row, into a running tool block
    /// and goes on with the result row `i` there.
    fn split_dotless_group(&mut self, i: usize, text: &str) {
        let Cur::Open(_, rows) = &mut self.cur else {
            return;
        };
        let Some((at, label)) = rows.pop() else {
            return;
        };
        self.switch(open(BlockKind::Tool(ToolState::Running), at, &label));
        self.push_row(i, text);
    }

    /// The open block is a `Background command "…" completed (exit code n)` notification.
    fn under_background_command(&self) -> bool {
        matches!(&self.cur, Cur::Open(BlockKind::Tool(_), rows)
            if rows[0].1.starts_with("Background command \"") && rows[0].1.contains("completed (exit code "))
    }

    /// The open block ends in the `⎿  You've hit your individual spend limit` row, which may wrap.
    fn under_spend_limit(&self) -> bool {
        let Cur::Open(_, rows) = &self.cur else {
            return false;
        };
        rows.iter()
            .rev()
            .find(|(_, r)| r.starts_with('⎿'))
            .is_some_and(|(_, r)| r.contains("You've hit your individual spend limit"))
    }

    /// Indented chrome shapes, `Some` with the rule name when the row is chrome.
    fn indented_chrome(row: &Row) -> Option<&'static str> {
        if rows::is_status(row) {
            Some(STATUS)
        } else if rows::is_side_hint(row) {
            Some(SIDE_HINT)
        } else if rows::is_usage_warning(row) {
            Some(WARNING)
        } else if rows::is_resuming_spinner(&row.text) {
            Some(SPINNER)
        } else if rows::is_new_task_hint(row) {
            Some(NEW_TASK_HINT)
        } else {
            None
        }
    }

    fn feed_indented(&mut self, i: usize, row: &Row, blank_before: bool, in_notice: bool) {
        let text = row.text.as_str();
        let trimmed = text.trim_start();
        if trimmed.starts_with(PROMPT) && classify(PROMPT, &row.first) == Some(Class::Menu) {
            return self.chrome(i, SLASH_MENU);
        }
        if in_notice && !blank_before && rows::is_warning_continuation(row) {
            self.notice = true;
            return self.chrome(i, WARNING);
        }
        if let Some(rule) = Self::indented_chrome(row) {
            self.notice = rule == WARNING;
            return self.chrome(i, rule);
        }
        if rows::is_send_hint(row) {
            self.account[i] = Some(RowAccount::Chrome(SEND_HINT));
            self.queue_open_prompt();
            return;
        }
        if rows::is_hook_timeout_note(trimmed) && self.under_background_command() {
            self.account[i] = Some(RowAccount::Chrome(HOOK_TIMEOUT_NOTE));
            return;
        }
        if rows::is_usage_credits_hint(row) && self.under_spend_limit() {
            self.account[i] = Some(RowAccount::Chrome(USAGE_CREDITS_HINT));
            return;
        }
        // The dot of a running shell group may have blinked off in the first frame of its row. The
        // text alone proves nothing, an answer can say it. A result row right under it does, see
        // `Some(BlockKind::Assistant) if result_row` below.
        let two_spaces = text.starts_with("  ") && !text[2..].starts_with(' ');
        self.dotless =
            (blank_before && two_spaces && rows::is_running_group_text(trimmed)).then_some(i);
        // A call without text before it draws its group row right under the prompt, no blank row.
        // A slice that starts at the row has no row above it to tell.
        let under_prompt = matches!(self.cur, Cur::Open(BlockKind::User | BlockKind::Cut, _))
            && is_tool_group(text);
        // 256-colour grey 246 is also the colour of answer text in tmux recordings, so a row of it
        // that is no group and no thought, inside an answer, stays answer text only with the input
        // box below it. Status and hint rows stand below the box, with none in sight it is a gap
        // (PLAN 8.19).
        let in_answer = matches!(self.cur, Cur::Open(BlockKind::Assistant, _))
            && is_grey_256(&row.first)
            && self.box_below[i]
            && !is_tool_group(text)
            && !rows::is_thought(text);
        if (blank_before || under_prompt) && is_grey_summary_row(&row.first, text) && !in_answer {
            return self.summary_row(i, text);
        }
        let result_row = trimmed.starts_with(RESULT);
        let kind = match &self.cur {
            Cur::Open(kind, _) => Some(*kind),
            Cur::Chrome => None,
        };
        match kind {
            None => self.switch(open(BlockKind::Unknown, i, text)),
            // A result row under a prompt wrapped to column 0 may be prompt content (an
            // attachment like `⎿  [Image #3]`), no recording proves it chrome: it stays a gap.
            Some(BlockKind::User) if result_row && self.col0_prompt => {
                self.switch(open(BlockKind::Unknown, i, text))
            }
            Some(BlockKind::User) if result_row => self.chrome(i, LOCAL_OUTPUT),
            // A wrapped prompt keeps its background, or is drawn at indent 2 right under it. Any
            // other row is another text, like the stale tail `     hey end` of an earlier line.
            Some(BlockKind::User) if !continues_prompt(row, blank_before, self.col0_prompt) => {
                self.switch(open(BlockKind::Unknown, i, text))
            }
            Some(BlockKind::Tool(_)) if is_interrupt_result(trimmed) => {
                self.switch(open(BlockKind::Unknown, i, text))
            }
            // Permission-dialog rows the redraw left under the answer (PLAN 8.19): after a
            // blank row, the dialog grey is no answer text, the rows become their own Unknown
            // block, so their text stays in a gap.
            Some(BlockKind::Assistant)
                if blank_before && self.dialog[i] && is_dialog_row(&row.first) =>
            {
                self.switch(open(BlockKind::Unknown, i, text))
            }
            Some(BlockKind::Assistant) if result_row && self.dotless_above(i) => {
                // The row above is the group row whose dot blinked off, the answer ends before it.
                self.split_dotless_group(i, text)
            }
            Some(BlockKind::Assistant) if result_row => {
                self.switch(open(BlockKind::Unknown, i, text))
            }
            Some(_) => self.push_row(i, text),
        }
    }

    /// The last prompt of the conversation, with only unknown blocks after it, is marked queued
    /// when the queue box shows: queued messages wait behind the submitted prompt the agent
    /// still works on, which looks the same, so any earlier prompt stays unmarked.
    fn queue_trailing_prompts(&mut self) {
        for block in self.done.iter_mut().rev() {
            match block.kind {
                BlockKind::User => {
                    // The hint already proved this one queued.
                    block.repeat = infer(block.repeat);
                    break;
                }
                BlockKind::Unknown => {}
                _ => break,
            }
        }
    }

    /// The send hint sits under a queued message: the open prompt is marked, the ledger drops it
    /// when its delivered copy shows up.
    fn queue_open_prompt(&mut self) {
        let Cur::Open(BlockKind::User, rows) = &self.cur else {
            return;
        };
        let first = rows[0].0;
        self.mark = Some(Repeat::Queued);
        // The list is proven by the box of the footer, the hint alone proves one prompt.
        if self.box_up {
            self.mark_prompts_above(first);
        }
    }

    /// Prompts right above the queued one, with only blank rows between them, wait in the same
    /// list: the hint stands under the last one only. They look submitted, so they are marked by
    /// position alone.
    fn mark_prompts_above(&mut self, first: usize) {
        let mut at = first;
        loop {
            let mut j = at;
            while j > 0 && self.account[j - 1] == Some(RowAccount::Chrome(BLANK)) {
                j -= 1;
            }
            let Some(RowAccount::InBlock(k)) = j.checked_sub(1).and_then(|r| self.account[r])
            else {
                return;
            };
            let taken = !matches!(self.done[k].repeat, None | Some(Repeat::Grey));
            if self.done[k].kind != BlockKind::User || taken {
                return;
            }
            self.done[k].repeat = infer(self.done[k].repeat);
            at = j - 1;
            while at > 0 && self.account[at - 1] == Some(RowAccount::InBlock(k)) {
                at -= 1;
            }
        }
    }

    /// A grey row after a blank row: a folded tool group, or unknown until measured.
    fn summary_row(&mut self, i: usize, text: &str) {
        if rows::is_thought(text) {
            self.chrome(i, THOUGHT);
        } else if is_tool_group(text) {
            self.switch(open(BlockKind::Tool(ToolState::Done), i, text.trim_start()));
            self.group = true;
        } else {
            self.switch(open(BlockKind::Unknown, i, text));
        }
    }

    /// Add a continuation row, the 2-space indent goes except in `Unknown` blocks.
    fn push_row(&mut self, i: usize, text: &str) {
        if let Cur::Open(kind, rows) = &mut self.cur {
            let body = match kind {
                BlockKind::Unknown => text,
                _ => text.strip_prefix("  ").unwrap_or(text),
            };
            rows.push((i, body.to_string()));
        }
    }

    fn switch(&mut self, next: Cur) {
        self.close();
        self.cur = next;
    }

    fn account_rows(&mut self, kind: BlockKind, rows: &[(usize, String)]) {
        let index = self.done.len();
        let account = match kind {
            BlockKind::Unknown => RowAccount::InGap(index),
            _ => RowAccount::InBlock(index),
        };
        rows.iter()
            .for_each(|(i, _)| self.account[*i] = Some(account));
    }

    /// An assistant block whose last row ends in the grey summary tail is thinking text the screen
    /// proves (ADR 3.4). The tail is chrome, a row of only the tail goes with it.
    fn thinking_summary(&mut self, kind: BlockKind, rows: &mut Vec<(usize, String)>) -> BlockKind {
        let ends = rows
            .last()
            .is_some_and(|(i, r)| rows::ends_thinking_summary(r) && self.grey_end[*i]);
        if kind != BlockKind::Assistant || !ends {
            return kind;
        }
        let (i, last) = rows.pop().expect("checked above");
        let text = rows::without_thinking_tail(&last);
        if text.is_empty() {
            self.account[i] = Some(RowAccount::Chrome(THINKING_SUMMARY));
        } else {
            rows.push((i, text.to_string()));
        }
        BlockKind::Thinking
    }

    fn close(&mut self) {
        let mark = self.mark.take();
        self.col0_prompt = false;
        let Cur::Open(kind, mut rows) = std::mem::replace(&mut self.cur, Cur::Chrome) else {
            return;
        };
        while rows.last().is_some_and(|(_, r)| r.is_empty()) {
            let (i, _) = rows.pop().expect("checked above");
            self.account[i] = Some(RowAccount::Chrome(BLANK));
        }
        if rows.is_empty() {
            return;
        }
        let kind = self.thinking_summary(kind, &mut rows);
        // The organization notice, drawn as a grey tool row that may wrap (decision 45).
        if kind == BlockKind::Tool(ToolState::Running) {
            let text = rows
                .iter()
                .map(|(_, r)| r.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if rows::is_org_config(&text.split_whitespace().collect::<Vec<_>>().join(" ")) {
                rows.iter()
                    .for_each(|(i, _)| self.account[*i] = Some(RowAccount::Chrome(ORG_CONFIG)));
                return;
            }
        }
        // The user interrupted the call, Claude Code keeps the grey dot but nothing runs any more.
        let kind = match kind {
            BlockKind::Tool(ToolState::Running) if rows.iter().any(|(_, r)| is_interrupted(r)) => {
                BlockKind::Tool(ToolState::Done)
            }
            other => other,
        };
        self.account_rows(kind, &rows);
        let group = std::mem::take(&mut self.group);
        let collapsed = group
            || (matches!(kind, BlockKind::Tool(_) | BlockKind::Cut)
                && rows.iter().any(|(_, r)| is_collapsed(r)));
        let text = rows
            .into_iter()
            .map(|(_, r)| r)
            .collect::<Vec<_>>()
            .join("\n");
        self.done.push(Block {
            kind,
            text,
            collapsed,
            repeat: if kind == BlockKind::User { mark } else { None },
        });
    }
}

fn open(kind: BlockKind, i: usize, first: &str) -> Cur {
    Cur::Open(kind, vec![(i, first.to_string())])
}

/// The agent says it did not draw the full output.
fn is_collapsed(row: &str) -> bool {
    let body = row.trim_start_matches(RESULT).trim_start();
    row.contains("(ctrl+o to expand)") || (body.starts_with("… +") && body.contains(" line"))
}

/// A row that goes on with the user prompt above it (ADR 6.4.1, decision 25): a wrapped prompt
/// keeps its background, or is drawn at indent 2 right under it. Any other row is another text.
fn continues_prompt(row: &Row, blank_before: bool, col0_prompt: bool) -> bool {
    // A prompt already wrapped at column 0 has no indent-2 continuation, such a row is output.
    is_prompt_bg(&row.first) || (!col0_prompt && !blank_before && rows::indent(&row.text) == 2)
}

/// The mark of a prompt taken for queued by its position: a grey one keeps its colour proof.
fn infer(repeat: Option<Repeat>) -> Option<Repeat> {
    match repeat {
        None => Some(Repeat::Inferred),
        Some(Repeat::Grey) => Some(Repeat::GreyInferred),
        other => other,
    }
}
