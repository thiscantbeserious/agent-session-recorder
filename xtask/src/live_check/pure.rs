//! The pure parts of `cargo xtask live-check` (ADR 8.1): text of the scratch setup, detection
//! of a finished turn and which cases a recorded session really exercised.
//!
//! No process, no file access, so integration tests can include this file as it is.

use serde_json::Value;

/// The cases of ADR 8.1, each run for both renderers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Qa,
    Parallel,
    Long,
    Collapsed,
    Interrupt,
    ResumeInSession,
    ResumeStart,
    Mcp,
    /// A probe, not a pass case: which group row Claude Code draws for which command.
    Kinds,
    /// The same probe under `--permission-mode auto`, plus calls of several tools in one message.
    KindsAuto,
}

/// `/private/tmp/x.y/work` as Claude Code names its project folder: every character that is not
/// a letter or a digit becomes `-`.
pub fn mangle_dir(path: &str) -> String {
    path.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

pub fn single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A `claude` that restores the real HOME, so login and transcripts work, and takes its
/// arguments from the file `$AGR_LIVE_ARGS_SH`, as `agr record` joins arguments without quotes.
pub fn shim_script(real_home: &str, real_claude: &str) -> String {
    format!(
        "#!/bin/sh\nHOME={}\nexport HOME\n. \"$AGR_LIVE_ARGS_SH\"\nexec {} \"$@\"\n",
        single_quote(real_home),
        single_quote(real_claude)
    )
}

/// A shell snippet that puts `args` in front of the positional parameters the caller gave.
pub fn args_sh(args: &[String]) -> String {
    let quoted: Vec<String> = args.iter().map(|a| single_quote(a)).collect();
    format!("set -- {} \"$@\"\n", quoted.join(" "))
}

/// The config of the scratch HOME: recordings go to the scratch dir, nothing analyses or pushes.
pub fn config_toml(storage: &str) -> String {
    format!(
        "[storage]\ndirectory = \"{storage}\"\n\n[recording]\nauto_analyze = false\n\n[sync]\nauto_push = false\n"
    )
}

/// Permissions for the scripted tools only, given as `--settings`.
pub fn settings_json() -> String {
    serde_json::json!({"permissions": {"allow": ["Bash(ls:*)", "Bash(cat:*)", "Read", "mcp__harness"]}}).to_string()
}

/// The only MCP server of a session, the harness server.
pub fn mcp_config_json(script: &str) -> String {
    serde_json::json!({"mcpServers": {"harness": {"command": "python3", "args": [script]}}})
        .to_string()
}

fn lines(transcript: &str) -> impl Iterator<Item = Value> + '_ {
    transcript
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
}

/// Assistant entries that ended their turn.
pub fn end_turns(transcript: &str) -> usize {
    lines(transcript)
        .filter(|e| e["type"] == "assistant" && e["message"]["stop_reason"] == "end_turn")
        .count()
}

