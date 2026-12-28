//! How a tool turn on screen pairs with the `tool_use` entries of a transcript (ADR 8).

use super::check_command::{compare, Verdict};
use super::rows::{group_finished as finished_form, is_hook_timeout_note};
use super::transcript::{collapse, words, Item};

/// What a tool turn's first row says.
pub(super) enum ToolRow {
    /// `Bash(cargo test…)`
    Plain { name: String, args: String },
    /// `toolhubbed - Resize browser window (MCP)(width: 1440, height: 900)`
    Mcp { server: String, args: String },
    /// `Called Hubix 6 times, ran 1 shell command`
    Group(Group),
    /// `Stop Task` and under it what was stopped, empty while the result is not drawn yet. `cut`
    /// when the screen cut the text with `…`.
    Stop { command: String, cut: bool },
    /// `Dynamic workflow "<description>"`, the description may be cut with `…`.
    Workflow { description: String },
}

#[derive(Default)]
pub(super) struct Group {
    pub servers: Vec<String>,
    /// Calls to the named servers, one when no count is shown.
    pub calls: Option<usize>,
    pub shell: Option<usize>,
    pub listed: Option<usize>,
    pub reads: Option<usize>,
    pub searched: Option<usize>,
}

/// What a call is drawn as when folded into a group row.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Kind {
    Shell,
    Read,
    Search,
    List,
    Mcp,
    /// Drawn as a row of its own, a group never holds it.
    Own,
}

/// The word a heredoc starting at `rest` (`<<EOF`, `<<-'EOF'`) is closed by.
fn heredoc_word(rest: &[char]) -> Option<String> {
    let mut i = 0;
    if rest.get(i) == Some(&'-') {
        i += 1;
    }
    let quote = rest.get(i).copied().filter(|c| matches!(c, '\'' | '"'));
    i += usize::from(quote.is_some());
    let word: String = rest[i..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || **c == '_')
        .collect();
    // A shift such as `$((1<<2))` has no word that starts with a letter.
    word.starts_with(|c: char| c.is_alphabetic() || c == '_')
        .then_some(word)
}

/// The commands of a chain, split at `|`, `;`, `&` and a newline outside quotes. An `&` that
/// belongs to a redirection (`2>&1`, `&> file`) is no separator, the body of a heredoc belongs to
/// its command up to the line of the closing word (probe `kinds`, default and auto mode).
fn command_parts(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut parts = vec![String::new()];
    let mut quote: Option<char> = None;
    let mut heredoc: Option<String> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let redirect = c == '&'
            && ((i > 0 && matches!(chars[i - 1], '>' | '<')) || chars.get(i + 1) == Some(&'>'));
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '<'
                && chars.get(i + 1) == Some(&'<')
                && chars.get(i + 2) != Some(&'<') =>
            {
                heredoc = heredoc_word(&chars[i + 2..]);
            }
            None if c == '\n' && heredoc.is_some() => {
                // The body runs to the line that is the closing word.
                let word = heredoc.take().unwrap_or_default();
                let mut at = i + 1;
                while at < chars.len() {
                    let end = chars[at..]
                        .iter()
                        .position(|c| *c == '\n')
                        .map_or(chars.len(), |n| at + n);
                    let line: String = chars[at..end].iter().collect();
                    at = end + 1;
                    if line.trim() == word {
                        break;
                    }
                }
                parts.push(String::new());
                i = at;
                continue;
            }
            None if matches!(c, '|' | ';' | '&' | '\n') && !redirect => {
                parts.push(String::new());
                i += 1;
                continue;
            }
            _ => {}
        }
        let part = parts.last_mut().expect("one part");
        part.push(c);
        // A backslash outside single quotes keeps the next character from acting.
        if c == '\\' && quote != Some('\'') {
            i += 1;
            part.extend(chars.get(i));
        }
        i += 1;
    }
    parts
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// The commands Claude Code folds into a read, a search or a listing, measured with the live
/// probe `kinds` (ADR 3.4). A pipe or chain is one of them only when every part is. Every other
/// command, `cd` and `echo` included, is drawn as its own `Bash(...)` row, which is a shell call.
fn bash_kind(command: &str) -> Kind {
    let mut found: Vec<Kind> = Vec::new();
    for part in command_parts(command) {
        found.push(match part.split_whitespace().next().unwrap_or_default() {
            "grep" | "rg" | "find" => Kind::Search,
            "cat" | "head" | "tail" | "wc" | "jq" | "awk" | "sort" => Kind::Read,
            "ls" | "tree" => Kind::List,
            _ => return Kind::Shell,
        });
    }
    // A listing wins over a search and a read, a search piped into a read is the search (probe
    // `kinds`).
    [Kind::List, Kind::Search, Kind::Read]
        .into_iter()
        .find(|k| found.contains(k))
        .unwrap_or(Kind::Shell)
}

