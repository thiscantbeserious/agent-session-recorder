//! Reads a Claude Code transcript (`~/.claude/projects/<dir>/<session>.jsonl`) into the items
//! `--check` matches against (ADR 8). The format is Claude's, so it lives here.

use serde_json::Value;
use std::collections::BTreeMap;

/// One thing the transcript says happened, in file order.
pub(super) enum Item {
    /// A typed message or a slash command, as `/cmd args`. `shown` is what the screen can draw of
    /// it: a line that starts with `⎿` and all after it is drawn as command output, which is no
    /// turn text (ADR 12.3).
    Typed {
        text: String,
        shown: String,
        /// The first line, collapsed: the most of it the screen shows before a row break.
        first: String,
        /// The image blocks of the message: the screen draws each as an `[Image #N]` placeholder.
        images: usize,
        /// Recorded as a queued message: the typed copy that absorbs it comes later.
        queued: bool,
        ts: i64,
    },
    /// One assistant text part. `shown` are its words without the info string of a fence opening
    /// line (`bash` after the backticks), which the screen never draws: only the gap-whole test
    /// reads them (R.10.1a).
    Part {
        words: Vec<String>,
        shown: Vec<String>,
        ts: i64,
    },
    /// One assistant thinking block.
    Thinking { words: Vec<String>, ts: i64 },
    /// A tool call with the collapsed text of its input values.
    ToolUse {
        id: String,
        name: String,
        values: Vec<String>,
        /// The collapsed `command` input of a `Bash` call, empty for any other call.
        command: String,
        /// The `command` input of a `Bash` call as written, newlines kept, for the kind split.
        chain: String,
        /// The working folder of the entry that holds the call.
        cwd: String,
        /// The questions of an `AskUserQuestion` call as the screen lists them,
        /// `<question> (<option> / <option>)`, empty for any other call.
        asked: Vec<String>,
        /// `(subagent_type, description)` of an `Agent` or `Task` call.
        agent: Option<(String, String)>,
        ts: i64,
    },
    /// A background task notification, a teammate message or a system notice: its summary line.
    Notice {
        summary: String,
        /// Everything the notification says, the row may show its tail under the summary.
        body: String,
        ts: i64,
    },
    /// The result of a tool call. `task` is the id of the background task it started.
    Result {
        id: String,
        task: Option<String>,
        /// The collapsed text of a result that holds the answers to a question.
        answers: Option<String>,
        /// What a `TaskStop` result shows under its row (see `stopped_task`).
        stopped: Option<String>,
        ts: i64,
    },
}

pub(super) use crate::transcript::collapse;

/// Lower-case alphanumeric words, markup and box-drawing characters fall away.
pub(super) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn timestamp(entry: &Value) -> Option<i64> {
    let text = entry.get("timestamp")?.as_str()?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// The text of a message content: a string, or the text blocks joined.
fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Array(blocks) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect();
            // Pasted images are blocks of their own beside the text.
            let only_text_and_images = blocks
                .iter()
                .all(|b| matches!(b["type"].as_str(), Some("text" | "image")));
            (!texts.is_empty() && only_text_and_images).then(|| texts.join("\n"))
        }
        _ => None,
    }
}

fn between(text: &str, open: &str, close: &str) -> Option<String> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].trim().to_string())
}

/// `<command-name>/model</command-name> … <command-args>opus</command-args>` as `/model opus`.
fn command_text(text: &str) -> Option<String> {
    let name = between(text, "<command-name>", "</command-name>")?;
    let args = between(text, "<command-args>", "</command-args>").unwrap_or_default();
    Some(collapse(&format!("{name} {args}")))
}

fn leaves(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(collapse(s)),
        Value::Number(n) => out.push(n.to_string()),
        Value::Bool(b) => out.push(b.to_string()),
        Value::Array(items) => items.iter().for_each(|v| leaves(v, out)),
        Value::Object(map) => map.values().for_each(|v| leaves(v, out)),
        Value::Null => {}
    }
}