/// Longest run of tool calls with no text between, optionally only of tools named `prefix`.
fn longest_run(transcript: &str, prefix: &str) -> usize {
    let (mut best, mut run) = (0, 0);
    for entry in lines(transcript) {
        let blocks = entry["message"]["content"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let call = blocks.iter().any(|b| {
            b["type"] == "tool_use" && b["name"].as_str().is_some_and(|n| n.starts_with(prefix))
        });
        let result = blocks.iter().any(|b| b["type"] == "tool_result");
        if call {
            run += 1;
            best = best.max(run);
        } else if !result {
            run = 0;
        }
    }
    best
}

fn text_lines(transcript: &str) -> usize {
    lines(transcript)
        .flat_map(|e| {
            e["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter(|b| b["type"] == "text")
        .map(|b| b["text"].as_str().unwrap_or_default().lines().count())
        .max()
        .unwrap_or(0)
}

fn needs(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("not exercised: {what}"))
    }
}

/// Whether the session did what the case scripts. Claude Code may do otherwise, such a case is
/// reported as not exercised and never counts as a pass.
pub fn exercised(case: Case, transcript: &str, jsonl: &str) -> Result<(), String> {
    let collapsed = jsonl.contains("\"reason\":\"collapsed\"");
    match case {
        Case::Qa => needs(end_turns(transcript) >= 5, "fewer than 5 answered prompts"),
        Case::Parallel => needs(
            longest_run(transcript, "Bash") >= 2,
            "no two parallel Bash calls",
        ),
        Case::Long => needs(
            text_lines(transcript) > 45,
            "no answer taller than the pane",
        ),
        Case::Collapsed => needs(
            transcript.contains("cat ") && collapsed,
            "no collapsed tool output",
        ),
        Case::Interrupt => needs(
            transcript.contains("Request interrupted by user"),
            "no interrupt in the transcript",
        ),
        Case::ResumeInSession | Case::ResumeStart => {
            needs(jsonl.contains("\"redrawn\":true"), "no redrawn turns")
        }
        Case::Kinds => needs(
            bash_commands(transcript).len() >= KIND_PROMPTS.len(),
            "not every probe command was run",
        ),
        Case::KindsAuto => needs(
            bash_commands(transcript).len() >= KIND_PROMPTS.len() + MIXED_PROMPTS.len(),
            "not every probe command was run",
        ),
        Case::Mcp => {
            needs(
                longest_run(transcript, "mcp__harness__") >= 2,
                "no two parallel MCP calls",
            )?;
            needs(collapsed, "no collapsed MCP result")
        }
    }
}

/// The command a tmux pane runs. The shim directory is set in the command itself, `tmux -e PATH`
/// is not applied to the pane, so `claude` would resolve to the real one.
pub fn pane_command(agr: &str, path: &str, label: &str, claude_args: &[String]) -> String {
    let tail: String = claude_args
        .iter()
        .map(|a| format!(" {}", single_quote(a)))
        .collect();
    let rest = if claude_args.is_empty() {
        String::new()
    } else {
        format!(" --{tail}")
    };
    format!(
        "env PATH={} {} record claude --name {}{rest}",
        single_quote(path),
        single_quote(agr),
        single_quote(label)
    )
}

/// What to do while waiting for the input box of a new session.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadyStep {
    PressEnter,
    PressDown,
    Ready,
    Wait,
}

/// The folder trust question starts on `No, exit`: move to `Yes` first, press Enter only there.
pub fn ready_step(screen: &str) -> ReadyStep {
    if screen.contains("trust") && screen.contains("Yes") {
        let on_yes = screen.lines().any(|l| l.trim_start().starts_with("❯ Yes"));
        return if on_yes {
            ReadyStep::PressEnter
        } else {
            ReadyStep::PressDown
        };
    }
    if screen.contains('❯') && screen.contains('─') {
        ReadyStep::Ready
    } else {
        ReadyStep::Wait
    }
}

/// The collapsed case needs a long Bash output on screen, not a read of the file.
pub const COLLAPSED_PROMPT: &str = "Use the Bash tool, not the Read tool, to run `cat lines.txt`, then tell me how many lines it has.";

/// The screen shows an error from the other side of Claude Code, not from the harness: an API
/// error, a stream without events, or a retry counter `attempt N/10`.
pub fn is_upstream(screen: &str) -> bool {
    let retry = screen.match_indices("attempt ").any(|(at, _)| {
        let rest = &screen[at + "attempt ".len()..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        !digits.is_empty() && rest[digits.len()..].starts_with("/10")
    });
    retry || screen.contains("StreamNoEventsError") || screen.contains("API Error")
}

/// One prompt per command, each a call of its own with a one word answer, so Claude Code draws a
/// group row for every call.
pub const KIND_PROMPTS: [&str; 44] = [
    "Use the Bash tool to run `cat lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `head -n 3 lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `tail -n 3 lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `wc -l lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `grep -n 'line 1' lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `rg line lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `find . -name lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls` once, then answer with one word: ok.",
    "Use the Bash tool to run `tree` once, then answer with one word: ok.",
    "Use the Bash tool to run `sed -n 1,3p lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `awk 'NR<3' lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `jq -n 1` once, then answer with one word: ok.",
    "Use the Bash tool to run `sort lines.txt | head -n 2` once, then answer with one word: ok.",
    "Use the Bash tool to run `git status` once, then answer with one word: ok.",
    "Use the Bash tool to run `cd . && ls` once, then answer with one word: ok.",
    "Use the Bash tool to run `cd . && npm --version` once, then answer with one word: ok.",
    "Use the Bash tool to run `echo hi` once, then answer with one word: ok.",
    "Use the Bash tool to run `cat lines.txt | grep -c line` once, then answer with one word: ok.",
    "Use the Bash tool to run `ssh -V` once, then answer with one word: ok.",
    "Use the Bash tool to run `python3 -c 'print(1)'` once, then answer with one word: ok.",
    "Use the Bash tool to run `date` once, then answer with one word: ok.",
    "Use the Bash tool to run `pwd` once, then answer with one word: ok.",
    "Use the Bash tool to run `diff lines.txt lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `node --version` once, then answer with one word: ok.",
    "Use the Bash tool to run `curl --version` once, then answer with one word: ok.",
    // Compounds, to measure how a chain is drawn.
    "Use the Bash tool to run `cd . && ls && cat lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls && cat lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `cat lines.txt && ls` once, then answer with one word: ok.",
    "Use the Bash tool to run `grep line lines.txt | wc -l` once, then answer with one word: ok.",
    "Use the Bash tool to run `cd . && grep line lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls; cat lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `cd . && npm test && ls` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls | grep line` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls && grep line lines.txt` once, then answer with one word: ok.",
    // Quotes and redirections, to measure whether they change the row.
    "Use the Bash tool to run `grep -E \"line 1|line 2\" lines.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `cat lines.txt 2>&1` once, then answer with one word: ok.",
    "Use the Bash tool to run `cat lines.txt | grep -c line 2>/dev/null` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls > out.txt` once, then answer with one word: ok.",
    // How many shell commands a row counts for one call: a `;` chain, `&&` chains, one command
    // outside the allow list.
    "Use the Bash tool to run `sleep 1; echo hi` once, then answer with one word: ok.",
    "Use the Bash tool to run `echo a; echo b; echo c` once, then answer with one word: ok.",
    "Use the Bash tool to run `echo a && echo b && echo c` once, then answer with one word: ok.",
    "Use the Bash tool to run `touch single.txt` once, then answer with one word: ok.",
    "Use the Bash tool to run `date; pwd` once, then answer with one word: ok.",
    "Use the Bash tool to run `ls; date` once, then answer with one word: ok.",
];

/// Prompts with several calls, run only in the auto mode probe: a call of another tool between
/// two shell calls, a shell call the classifier has to allow (`touch`, not in the allow list) and
/// a slow call with a description between quick ones.
pub const MIXED_PROMPTS: [&str; 10] = [
    "In one message make three parallel tool calls: the Bash tool with `ls`, the Write tool creating note.txt with the text hi, and the Bash tool with `cat lines.txt`. Then answer with one word: ok.",
    "Make these three calls one after the other, each in its own message: the Bash tool with `ls`, the Write tool creating note2.txt with the text hi, the Bash tool with `cat lines.txt`. Then answer with one word: ok.",
    "In one message make two parallel Bash tool calls, `touch gated.txt` and `ls`. Then answer with one word: ok.",
    // A slow call with a description between quick ones, the shape of the archive slice with 5
    // calls and 6 draws.
    "In one message make three parallel Bash tool calls: `ls`, then `sleep 20; echo slow` with the description `Waiting for the slow check`, then `cat lines.txt`. Then answer with one word: ok.",
    "Make these three Bash tool calls one after the other, each in its own message: `ls`, then `sleep 20; echo slow2` with the description `Waiting for the second slow check`, then `cat lines.txt`. Then answer with one word: ok.",
    // Separators and substitutions the chain split has to know. The prompt names the characters,
    // as a real newline or a backtick cannot be typed into the prompt line.
    "Use the Bash tool once with a command of two lines, the first line is `ls` and the second line is `date`, with a real newline between them and no semicolon. Then answer with one word: ok.",
    "Use the Bash tool once with exactly this command: cat $(ls lines.txt). Then answer with one word: ok.",
    "Use the Bash tool once with the command cat, a space, a backtick, ls lines.txt, and a closing backtick, so it is cat with a backtick substitution of ls lines.txt. Then answer with one word: ok.",
    // Heredocs, the body lines are no commands. The second has an apostrophe in the body.
    "Use the Bash tool once with a command of four lines: the first line is cat followed by a space, two less-than signs and EOF, then the line hello, then the line world, then the line EOF. Then answer with one word: ok.",
    "Use the Bash tool once with a command of three lines: the first line is cat followed by a space, two less-than signs and EOF, then the line don't panic, then the line EOF. Then answer with one word: ok.",
];

/// The Bash commands of each typed prompt of the transcript: (prompt, commands).
fn prompts_with_commands(transcript: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for entry in lines(transcript) {
        let content = &entry["message"]["content"];
        if entry["type"] == "user" && entry["isSidechain"] != true {
            if let Some(text) = content.as_str() {
                out.push((text.to_string(), Vec::new()));
            }
        }
        for b in content.as_array().into_iter().flatten() {
            if b["type"] == "tool_use" && b["name"] == "Bash" {
                if let Some(last) = out.last_mut() {
                    last.1.push(
                        b["input"]["command"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    );
                }
            }
        }
    }
    out
}

/// The commands of the Bash calls of a transcript, in order.
fn bash_commands(transcript: &str) -> Vec<String> {
    prompts_with_commands(transcript)
        .into_iter()
        .flat_map(|(_, commands)| commands)
        .collect()
}

/// The start of a prompt without spaces, so a wrapped copy still compares equal.
fn prompt_key(text: &str) -> String {
    text.replace('`', "")
        .split_whitespace()
        .collect::<String>()
        .chars()
        .take(60)
        .collect()
}

/// Per user turn of the converted output: its text and the first line of each tool turn up to
/// the next user turn, as drawn.
fn screen_turns(jsonl: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for e in jsonl
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let text = e["text"].as_str().unwrap_or_default();
        match e["role"].as_str() {
            Some("user") => out.push((text.to_string(), Vec::new())),
            Some("tool") => {
                if let Some(last) = out.last_mut() {
                    last.1
                        .push(text.lines().next().unwrap_or_default().to_string());
                }
            }
            _ => {}
        }
    }
    out
}

/// `command | rows drawn for that prompt`, one entry per Bash call, in prompt order. A prompt is
/// paired with the screen turn that starts with the same words, the order does not matter.
pub fn kinds_table(transcript: &str, jsonl: &str) -> Vec<String> {
    let turns = screen_turns(jsonl);
    let mut out = Vec::new();
    for (prompt, commands) in prompts_with_commands(transcript) {
        let key = prompt_key(&prompt);
        let rows = turns
            .iter()
            .find(|(text, _)| {
                !key.is_empty()
                    && prompt_key(text).starts_with(&key[..key.len().min(prompt_key(text).len())])
            })
            .map(|(_, rows)| rows.join(" // "))
            .filter(|rows| !rows.is_empty())
            .unwrap_or_else(|| "(no row)".to_string());
        out.extend(commands.into_iter().map(|c| format!("{c} | {rows}")));
    }
    out
}