pub(super) fn kind_of(item: &Item) -> Kind {
    let Item::ToolUse { name, chain, .. } = item else {
        return Kind::Own;
    };
    match name.as_str() {
        "Bash" => bash_kind(chain),
        "Read" | "NotebookRead" => Kind::Read,
        "Grep" | "Glob" | "Search" => Kind::Search,
        "LS" => Kind::List,
        n if mcp_server(n).is_some() => Kind::Mcp,
        _ => Kind::Own,
    }
}

fn clean_args(args: &str) -> String {
    collapse(args.trim().trim_end_matches('…').trim_end_matches("..."))
}

fn parse_group(line: &str) -> Option<Group> {
    let line = line.strip_suffix(" (ctrl+o to expand)").unwrap_or(line);
    let lower = line
        .strip_prefix("Called ")
        .or_else(|| line.strip_prefix("called "));
    let mut group = Group::default();
    let (called, ran) = match lower {
        Some(rest) => match rest.split_once(", ran ") {
            Some((c, r)) => (Some(c), Some(r)),
            None => (Some(rest), None),
        },
        None => (
            None,
            line.strip_prefix("ran ")
                .or_else(|| line.strip_prefix("Ran ")),
        ),
    };
    if let Some(called) = called {
        let (names, n) = match called.rsplit_once(' ') {
            Some((names, "times")) => {
                let (names, n) = names.rsplit_once(' ')?;
                (names, n.parse().ok()?)
            }
            _ => (called, 1),
        };
        group.servers = names.split(", ").map(str::to_string).collect();
        group.calls = Some(n);
    }
    if let Some(ran) = ran {
        let n = ran.split(' ').next()?.parse().ok()?;
        ran.contains("shell command").then_some(())?;
        group.shell = Some(n);
    }
    if lower.is_none() && group.shell.is_none() {
        return parse_clauses(line);
    }
    Some(group)
}

/// The line Claude Code adds under a row when the user interrupted, it is no content of the tool.
const INTERRUPTED: &str = "Interrupted · What should Claude do instead?";

fn parse_stop(text: &str) -> Option<ToolRow> {
    let mut parts = text.split("⎿");
    let head = parts.next()?.trim();
    if head != "Stop Task" {
        return None;
    }
    let body = collapse(parts.next().unwrap_or_default());
    if parts.any(|under| collapse(under) != INTERRUPTED) {
        return None;
    }
    let body = body.strip_suffix(" · stopped").unwrap_or(&body);
    Some(ToolRow::Stop {
        cut: body.ends_with('…'),
        command: clean_args(body),
    })
}

/// `Listed 1 directory`, `Read 2 files`, `Searched for 1 pattern, read 3 files`: the count of each
/// clause.
fn parse_clauses(line: &str) -> Option<Group> {
    let mut group = Group::default();
    let add = |slot: &mut Option<usize>, n: usize| *slot = Some(slot.unwrap_or(0) + n);
    for clause in line.split(", ") {
        let lower = clause.to_lowercase();
        let rest = ["listed ", "read ", "searched for ", "ran "]
            .iter()
            .find_map(|v| lower.strip_prefix(v).map(|r| (*v, r)))?;
        let n: usize = rest.1.split(' ').next()?.parse().ok()?;
        match rest.0 {
            "listed " => add(&mut group.listed, n),
            "ran " => add(&mut group.shell, n),
            "read " => add(&mut group.reads, n),
            _ => add(&mut group.searched, n),
        }
    }
    Some(group)
}

pub(super) fn parse_row(text: &str) -> Option<ToolRow> {
    if let Some(stop) = parse_stop(text) {
        return Some(stop);
    }
    if let Some(rest) = text.trim_start().strip_prefix("Dynamic workflow \"") {
        let shown = rest.split("\n⎿").next().unwrap_or(rest);
        let shown = collapse(shown);
        return Some(ToolRow::Workflow {
            description: shown.trim_end_matches('"').to_string(),
        });
    }
    let line = text.lines().next()?.trim();
    let finished = finished_form(line);
    if let Some(group) = parse_group(finished.as_deref().unwrap_or(line)) {
        return Some(ToolRow::Group(group));
    }
    // A command with several lines (a heredoc) has a head of several rows, up to the one that
    // closes the bracket, before the result rows.
    let spanned = call_head(text);
    let line = spanned.as_str();
    if let Some((head, tail)) = line.split_once(" (MCP)(") {
        let (server, _title) = head.split_once(" - ")?;
        let args = clean_args(tail.strip_suffix(')').unwrap_or(tail));
        return Some(ToolRow::Mcp {
            server: server.trim().to_string(),
            args,
        });
    }
    if let Some(path) = reading_path(text) {
        return Some(ToolRow::Plain {
            name: "Read".to_string(),
            args: path,
        });
    }
    let (name, rest) = line.split_once('(')?;
    let rest = rest.rsplit_once(") ").map_or(
        rest,
        |(inside, tail)| {
            if is_model(tail) {
                inside
            } else {
                rest
            }
        },
    );
    let args = clean_args(rest.strip_suffix(')').unwrap_or(rest));
    // A search query is drawn in quotes.
    let args = match name.trim() {
        "Web Search" => args.trim_matches('"').to_string(),
        _ => args,
    };
    Some(ToolRow::Plain {
        name: name.trim().to_string(),
        args,
    })
}