/// `Command running in background with ID: bm5us34ml.` gives `bm5us34ml`.
fn background_task(result: &str) -> Option<String> {
    let (_, rest) = result.split_once("background with ID: ")?;
    let id: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
    (!id.is_empty()).then_some(id)
}

/// What a `TaskStop` result shows under its row. `Successfully stopped task: a92 (cl research)`
/// gives `cl research`, a JSON text with that `message`. A tool error gives `Error: <text>`.
fn stopped_task(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
        _ => return None,
    };
    if let Some(error) = between(&text, "<tool_use_error>", "</tool_use_error>") {
        return Some(collapse(&format!("Error: {error}")));
    }
    let message = match serde_json::from_str::<Value>(&text) {
        Ok(json) => json["message"].as_str()?.to_string(),
        Err(_) => text,
    };
    let (_, rest) = message.split_once("stopped task: ")?;
    let (_, shown) = rest.split_once(" (")?;
    Some(collapse(shown.trim().strip_suffix(')')?))
}

fn user_items(entry: &Value, ts: i64, out: &mut Vec<Item>) {
    let content = &entry["message"]["content"];
    if let Some(blocks) = content.as_array() {
        for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
            let id = b["tool_use_id"].as_str().unwrap_or_default().to_string();
            let content = b["content"].to_string();
            let task = background_task(&content);
            let answers = (content.contains("answered") && content.contains("=\\\""))
                .then(|| collapse(&content.replace("\\\"", "\"")));
            let stopped = stopped_task(&b["content"]);
            out.push(Item::Result {
                id,
                task,
                answers,
                stopped,
                ts,
            });
        }
    }
    if entry["isMeta"] == true {
        return;
    }
    let Some(text) = content_text(content) else {
        return;
    };
    let text = text.trim();
    if text.starts_with("<task-notification>") {
        out.extend(notice(text, ts));
    } else if let Some(at) = text
        .find("<teammate-message")
        .filter(|_| !text.starts_with("<command-name>"))
    {
        // `Another Claude session sent a message:` may come first.
        let notices: Vec<Item> = text[at..]
            .split("<teammate-message")
            .filter_map(|b| teammate_notice(b, ts))
            .collect();
        // A message without a result is drawn as its raw text, cut by the screen.
        if notices.is_empty() {
            out.push(typed(text.to_string(), ts));
        }
        out.extend(notices);
    } else if text.starts_with("<command-name>") || text.starts_with("<command-message>") {
        out.extend(command_text(text).map(|text| typed(text, ts)));
    } else if !text.starts_with('<') && !text.is_empty() {
        let images = content
            .as_array()
            .map_or(0, |b| b.iter().filter(|b| b["type"] == "image").count());
        out.push(match typed(text.to_string(), ts) {
            Item::Typed {
                text,
                shown,
                first,
                ts,
                ..
            } => Item::Typed {
                text,
                shown,
                first,
                images,
                queued: false,
                ts,
            },
            other => other,
        });
    }
}

/// The text collapsed, and the part of it before the first line that starts with `⎿`.
fn typed(text: String, ts: i64) -> Item {
    typed_as(text, ts, false)
}

fn typed_as(text: String, ts: i64, queued: bool) -> Item {
    let before: Vec<&str> = text
        .lines()
        .take_while(|l| !l.trim_start().starts_with('⎿'))
        .collect();
    Item::Typed {
        shown: collapse(&before.join("\n")),
        first: collapse(text.lines().next().unwrap_or_default()),
        text: collapse(&text),
        images: 0,
        ts,
        queued,
    }
}

/// A message that arrived while the agent worked is recorded as an attachment when the turn
/// absorbs it: a typed one, or a task notification.
fn queued_item(entry: &Value, ts: i64, out: &mut Vec<Item>) {
    let attachment = &entry["attachment"];
    let Some(text) = attachment["prompt"].as_str().map(str::trim) else {
        return;
    };
    if attachment["type"] != "queued_command" {
        return;
    }
    if text.starts_with("<task-notification>") {
        out.extend(notice(text, ts));
    } else if (attachment["origin"]["kind"] == "human"
        || attachment["commandMode"] == "task-notification")
        && !text.is_empty()
        && !text.starts_with('<')
    {
        // A plain sentence of a task notification is drawn as a user row.
        out.push(typed_as(text.to_string(), ts, true));
    }
}

