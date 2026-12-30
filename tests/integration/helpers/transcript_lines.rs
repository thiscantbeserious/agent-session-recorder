//! Synthetic lines of a Claude Code transcript for the `--check` tests.

use serde_json::{json, Value};

/// The recording starts at this wall clock time, in milliseconds.
pub const START_MS: i64 = 1_800_000_000_000;

/// An ISO timestamp `secs` seconds after the recording start (negative: before).
pub fn ts(secs: i64) -> String {
    let ms = START_MS + secs * 1000;
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

fn line(value: Value) -> String {
    format!("{value}\n")
}

pub fn typed(text: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": false, "timestamp": ts(secs), "message": {"role": "user", "content": text}}),
    )
}

pub fn sidechain(text: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": true, "timestamp": ts(secs), "message": {"role": "user", "content": text}}),
    )
}

pub fn command(name: &str, args: &str, secs: i64) -> String {
    let content = format!("<command-name>{name}</command-name>\n<command-message>x</command-message>\n<command-args>{args}</command-args>");
    typed(&content, secs)
}

pub fn assistant_text(text: &str, secs: i64) -> String {
    line(
        json!({"type": "assistant", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "assistant", "stop_reason": "end_turn", "content": [{"type": "text", "text": text}]}}),
    )
}

pub fn tool_use(id: &str, name: &str, input: Value, secs: i64) -> String {
    line(
        json!({"type": "assistant", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "assistant", "stop_reason": "tool_use", "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}),
    )
}

pub fn tool_result(id: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}),
    )
}

pub fn bash(id: &str, command: &str, secs: i64) -> String {
    tool_use(id, "Bash", json!({"command": command}), secs)
}

/// A message that arrived while the agent worked, as the transcript records it when the turn
/// absorbs it. A task notification comes from the harness, anything else from the human.
pub fn queued(text: &str, secs: i64) -> String {
    let human = !text.starts_with('<');
    let origin = if human { "human" } else { "task-notification" };
    line(
        json!({"type": "attachment", "isSidechain": false, "timestamp": ts(secs),
        "attachment": {"type": "queued_command", "prompt": text, "origin": {"kind": origin}, "humanTurn": human}}),
    )
}

/// A task notification that is a plain sentence, queued while the agent worked and absorbed by
/// a turn (`Background agent "x" was stopped by the user.`).
pub fn queued_notice(text: &str, secs: i64) -> String {
    line(
        json!({"type": "attachment", "isSidechain": false, "timestamp": ts(secs),
        "attachment": {"type": "queued_command", "prompt": text, "commandMode": "task-notification"}}),
    )
}

/// A background task notification, a user message the agent did not get from the human.
pub fn notification(summary: &str, secs: i64) -> String {
    typed(
        &format!("<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n<summary>{summary}</summary>\n</task-notification>"),
        secs,
    )
}

/// The result of a Bash call that was started in the background as task `task`.
pub fn background_result(id: &str, task: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id,
        "content": format!("Command running in background with ID: {task}. Output is being written to: /tmp/x")}]}}),
    )
}

/// A teammate's idle notification, a user message of a team lead session.
pub fn teammate_idle(id: &str, result: &str, secs: i64) -> String {
    let body = serde_json::json!({"type": "idle_notification", "from": id, "result": result});
    typed(
        &format!(
            "<teammate-message teammate_id=\"{id}\" color=\"green\">\n{body}\n</teammate-message>"
        ),
        secs,
    )
}

/// A tool result with a text content, for tools whose answer is compared.
pub fn tool_result_text(id: &str, text: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": false, "timestamp": ts(secs),
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": text}]}}),
    )
}

/// A teammate's idle notification of a teammate that failed, with the reason it stopped.
pub fn teammate_failed(id: &str, reason: &str, secs: i64) -> String {
    let body = serde_json::json!({"type": "idle_notification", "from": id, "idleReason": "failed", "failureReason": reason});
    typed(
        &format!(
            "<teammate-message teammate_id=\"{id}\" color=\"green\">\n{body}\n</teammate-message>"
        ),
        secs,
    )
}

/// An informational system entry of the session, drawn as a notice row.
pub fn system_notice(content: &str, secs: i64) -> String {
    line(
        json!({"type": "system", "subtype": "informational", "level": "notice", "content": content,
        "isMeta": false, "timestamp": ts(secs)}),
    )
}

/// A `Bash` call of an entry that ran in `cwd`.
pub fn bash_in(id: &str, command: &str, cwd: &str, secs: i64) -> String {
    line(
        json!({"type": "assistant", "isSidechain": false, "timestamp": ts(secs), "cwd": cwd,
        "message": {"role": "assistant", "stop_reason": "tool_use", "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}),
    )
}

/// A slash command that Claude Code ran locally, recorded as a `system` entry (measured on the
/// archive: `/rename`, `/compact`, `/login`, `/toolhub`).
pub fn local_command(name: &str, args: &str, secs: i64) -> String {
    let content = format!(
        "<command-name>/{name}</command-name>\n            <command-message>{name}</command-message>\n            <command-args>{args}</command-args>"
    );
    line(
        json!({"type": "system", "subtype": "local_command", "isSidechain": false,
        "timestamp": ts(secs), "content": content, "level": "info"}),
    )
}

/// A typed message with a pasted image: the text block and the image block of one message.
pub fn typed_with_image(text: &str, secs: i64) -> String {
    line(
        json!({"type": "user", "isSidechain": false, "timestamp": ts(secs), "message": {"role": "user",
        "content": [{"type": "text", "text": text}, {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}}]}}),
    )
}