/// Transcript names for a name shown on screen: `Update` is the `Edit` tool.
fn names_for(screen: &str) -> Vec<&str> {
    match screen {
        "Update" => vec!["Update", "Edit", "MultiEdit", "NotebookEdit"],
        "Search" => vec!["Search", "Grep"],
        "Fetch" => vec!["Fetch", "WebFetch"],
        "Web Search" => vec!["WebSearch"],
        other => vec![other],
    }
}

/// The shown text is in the value. The screen writes the home folder as `~` and cuts a long path
/// in the middle with `…`, so the parts around those only have to follow each other.
fn shown_in(value: &str, shown: &str) -> bool {
    let shown = shown.strip_prefix('~').unwrap_or(shown);
    let mut rest = value;
    for part in shown.split('…').filter(|p| !p.is_empty()) {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

/// Every visible argument is in the input values: the whole text, or each `key: value` value.
pub(super) fn args_in(values: &[String], args: &str) -> bool {
    if args.is_empty() || values.iter().any(|v| shown_in(v, args)) {
        return true;
    }
    args.split(", ").all(|segment| {
        let value = segment.split_once(": ").map_or(segment, |(_, v)| v).trim();
        values.iter().any(|v| shown_in(v, value))
    })
}

/// The notices whose summary is what a notification row says: the row text without its duration.
pub(super) fn notices(items: &[Item], text: &str) -> Vec<usize> {
    // The row may carry a line under it that the notification says too.
    let (shown, under) = match text.split_once("\n⎿") {
        Some((head, under)) => (head, Some(collapse(under))),
        None => (text, None),
    };
    let row = collapse(shown);
    let head = match row.rsplit_once(" · ") {
        Some((head, tail)) if tail.starts_with(|c: char| c.is_ascii_digit()) => head,
        _ => &row,
    };
    // A teammate's result or a monitor event is drawn cut to the width, so the row is the start of
    // the summary.
    let cut = head.trim_end_matches('…').replace(['`', '*'], "");
    // `summary` without its marks starts with `cut`, read without building the text.
    let starts_cut = |summary: &str| {
        let mut plain = summary.chars().filter(|c| !matches!(c, '`' | '*'));
        cut.chars().all(|c| plain.next() == Some(c))
    };
    let squash = |t: &str| t.split_whitespace().collect::<String>();
    let under = under.map(|u| squash(&u));
    // The duration cut also takes a line under the row with it: `finished · 3m ⎿ Resuming agent x`
    // is the summary `finished`. That reading stays, the line under it is not compared then.
    let whole = collapse(text);
    let by_duration = match whole.rsplit_once(" · ") {
        Some((head, tail)) if tail.starts_with(|c: char| c.is_ascii_digit()) => {
            Some(head.to_string())
        }
        _ => None,
    };
    let head_fits = |summary: &str| {
        summary == head
            || (summary.starts_with("Teammate @") && cut.len() > 30 && starts_cut(summary))
            || (summary.starts_with("Monitor event: ")
                && head.ends_with('…')
                && summary.starts_with(&cut)
                && cut.len() > 30)
    };
    // The line under the row is part of the notification the row paired with, no other one.
    let under_fits = |body: &str| under.as_deref().is_none_or(|u| shown_in(&squash(body), u));
    // Two lines the screen draws under a row that no notification says: the hook timeout note
    // under a background command, and the spend limit text when the transcript holds it as an
    // answer.
    let under_line = collapse(text).split_once(" ⎿").map(|(_, u)| u.to_string());
    (0..items.len())
        .filter(|&i| matches!(&items[i], Item::Notice { summary, body, .. } if by_duration.as_deref() == Some(summary) || (head_fits(summary) && (under_is_chrome(items, i, &row, under_line.as_deref()) || under_fits(body)))))
        .collect()
}

const LIMIT_START: &str = "You've hit your individual spend limit";

fn under_is_chrome(items: &[Item], at: usize, row: &str, under: Option<&str>) -> bool {
    let Some(under) = under.map(str::trim) else {
        return false;
    };
    if row.starts_with("Background command ") && is_hook_timeout_note(&format!("⎿  {under}")) {
        return true;
    }
    // The whole text of the answer that follows this notice in the transcript, never its start and
    // never an earlier event with the same text.
    let shown = words(under);
    under.starts_with(LIMIT_START)
        && items[at + 1..]
            .iter()
            .find_map(|i| match i {
                Item::Part { words: w, .. } => Some(*w == shown),
                // Another notice or a typed prompt ends the search, a tool call does not.
                Item::Notice { .. } | Item::Typed { .. } => Some(false),
                _ => None,
            })
            .unwrap_or(false)
}

/// A subagent call is drawn as `<subagent_type>(<description>)`, not as `Agent(...)`.
fn is_agent_call(name: &str, values: &[String], shown: &str) -> bool {
    matches!(name, "Agent" | "Task") && values.iter().any(|v| v == shown)
}

/// The server of `mcp__<server>__<tool>`.
fn mcp_server(name: &str) -> Option<&str> {
    name.strip_prefix("mcp__")?.split("__").next()
}

fn server_matches(shown: &str, server: &str) -> bool {
    shown == server || server.rsplit('_').next() == Some(shown) || display_name(server) == shown
}

/// A second connector of the same name is `claude_ai_Hubdogs_2`, the screen draws `Hubdogs (2)`.
fn display_name(server: &str) -> String {
    let name = server.strip_prefix("claude_ai_").unwrap_or(server);
    match name.rsplit_once('_') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{base} ({n})")
        }
        _ => name.to_string(),
    }
}