/// A queued message and the typed one that absorbs it are one event on screen: the queued copy
/// goes when the same text is typed within ten minutes after it. True for each item that goes.
fn queued_copies(items: &[Item]) -> Vec<bool> {
    const WINDOW_MS: i64 = 600_000;
    let later_typed = |at: usize, text: &str, ts: i64| {
        items[at + 1..].iter().any(|i| {
            matches!(i, Item::Typed { text: t, queued: false, ts: t_ts, .. } if t == text && *t_ts >= ts && *t_ts - ts <= WINDOW_MS)
        })
    };
    items
        .iter()
        .enumerate()
        .map(|(at, i)| matches!(i, Item::Typed { text, queued: true, ts, .. } if later_typed(at, text, *ts)))
        .collect()
}

/// `<teammate-message teammate_id="x" …>{"type":"idle_notification","result":"…"}`: the screen
/// draws it as `Teammate @x finished <result>`.
fn teammate_notice(text: &str, ts: i64) -> Option<Item> {
    // One entry may hold several messages, the caller splits them.
    let id = between(text, "teammate_id=\"", "\"")?;
    let body: Value = serde_json::from_str(
        text.split_once('\n')?
            .1
            .split("</teammate-message>")
            .next()?
            .trim(),
    )
    .ok()?;
    if body["type"] != "idle_notification" {
        return None;
    }
    let summary = match body["failureReason"].as_str() {
        Some(reason) if body["idleReason"] == "failed" => {
            format!("Teammate @{id} failed: {reason}")
        }
        _ => format!("Teammate @{id} finished {}", body["result"].as_str()?),
    };
    let summary = collapse(&summary);
    Some(Item::Notice {
        body: summary.clone(),
        summary,
        ts,
    })
}

fn notice(text: &str, ts: i64) -> Option<Item> {
    let summary = collapse(&between(text, "<summary>", "</summary>")?);
    let summary = monitor_row(&summary, text).unwrap_or(summary);
    Some(Item::Notice {
        summary,
        body: collapse(text),
        ts,
    })
}

/// A Monitor notification `Monitor event: "name"` with its `<event>` is drawn as
/// `Monitor event: <first line of the event> · name`.
fn monitor_row(summary: &str, text: &str) -> Option<String> {
    let name = summary
        .strip_prefix("Monitor event: \"")?
        .strip_suffix('"')?;
    let event = between(text, "<event>", "</event>")?;
    let first = event.lines().next().unwrap_or_default();
    let first = first
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    Some(collapse(&format!("Monitor event: {first} · {name}")))
}