/// Every server a group row names has an MCP call in the transcript. A word after `Calling` is a
/// server only when the transcript says so, `Calling tests…` is a label otherwise.
fn servers_known(items: &[Item], servers: &[String]) -> bool {
    servers.iter().all(|shown| {
        items.iter().any(|item| {
            matches!(item, Item::ToolUse { name, .. }
                if mcp_server(name).is_some_and(|s| server_matches(shown, s)))
        })
    })
}

/// The finished form of a running group row, or `None` when the row names a server the transcript
/// has no call of (it is a label then).
fn group_label(items: &[Item], line: &str) -> Option<String> {
    let done = finished_form(line)?;
    let named = parse_group(&done).is_none_or(|g| servers_known(items, &g.servers));
    named.then_some(done)
}

/// `parse_row` with the transcript: a group row that names a server with no MCP call is no row.
pub(super) fn parse_row_in(items: &[Item], text: &str) -> Option<ToolRow> {
    match parse_row(text)? {
        ToolRow::Group(g) if !servers_known(items, &g.servers) => None,
        row => Some(row),
    }
}

/// The input values of the call whose result started background task `task`.
fn started_task<'a>(items: &'a [Item], task: &str) -> Option<&'a [String]> {
    let id = items.iter().find_map(|i| match i {
        Item::Result {
            id, task: Some(t), ..
        } if t == task => Some(id),
        _ => None,
    })?;
    items.iter().find_map(|i| match i {
        Item::ToolUse { id: u, values, .. } if u == id => Some(values.as_slice()),
        _ => None,
    })
}

/// What the result of call `id` says it stopped.
fn stopped_by<'a>(items: &'a [Item], id: &str) -> Option<&'a str> {
    items.iter().find_map(|i| match i {
        Item::Result {
            id: r,
            stopped: Some(s),
            ..
        } if r == id => Some(s.as_str()),
        _ => None,
    })
}

/// The `TaskStop` calls that stop what the row shows: the command of the background task, or the
/// text the result of the call shows (an agent or workflow description, or its error).
fn stops(items: &[Item], command: &str, cut: bool) -> Vec<usize> {
    // A cut shorter than the program and one more word would fit several calls.
    if cut && command.split_whitespace().count() < 2 {
        return Vec::new();
    }
    let squash = |t: &str| t.split_whitespace().collect::<String>();
    let shown = squash(command);
    let same = |named: &str| {
        let named = squash(named);
        named == shown || (cut && named.starts_with(&shown))
    };
    let stopped = |id: &str, values: &[String]| {
        command.is_empty()
            || stopped_by(items, id).is_some_and(same)
            || values
                .iter()
                .any(|v| started_task(items, v).is_some_and(|started| args_in(started, command)))
    };
    (0..items.len())
        .filter(|&i| matches!(&items[i], Item::ToolUse { id, name, values, .. } if name == "TaskStop" && stopped(id, values)))
        .collect()
}

pub(super) fn single(items: &[Item], row: &ToolRow) -> Vec<usize> {
    if let ToolRow::Stop { command, cut } = row {
        return stops(items, command, *cut);
    }
    if let ToolRow::Workflow { description } = row {
        let squash = |t: &str| t.split_whitespace().collect::<String>();
        let shown = squash(description);
        return (0..items.len())
            .filter(|&i| matches!(&items[i], Item::ToolUse { name, values, .. } if name == "Workflow" && values.iter().any(|v| shown_in(&squash(v), &shown))))
            .collect();
    }
    let hit = |item: &Item| match (item, row) {
        (Item::ToolUse { name, values, .. }, ToolRow::Plain { name: shown, args }) => {
            (names_for(shown).contains(&name.as_str()) || is_agent_call(name, values, shown))
                && args_in_rows(values, args)
        }
        (Item::ToolUse { name, values, .. }, ToolRow::Mcp { server, args }) => {
            mcp_server(name).is_some_and(|s| server_matches(server, s))
                && args_in_rows(values, args)
        }
        _ => false,
    };
    (0..items.len()).filter(|&i| hit(&items[i])).collect()
}

/// Runs of tool calls with no assistant text or typed message between them.
pub(super) fn runs(items: &[Item]) -> Vec<Vec<usize>> {
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut open = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::ToolUse { .. } => {
                if !open {
                    runs.push(Vec::new());
                    open = true;
                }
                runs.last_mut().expect("opened").push(i);
            }
            // Thinking is no text between calls, the runs stay as they were before it was read.
            Item::Result { .. } | Item::Notice { .. } | Item::Thinking { .. } => {}
            _ => open = false,
        }
    }
    runs
}

/// A row labelled by free text, with the command it runs under it as `⎿  $ cmd`. The label is not
/// in the transcript (`Searching Chrome history for …` for the description `Search Chrome history
/// for …`, or text that is unrelated, ADR 8 decision 39), so the shown command decides, compared
/// by `check_command`. Accepted limit, the label itself is not compared. The second value is
/// true when the row is cut too short to verify and fits a call inside `window`, the positions
/// between the neighbouring matched turns.
fn by_command(items: &[Item], under: &str, window: &std::ops::Range<usize>) -> (Vec<usize>, bool) {
    let mut found = Vec::new();
    let mut short = false;
    for (i, item) in items.iter().enumerate() {
        let Item::ToolUse { command, cwd, .. } = item else {
            continue;
        };
        if command.is_empty() {
            continue;
        }
        match compare(under, command, cwd) {
            Verdict::Match => found.push(i),
            Verdict::Unverified => short |= window.contains(&i),
            Verdict::No => {}
        }
    }
    (found, short)
}

/// The command under a labelled row, when it shows one.
fn command_under<'a>(items: &[Item], text: &'a str) -> Option<&'a str> {
    let (first, rest) = text.split_once('\n')?;
    if group_label(items, &collapse(first)).is_some() {
        return None;
    }
    let under = rest.trim_start().strip_prefix('⎿')?;
    let under = under.split('⎿').next().unwrap_or(under);
    under.trim_start().starts_with('$').then_some(under)
}

/// A labelled row whose command is cut to less than the program and one word, and fits some call:
/// the report counts it as unverified, it is neither matched nor wrong.
pub(super) fn unverified(items: &[Item], text: &str, window: &std::ops::Range<usize>) -> bool {
    command_under(items, text).is_some_and(|under| {
        let (found, short) = by_command(items, under, window);
        found.is_empty() && short
    })
}

/// `Running checks · 6s`, alone or with `⎿  $ cmd` under it. With a command the call is found by
/// the command (see `by_command`), a label alone is the `description` input of a call, the running
/// counter cut off.
pub(super) fn described(items: &[Item], text: &str) -> Vec<usize> {
    let mut lines = text.lines();
    let first = collapse(lines.next().unwrap_or_default());
    // A group row in the present tense is paired by its count, not by a label.
    if group_label(items, &first).is_some() {
        return Vec::new();
    }
    let label = match first.rsplit_once(" · ") {
        Some((head, tail)) if tail.starts_with(|c: char| c.is_ascii_digit()) => head,
        _ => &first,
    };
    let rest = collapse(&lines.collect::<Vec<_>>().join("\n"));
    if let Some(under) = command_under(items, text) {
        let (found, _) = by_command(items, under, &(0..0));
        if !found.is_empty() {
            return found;
        }
    }
    let command = rest
        .split_once("⎿")
        .map(|(_, c)| c.trim().trim_start_matches('$').trim());
    let hit = |item: &Item| match item {
        Item::ToolUse { values, .. } => {
            !label.is_empty()
                && values.iter().any(|v| v == label)
                && command.is_none_or(|c| c.is_empty() || args_in(values, c))
        }
        _ => false,
    };
    (0..items.len()).filter(|&i| hit(&items[i])).collect()
}