/// The text with the info string of each fence opening line cut, the fence content kept.
fn without_fence_info(text: &str) -> String {
    let mut open = false;
    text.lines()
        .map(|line| {
            let fence = line.trim_start().starts_with("```");
            if fence {
                open = !open;
            }
            if fence && open {
                "```"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assistant_items(entry: &Value, ts: i64, out: &mut Vec<Item>) {
    let Some(blocks) = entry["message"]["content"].as_array() else {
        return;
    };
    for b in blocks {
        match b["type"].as_str() {
            Some("text") => {
                let text = b["text"].as_str().unwrap_or_default();
                out.push(Item::Part {
                    words: words(text),
                    shown: words(&without_fence_info(text)),
                    ts,
                });
            }
            Some("thinking") => {
                let words = words(b["thinking"].as_str().unwrap_or_default());
                out.push(Item::Thinking { words, ts });
            }
            Some("tool_use") => {
                let mut values = Vec::new();
                leaves(&b["input"], &mut values);
                let id = b["id"].as_str().unwrap_or_default().to_string();
                let name = b["name"].as_str().unwrap_or_default().to_string();
                let command = match name.as_str() {
                    "Bash" => collapse(b["input"]["command"].as_str().unwrap_or_default()),
                    _ => String::new(),
                };
                let chain = match name.as_str() {
                    "Bash" => b["input"]["command"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    _ => String::new(),
                };
                let cwd = entry["cwd"].as_str().unwrap_or_default().to_string();
                let asked: Vec<String> = b["input"]["questions"]
                    .as_array()
                    .map(|qs| {
                        qs.iter()
                            .map(|q| {
                                let labels: Vec<&str> = q["options"]
                                    .as_array()
                                    .map(|o| o.iter().filter_map(|o| o["label"].as_str()).collect())
                                    .unwrap_or_default();
                                collapse(&format!(
                                    "{} ({})",
                                    q["question"].as_str().unwrap_or_default(),
                                    labels.join(" / ")
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let agent = matches!(name.as_str(), "Agent" | "Task").then(|| {
                    (
                        collapse(b["input"]["subagent_type"].as_str().unwrap_or_default()),
                        collapse(b["input"]["description"].as_str().unwrap_or_default()),
                    )
                });
                out.push(Item::ToolUse {
                    id,
                    name,
                    values,
                    command,
                    chain,
                    cwd,
                    asked,
                    agent,
                    ts,
                });
            }
            _ => {}
        }
    }
}

/// The items of a transcript with the session each belongs to (PLAN P1d).
pub(super) struct Read {
    pub items: Vec<Item>,
    /// Per item, when its session started: the earliest stamped line of its `sessionId`. `None`
    /// for an item whose line carries no session id, it is never refused by its session.
    pub session_start: Vec<Option<i64>>,
    /// Each session id with its start.
    pub starts: BTreeMap<String, i64>,
}

/// The items of a transcript, side chains and lines that are not JSON left out, with the session
/// of every item.
pub(super) fn read_with_sessions(jsonl: &str) -> Read {
    let mut out = Vec::new();
    let mut sessions: Vec<Option<String>> = Vec::new();
    let mut starts: BTreeMap<String, i64> = BTreeMap::new();
    // Claude Code writes a call again when its message is rewritten, the id is the same.
    let mut seen_calls = std::collections::HashSet::new();
    for line in jsonl.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(ts) = timestamp(&entry) else {
            continue;
        };
        let session = entry["sessionId"].as_str().map(str::to_string);
        if let Some(id) = &session {
            let start = starts.entry(id.clone()).or_insert(ts);
            *start = (*start).min(ts);
        }
        if entry["isSidechain"] == true {
            continue;
        }
        match entry["type"].as_str() {
            Some("user") => user_items(&entry, ts, &mut out),
            Some("assistant") => {
                let mut items = Vec::new();
                assistant_items(&entry, ts, &mut items);
                out.extend(items.into_iter().filter(|item| match item {
                    Item::ToolUse { id, name, .. } => {
                        name != "ToolSearch" && seen_calls.insert(id.clone())
                    }
                    _ => true,
                }));
            }
            Some("attachment") => queued_item(&entry, ts, &mut out),
            // A slash command Claude Code ran itself (`/rename`, `/compact`, `/login`).
            Some("system") if entry["subtype"] == "local_command" => {
                let content = entry["content"].as_str().unwrap_or_default();
                if content.starts_with("<command-name>") {
                    out.extend(command_text(content).map(|text| typed(text, ts)));
                }
            }
            // `Usage limit reached · continuing automatically at 6:20pm · esc to cancel`
            Some("system") if entry["subtype"] == "informational" => {
                out.extend(entry["content"].as_str().map(|content| Item::Notice {
                    summary: collapse(content),
                    body: collapse(content),
                    ts,
                }));
            }
            _ => {}
        }
        sessions.resize(out.len(), session);
    }
    let drop = queued_copies(&out);
    let (items, session_start) = out
        .into_iter()
        .zip(sessions)
        .zip(drop)
        .filter(|(_, d)| !d)
        .map(|((item, s), _)| (item, s.map(|id| starts[&id])))
        .unzip();
    Read {
        items,
        session_start,
        starts,
    }
}