/// Rows with a fixed head: the answers to a question (`AskUserQuestion`) and `N background agents
/// launched`, a run of that many agent calls. The calls each is made of.
pub(super) fn special(items: &[Item], runs: &[Vec<usize>], text: &str) -> Vec<Vec<usize>> {
    let first = collapse(text.lines().next().unwrap_or_default());
    let named = |i: usize, names: &[&str]| matches!(&items[i], Item::ToolUse { name, .. } if names.contains(&name.as_str()));
    if first == "User answered Claude's questions:" {
        let answers = shown_answers(text);
        return (0..items.len())
            .filter(|&i| named(i, &["AskUserQuestion"]) && answered(items, i, &answers))
            .map(|i| vec![i])
            .collect();
    }
    if first == "User declined to answer questions" {
        return declined(items, text);
    }
    let tree = agent_tree(&first, text);
    let count = first
        .split_once(" background agent")
        .and_then(|(n, rest)| rest.contains("launched").then_some(n))
        .and_then(|n| n.parse::<usize>().ok())
        .or_else(|| tree.as_ref().map(|t| t.listed.len()));
    let Some(n) = count else {
        return Vec::new();
    };
    // The agent calls that follow each other in a run, as blocks. A block of n is the row.
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    for run in runs {
        let mut open: Vec<usize> = Vec::new();
        for &i in run {
            if named(i, &["Agent", "Task"]) {
                open.push(i);
            } else if !open.is_empty() {
                blocks.push(std::mem::take(&mut open));
            }
        }
        if !open.is_empty() {
            blocks.push(open);
        }
    }
    let Some(tree) = tree else {
        return blocks.into_iter().filter(|b| b.len() == n).collect();
    };
    // A tree lists the agents running at that moment, a part of the calls of a block.
    blocks
        .iter()
        .flat_map(|b| b.windows(n.max(1)).map(<[usize]>::to_vec))
        .filter(|w| tree.lists(items, w))
        .collect()
}

/// An agent tree row: `Running 2 implementer agents…` or `2 implementer agents finished`, then one
/// row per agent (`├`, `└`) naming it by description, or as `type (description)`.
struct AgentTree {
    /// The agent type named in the head, none for `Running 2 agents…`.
    kind: Option<String>,
    listed: Vec<String>,
}

fn agent_tree(first: &str, text: &str) -> Option<AgentTree> {
    let head = first.strip_suffix('…').unwrap_or(first);
    let words: Vec<&str> = head.split(' ').collect();
    let (n, kind) = match words.as_slice() {
        ["Running", n, "agents"] => (n, None),
        ["Running", n, kind, "agents"] => (n, Some(kind.to_string())),
        [n, kind, "agents", "finished"] => (n, Some(kind.to_string())),
        [n, "agents", "finished"] => (n, None),
        _ => return None,
    };
    let n: usize = n.parse().ok()?;
    let mut listed: Vec<String> = Vec::new();
    let mut in_entry = false;
    for line in text.lines().skip(1) {
        let t = line.trim_start();
        if let Some(entry) = t.strip_prefix('├').or_else(|| t.strip_prefix('└')) {
            listed.push(entry.trim().to_string());
            in_entry = true;
        } else if t.starts_with('│') || t.starts_with('⎿') {
            in_entry = false;
        } else if in_entry {
            if let Some(last) = listed.last_mut() {
                last.push(' ');
                last.push_str(t);
            }
        }
    }
    let listed: Vec<String> = listed
        .iter()
        .map(|e| {
            let e = collapse(e);
            match e.rsplit_once(" · ") {
                Some((head, tail)) if tail.ends_with("tool uses") || tail.ends_with("tool use") => {
                    head.to_string()
                }
                _ => e,
            }
        })
        .collect();
    (n > 0 && listed.len() == n).then_some(AgentTree { kind, listed })
}

impl AgentTree {
    /// Every listed agent is one call of the block, by description, and the block has no other.
    fn lists(&self, items: &[Item], block: &[usize]) -> bool {
        let mut free: Vec<(&str, &str)> = block
            .iter()
            .filter_map(|&i| match &items[i] {
                Item::ToolUse {
                    agent: Some((ty, desc)),
                    ..
                } => Some((ty.as_str(), desc.as_str())),
                _ => None,
            })
            .collect();
        if free.len() != block.len()
            || self
                .kind
                .as_deref()
                .is_some_and(|k| free.iter().any(|(ty, _)| *ty != k))
        {
            return false;
        }
        self.listed.iter().all(|entry| {
            let at = free.iter().position(|(ty, desc)| {
                entry == desc
                    || *entry == format!("{ty} ({desc})")
                    || *entry == format!("Agent ({desc})")
            });
            at.map(|at| free.remove(at)).is_some()
        })
    }
}

/// `User declined to answer questions` and the questions it lists, `· <question> (<options>)`
/// each, pair with the `AskUserQuestion` call that asked exactly these.
fn declined(items: &[Item], text: &str) -> Vec<Vec<usize>> {
    let mut shown: Vec<String> = Vec::new();
    for line in text.lines().skip(1) {
        let t = line.trim_start().trim_start_matches('⎿').trim_start();
        match t.strip_prefix('·') {
            Some(entry) => shown.push(entry.trim().to_string()),
            None => {
                if let Some(last) = shown.last_mut() {
                    last.push(' ');
                    last.push_str(t);
                }
            }
        }
    }
    // Whitespace is collapsed, never removed: a space inside an option must be there.
    let shown: Vec<String> = shown.iter().map(|e| collapse(e)).collect();
    (0..items.len())
        .filter(|&i| {
            matches!(&items[i], Item::ToolUse { asked, .. }
                if !asked.is_empty() && *asked == shown)
        })
        .map(|i| vec![i])
        .collect()
}

/// The sub-runs of a run that a group row can be: the whole run, or when no text lies between
/// group rows any part of it, for each start the shortest part that fits. The rows of one run
/// must not share a call, the check reports that as a duplicate.
pub(super) fn group_windows(items: &[Item], run: &[usize], group: &Group) -> Vec<Vec<usize>> {
    let size = group.calls.unwrap_or(0)
        + group.shell.unwrap_or(0)
        + group.listed.unwrap_or(0)
        + group.reads.unwrap_or(0)
        + group.searched.unwrap_or(0);
    // Running counts over the run: a window is then a difference of two of them. The slots are
    // the calls of a listed server, then Shell, List, Read, Search and Own.
    let mut counts: Vec<[usize; 6]> = vec![[0; 6]];
    for &i in run {
        let mut next = counts[counts.len() - 1];
        if matches!(&items[i], Item::ToolUse { name, .. }
            if mcp_server(name).is_some_and(|s| group.servers.iter().any(|g| server_matches(g, s))))
        {
            next[0] += 1;
        }
        match kind_of(&items[i]) {
            Kind::Shell => next[1] += 1,
            Kind::List => next[2] += 1,
            Kind::Read => next[3] += 1,
            Kind::Search => next[4] += 1,
            Kind::Own => next[5] += 1,
            Kind::Mcp => {}
        }
        counts.push(next);
    }
    // Every call is of a kind a group holds, and each count is the one the row shows.
    let fits = |s: usize, e: usize| {
        let n = |k: usize| counts[e][k] - counts[s][k];
        e - s == size
            && n(5) == 0
            && n(0) == group.calls.unwrap_or(0)
            && n(1) == group.shell.unwrap_or(0)
            && n(2) == group.listed.unwrap_or(0)
            && n(3) == group.reads.unwrap_or(0)
            && n(4) == group.searched.unwrap_or(0)
    };
    let mut out: Vec<Vec<usize>> = Vec::new();
    if fits(0, run.len()) {
        out.push(run.to_vec());
    }
    // A window fits only with as many calls as the row shows, so each start has one end to try.
    for s in 0..run.len() {
        let e = s + size;
        if size > 0 && e <= run.len() && (s, e) != (0, run.len()) && fits(s, e) {
            out.push(run[s..e].to_vec());
        }
    }
    out
}

/// The answers a question row shows: each `· <question> → <answer>` line, the answer cut at the
/// screen edge with `…` possibly.
fn shown_answers(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_once(" → ").map(|(_, a)| collapse(a)))
        .map(|a| a.trim_end_matches('…').to_string())
        .collect()
}

/// Every shown answer is an answer of the call, `="<answer>"` in the text of its result.
fn answered(items: &[Item], call: usize, shown: &[String]) -> bool {
    let Item::ToolUse { id, .. } = &items[call] else {
        return false;
    };
    let result = items.iter().find_map(|i| match i {
        Item::Result {
            id: r,
            answers: Some(a),
            ..
        } if r == id => Some(a),
        _ => None,
    });
    result.is_some_and(|text| shown.iter().all(|a| text.contains(&format!("=\"{a}"))))
}

/// A group-shaped text carries a drawn row under its head: a `⎿` whose payload is not blank
/// after trim. A head with no `⎿` row at all, or a blank payload, draws nothing.
pub(super) fn under_has_text(text: &str) -> bool {
    corner_row(text)
        .map(|rest| {
            let under = rest.split('⎿').next().unwrap_or(rest);
            let under = under.trim().trim_start_matches('$').trim();
            let under = under.trim_matches('…').trim();
            !under.is_empty() && under != "…"
        })
        .unwrap_or(false)
}

/// The text after the first result corner below the head (any indent before the corner), up to
/// the end of the text. Chrome rows between the head and the corner are skipped, the first other
/// row must be the corner. A command under an indented corner is a real payload, not an empty head.
pub(super) fn corner_row(text: &str) -> Option<&str> {
    let mut at = text.find('\n')? + 1;
    while at <= text.len() {
        let rest = &text[at..];
        let row = rest.split('\n').next().unwrap_or(rest);
        let trimmed = row.trim();
        // Chrome rows that can sit between the head and the corner: blank rows, the effort hint,
        // the clipboard notice, the jump-to-bottom hint and the new-message rows (rows.rs, ADR 3.4).
        if trimmed.is_empty()
            || trimmed.starts_with(['\u{25cf}', '\u{25d0}'])
            || trimmed.contains("new message")
            || trimmed.starts_with("Image in clipboard")
            || trimmed.starts_with("Jump to bottom")
        {
            at += row.len() + 1;
            continue;
        }
        return rest.trim_start().strip_prefix('⎿');
    }
    None
}

/// The call a running group row shows under its first row (`⎿  $ cmd`, or the arguments of an MCP
/// call under `Calling`) must be one of the calls of the window. A row with nothing under it fits
/// any window, and so does every other group row: finished ones carry notes of the tool results
/// under them. A command is compared by `check_command`.
pub(super) fn under_fits(items: &[Item], window: &[usize], text: &str) -> bool {
    let first = collapse(text.lines().next().unwrap_or_default());
    let Some((_, under)) = text
        .split_once("\n⎿")
        .filter(|_| group_label(items, &first).is_some())
    else {
        return true;
    };
    let under = under.split('⎿').next().unwrap_or(under);
    if under.trim_start().starts_with('$') {
        return window.iter().any(|&i| {
            matches!(&items[i], Item::ToolUse { command, cwd, .. }
                if !command.is_empty() && compare(under, command, cwd) != Verdict::No)
        });
    }
    // The screen draws a search query in quotes.
    let shown = clean_args(&collapse(under));
    let shown = shown
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(&shown)
        .to_string();
    shown.is_empty()
        || window
            .iter()
            .any(|&i| matches!(&items[i], Item::ToolUse { values, .. } if args_in(values, &shown)))
}

/// An agent row ends in the model it runs on, `Sonnet 5.5`.
fn is_model(tail: &str) -> bool {
    let mut words = tail.split(' ');
    let version = |v: &str| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.');
    matches!(
        (words.next(), words.next(), words.next()),
        (Some("Opus" | "Sonnet" | "Haiku" | "Fable"), Some(v), None) if version(v)
    )
}

/// `Reading <path>` with the same path under it as `⎿  <path>`: the path of a `Read` call.
fn reading_path(text: &str) -> Option<String> {
    let (first, under) = text.split_once("\n⎿")?;
    let path = collapse(first).strip_prefix("Reading ")?.to_string();
    (collapse(under) == path).then_some(path)
}

/// The longest running label measured on the archive, 213 characters (260 labels, ADR 3.4).
const LABEL_MAX_CHARS: usize = 220;

/// A single row of free text that no other rule reads: the label of a running tool (decision 51).
/// Measured shape of 260 labels: one row, starts with a capital letter, at most 213 characters,
/// no `…` at the end, with or without a running counter ` · 6s` or ` · 1m 4s`, no brackets.
pub(super) fn label_only(items: &[Item], text: &str) -> bool {
    let text = text.trim();
    let label = match text.rsplit_once(" · ") {
        Some((head, tail)) if is_duration_counter(tail) => head,
        _ => text,
    };
    label.chars().next().is_some_and(char::is_uppercase)
        && label.chars().count() <= LABEL_MAX_CHARS
        && !label.ends_with('…')
        && !label.contains(['\n', '(', ')'])
        && !label.contains(" · ")
        && parse_row_in(items, text).is_none()
}

fn is_duration_counter(tail: &str) -> bool {
    tail.split(' ').all(|part| {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && part.len() == digits.len() + 1
    })
}

/// The first row of a tool row, and the rows after it up to the one that ends in `)`, joined with
/// `ROW_BREAK`. The result rows (`⎿`) are never part of it.
fn call_head(text: &str) -> String {
    let mut head = String::new();
    for (i, row) in text.lines().enumerate() {
        let row = row.trim();
        if i > 0 && row.starts_with('⎿') {
            break;
        }
        if i > 0 {
            head.push(ROW_BREAK);
        }
        head.push_str(&collapse(row));
        if (i == 0 && !head.contains('(')) || head.ends_with(')') {
            break;
        }
    }
    head
}

/// Where the screen broke a long command over two rows. The row break is a space or nothing,
/// a long token wraps in the middle (decision 39, normalisation 2).
const ROW_BREAK: char = '\u{1}';

/// The visible arguments are in the values with each row break read as a space or as nothing,
/// every break on its own (up to 8 breaks, longer heads read all of them alike).
fn args_in_rows(values: &[String], args: &str) -> bool {
    let parts: Vec<&str> = args.split(ROW_BREAK).collect();
    if parts.len() == 1 {
        return args_in(values, args);
    }
    let breaks = parts.len() - 1;
    if breaks > 8 {
        return args_in(values, &args.replace(ROW_BREAK, " "))
            || args_in(values, &args.replace(ROW_BREAK, ""));
    }
    (0..1usize << breaks).any(|mask| {
        let mut joined = String::from(parts[0]);
        for (i, part) in parts[1..].iter().enumerate() {
            if mask >> i & 1 == 1 {
                joined.push(' ');
            }
            joined.push_str(part);
        }
        args_in(values, &joined)
    })
}
