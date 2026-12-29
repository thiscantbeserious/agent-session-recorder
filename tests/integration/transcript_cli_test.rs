//! Integration tests for `agr transcript`: output, files, failures and the golden outputs.

use crate::helpers::claude_cast::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

struct Run {
    out: Output,
}

impl Run {
    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.out.stdout).to_string()
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.out.stderr).to_string()
    }

    fn code(&self) -> i32 {
        self.out.status.code().unwrap_or(-1)
    }
}

fn agr(home: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_agr"))
        .arg("transcript")
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Run { out }
}

/// Like `agr`, with `AGR_CHECK_COVERAGE` set.
fn agr_coverage(home: &Path, args: &[&str], coverage: &Path) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_agr"))
        .arg("transcript")
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("AGR_CHECK_COVERAGE", coverage)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Run { out }
}

fn inline_cast() -> Cast {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("list the files"));
    cast.out(1.0, tool_collapsed("Read(a)", "Read 3 files"));
    cast.out(1.0, answer("Three files."));
    cast.out(1.0, footer(40));
    cast
}

fn fullscreen_cast() -> Cast {
    let mut cast = Cast::new(40, 12);
    cast.out(0.1, "\x1b[?1049h");
    let page = |parts: &[String]| frame(40, 12, &rows(parts));
    cast.out(1.0, page(&[user("list the files")]));
    cast.out(
        1.0,
        page(&[
            user("list the files"),
            tool_collapsed("Read(a)", "Read 3 files"),
        ]),
    );
    let all = [
        user("list the files"),
        tool_collapsed("Read(a)", "Read 3 files"),
        answer("Three files."),
    ];
    cast.out(1.0, page(&all));
    cast
}

fn sha(path: &Path) -> String {
    format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()))
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

fn one_line(text: &str) -> bool {
    text.lines().count() == 1 && text.ends_with('\n')
}

#[test]
fn golden_inline() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "inline.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(run.code(), 0, "{}", run.stderr());
    insta::assert_snapshot!("golden_inline", run.stdout());
}

#[test]
fn golden_fullscreen() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "fullscreen.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(run.code(), 0, "{}", run.stderr());
    insta::assert_snapshot!("golden_fullscreen", run.stdout());
}

#[test]
fn two_runs_byte_identical() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "a.cast.gz");
    let first = agr(dir.path(), &[file.to_str().unwrap()]);
    let second = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(first.out.stdout, second.out.stdout);
    assert!(!first.out.stdout.is_empty());
}

#[test]
fn output_flag_writes_only_that_file() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let before = listing(dir.path());
    let out = dir.path().join("turns.jsonl");
    let run = agr(
        dir.path(),
        &[file.to_str().unwrap(), "--output", out.to_str().unwrap()],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert_eq!(run.stdout(), "");
    let mut want = before;
    want.push("turns.jsonl".into());
    want.sort();
    assert_eq!(listing(dir.path()), want);
    assert!(std::fs::read_to_string(out)
        .unwrap()
        .contains("\"role\":\"user\""));
}

#[test]
fn input_unchanged() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast.gz");
    let before = sha(&file);
    agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(sha(&file), before);
}

#[test]
fn refuses_output_over_input() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let before = sha(&file);
    let path = file.to_str().unwrap();
    let run = agr(dir.path(), &[path, "--output", path]);
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write over the recording {path}\n")
    );
    assert_eq!(run.stdout(), "");
    assert_eq!(sha(&file), before);
}

fn assert_fails(run: &Run, message: &str) {
    assert_eq!(run.code(), 1, "{}", run.stderr());
    assert!(one_line(&run.stderr()), "{:?}", run.stderr());
    assert!(run.stderr().contains(message), "{:?}", run.stderr());
    assert_eq!(run.stdout(), "");
}

#[test]
fn not_v3_exits_1_one_line() {
    let dir = TempDir::new().unwrap();
    let file: PathBuf = dir.path().join("old.cast");
    std::fs::write(
        &file,
        "{\"version\": 2, \"width\": 80, \"height\": 24}\n[0.1, \"o\", \"x\"]\n",
    )
    .unwrap();
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_fails(&run, file.to_str().unwrap());
}

#[test]
fn codex_recording_exits_1() {
    let dir = TempDir::new().unwrap();
    let mut cast = Cast::new(40, 8).command("codex");
    cast.out(1.0, user("hi"));
    let file = cast.write(dir.path(), "codex.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_fails(&run, "supports Claude Code recordings only");
}

#[test]
fn no_markers_exits_1() {
    let dir = TempDir::new().unwrap();
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, "plain text\r\n");
    let file = cast.write(dir.path(), "plain.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    // The drawn text is written as gaps now (step 0c), the exit and the message stay.
    assert_eq!(run.code(), 1, "{}", run.stderr());
    assert!(one_line(&run.stderr()), "{:?}", run.stderr());
    assert!(
        run.stderr().contains("no Claude Code turns found"),
        "{:?}",
        run.stderr()
    );
    assert!(!run.stdout().is_empty(), "no gap line written");
    assert!(
        run.stdout().lines().all(|l| l.contains("\"role\":\"gap\"")),
        "{}",
        run.stdout()
    );
}

#[test]
fn newer_version_prints_note_and_succeeds() {
    let dir = TempDir::new().unwrap();
    let mut cast = Cast::new(40, 12);
    cast.out(0.5, banner("2.1.999"));
    cast.out(1.0, user("hello"));
    cast.out(1.0, answer("Hi."));
    cast.out(1.0, footer(40));
    let file = cast.write(dir.path(), "new.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert!(one_line(&run.stderr()), "{:?}", run.stderr());
    assert!(run.stderr().contains("v2.1.999") && run.stderr().contains("best effort"));
    assert!(run.stdout().contains("\"role\":\"assistant\""));
}

#[test]
fn a_tested_version_prints_no_note() {
    let dir = TempDir::new().unwrap();
    let mut cast = Cast::new(40, 12);
    cast.out(0.5, banner("2.1.322"));
    cast.out(1.0, user("hello"));
    cast.out(1.0, answer("Hi."));
    cast.out(1.0, footer(40));
    let file = cast.write(dir.path(), "tested.cast");
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(run.code(), 0);
    assert_eq!(run.stderr(), "");
}

/// A transcript for `inline_cast`, its messages stamped from the cast header timestamp.
fn transcript_for(dir: &Path, answer_text: &str) -> PathBuf {
    let start = 1_700_000_000_i64 * 1000;
    let stamp = |secs: i64| {
        chrono::DateTime::from_timestamp_millis(start + secs * 1000)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    };
    let user = serde_json::json!({"type": "user", "isSidechain": false, "timestamp": stamp(1),
        "message": {"role": "user", "content": "list the files"}});
    let tool = serde_json::json!({"type": "assistant", "isSidechain": false, "timestamp": stamp(2),
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "a"}}]}});
    let result = serde_json::json!({"type": "user", "isSidechain": false, "timestamp": stamp(2),
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "x"}]}});
    let text = serde_json::json!({"type": "assistant", "isSidechain": false, "timestamp": stamp(3),
        "message": {"role": "assistant", "content": [{"type": "text", "text": answer_text}]}});
    let path = dir.join("session.jsonl");
    let lines: Vec<String> = [user, tool, result, text]
        .iter()
        .map(|v| v.to_string())
        .collect();
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

#[test]
fn check_prints_the_report_and_exits_0_when_every_turn_matches() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert!(
        run.stderr()
            .starts_with("check: prompts 1/1 answers 1/1 tools 1/1 wrong 0"),
        "{}",
        run.stderr()
    );
    assert!(run.stdout().contains("\"role\":\"user\""));
}

#[test]
fn check_finds_a_word_the_terminal_broke_at_the_width() {
    // The recording is 40 columns wide, the first row of the answer fills it to the last column
    // and the address goes on in the row below.
    let dir = TempDir::new().unwrap();
    let text = "See https://example.org/path/abcdefghijklmnopqrstuvwxyz ok";
    let drawn = "See https://example.org/path/abcdefghi\r\n  jklmnopqrstuvwxyz ok";
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("list the files"));
    cast.out(1.0, tool_collapsed("Read(a)", "Read 3 files"));
    cast.out(1.0, answer(drawn));
    cast.out(1.0, footer(40));
    let file = cast.write(dir.path(), "wrap.cast");
    let transcript = transcript_for(dir.path(), text);
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert!(run.stderr().contains("answers 1/1"), "{}", run.stderr());
}

#[test]
fn check_prints_the_start_of_each_session_and_the_items_without_one() {
    // PLAN P1d: the start of each session on the cast clock, the earliest stamped line of its
    // `sessionId`, for the gate to compare with the cut. The answer line carries no session id.
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let text = std::fs::read_to_string(&transcript).unwrap();
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            if i < 3 {
                v["sessionId"] = serde_json::json!("cccccccc-3333-4333-8333-333333333333");
            }
            v.to_string()
        })
        .collect();
    std::fs::write(&transcript, lines.join("\n") + "\n").unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    let err = run.stderr();
    let starts: Vec<&str> = err
        .lines()
        .filter(|l| l.starts_with("session start "))
        .collect();
    assert_eq!(starts, ["session start cccccccc 1.000"], "{err}");
    assert!(
        err.lines().any(|l| l == "items without a session id: 1"),
        "{err}"
    );
    // The check line is there, and any `refused` line comes after it (PLAN P1d part 2).
    let lines: Vec<&str> = err.lines().collect();
    let check = lines.iter().position(|l| l.starts_with("check: "));
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("check: ")).count(),
        1,
        "{err}"
    );
    assert!(
        lines
            .iter()
            .enumerate()
            .all(|(i, l)| !l.starts_with("refused ") || Some(i) > check),
        "{err}"
    );
}

/// The `refused` line of a `--check` run, it must come right after the check line (PLAN P1d part 2).
fn refused_line(err: &str) -> String {
    let lines: Vec<&str> = err.lines().collect();
    let check = lines
        .iter()
        .position(|l| l.starts_with("check: "))
        .unwrap_or_else(|| panic!("no check line: {err}"));
    assert_eq!(
        lines.iter().filter(|l| l.starts_with("refused ")).count(),
        1,
        "{err}"
    );
    let next = lines.get(check + 1).copied().unwrap_or_default();
    assert!(next.starts_with("refused "), "{err}");
    next.to_string()
}

#[test]
fn check_prints_how_many_items_a_row_was_drawn_too_early_for_after_the_check_line() {
    // Without a session nothing is refused, the line is printed anyway.
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let args = |t: &Path| {
        vec![
            file.to_str().unwrap().to_string(),
            "--check".to_string(),
            t.to_str().unwrap().to_string(),
        ]
    };
    let run = agr(
        dir.path(),
        &args(&transcript)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    let line = refused_line(&run.stderr());
    assert!(
        line == "refused before-session 0" || line.starts_with("refused before-session 0 "),
        "{line}"
    );
    // The answer of a session that starts a day later: the row drawn at 3 s cannot show it.
    let text = std::fs::read_to_string(&transcript).unwrap();
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            if i == 3 {
                v["sessionId"] = serde_json::json!("dddddddd-4444-4444-8444-444444444444");
                v["timestamp"] = serde_json::json!("2023-11-15T22:13:23.000Z");
            }
            v.to_string()
        })
        .collect();
    std::fs::write(&transcript, lines.join("\n") + "\n").unwrap();
    let run = agr(
        dir.path(),
        &args(&transcript)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    let err = run.stderr();
    let line = refused_line(&err);
    assert!(
        line == "refused before-session 1" || line.starts_with("refused before-session 1 "),
        "{err}"
    );
    let listed: Vec<&str> = err
        .lines()
        .filter(|l| l.starts_with("listed: refused-before-session: answer three files [not held, stamp after end, margin "))
        .collect();
    assert_eq!(listed.len(), 1, "{err}");
}

#[test]
fn check_prints_how_many_holds_it_refused_after_the_recording_end_in_the_refused_line() {
    // The cast reads as clamped, its upper end is the time the file was written (now): the answer
    // is stamped years after that, the row that shows it may not hold it.
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let text = std::fs::read_to_string(&transcript).unwrap();
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            if i == 3 {
                v["timestamp"] = serde_json::json!("2099-01-01T00:00:00.000Z");
            }
            v.to_string()
        })
        .collect();
    std::fs::write(&transcript, lines.join("\n") + "\n").unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ],
    );
    let err = run.stderr();
    assert_eq!(
        refused_line(&err),
        "refused before-session 0 after-recording 1",
        "{err}"
    );
    // The moved pairings line follows the refused line: the row lost its item and enters wrong,
    // one changed fate, nothing moved.
    let lines: Vec<&str> = err.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("refused "))
        .unwrap();
    assert_eq!(
        lines.get(at + 1),
        Some(&"moved pairings 0 changed fates 1 changed items 0 passes 2"),
        "{err}"
    );
    let listed: Vec<&str> = err
        .lines()
        .filter(|l| {
            l.starts_with("listed: refused-after-recording: answer three files [held by seq ")
        })
        .collect();
    assert_eq!(listed.len(), 1, "{err}");
}

#[test]
fn check_exits_1_on_a_wrong_turn() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Nothing like it.");
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 1);
    assert!(run.stderr().contains("wrong 1"), "{}", run.stderr());
    assert!(
        run.stderr().contains("no match: Assistant"),
        "each problem is listed: {}",
        run.stderr()
    );
    assert!(
        run.stdout().contains("\"role\":\"assistant\""),
        "the turns are still printed"
    );
}

#[test]
fn check_with_a_missing_transcript_fails_in_one_line() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let run = agr(
        dir.path(),
        &[file.to_str().unwrap(), "--check", "/nonexistent/x.jsonl"],
    );
    assert_fails(&run, "/nonexistent/x.jsonl");
}

/// Decision 42: `--check` given several times is one session chain in the order given.
#[test]
fn check_given_twice_reads_the_files_as_one_chain() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let whole = std::fs::read_to_string(transcript_for(dir.path(), "Three files.")).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    let (first, second) = (dir.path().join("a.jsonl"), dir.path().join("b.jsonl"));
    std::fs::write(&first, lines[..3].join("\n") + "\n").unwrap();
    std::fs::write(&second, lines[3..].join("\n") + "\n").unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            first.to_str().unwrap(),
            "--check",
            second.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert!(
        run.stderr()
            .starts_with("check: prompts 1/1 answers 1/1 tools 1/1 wrong 0"),
        "{}",
        run.stderr()
    );
    // One file of the chain missing fails in one line, before anything is printed.
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            first.to_str().unwrap(),
            "--check",
            "/nonexistent/x.jsonl",
        ],
    );
    assert_eq!(run.code(), 1);
    assert!(run.stderr().contains("cannot read /nonexistent/x.jsonl"));
}

#[test]
fn debug_unshown_writes_a_side_file_and_leaves_the_turns_identical() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "d.cast");
    let plain = agr(dir.path(), &[file.to_str().unwrap()]);
    let side = dir.path().join("unshown.jsonl");
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--debug-unshown",
            side.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert_eq!(run.out.stdout, plain.out.stdout);
    let text = std::fs::read_to_string(&side).unwrap();
    text.lines()
        .for_each(|l| assert!(l.starts_with('{') && l.contains("\"rule\""), "{l}"));
}

#[test]
fn refuses_debug_unshown_over_input() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let before = sha(&file);
    let path = file.to_str().unwrap();
    let run = agr(dir.path(), &[path, "--debug-unshown", path]);
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing over the recording {path}\n")
    );
    assert_eq!(sha(&file), before);
}

#[test]
fn refuses_debug_unshown_over_output() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("turns.jsonl");
    std::fs::write(&out, "keep me\n").unwrap();
    let before = sha(&out);
    let out_path = out.to_str().unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--output",
            out_path,
            "--debug-unshown",
            out_path,
        ],
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing over the output {out_path}\n")
    );
    assert_eq!(sha(&out), before);
}

#[test]
fn debug_unshown_leaves_the_output_file_identical() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "f.cast");
    let (plain, with) = (dir.path().join("a.jsonl"), dir.path().join("b.jsonl"));
    let side = dir.path().join("side.jsonl");
    let path = file.to_str().unwrap();
    agr(dir.path(), &[path, "--output", plain.to_str().unwrap()]);
    let run = agr(
        dir.path(),
        &[
            path,
            "--output",
            with.to_str().unwrap(),
            "--debug-unshown",
            side.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    assert_eq!(
        std::fs::read(&plain).unwrap(),
        std::fs::read(&with).unwrap()
    );
}

#[test]
fn refuses_debug_unshown_equal_to_an_output_that_does_not_exist_yet() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("new.jsonl");
    let out_path = out.to_str().unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--output",
            out_path,
            "--debug-unshown",
            out_path,
        ],
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing over the output {out_path}\n")
    );
    assert!(!out.exists());
}

#[test]
fn refuses_debug_unshown_named_through_a_dot_dot_for_a_new_output() {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("new.jsonl");
    let alias = dir.path().join("sub").join("..").join("new.jsonl");
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--debug-unshown",
            alias.to_str().unwrap(),
        ],
    );
    assert_eq!(run.code(), 1, "{}", run.stderr());
    assert!(!out.exists());
}

#[test]
fn refuses_debug_unshown_that_is_a_dangling_symlink_to_the_output() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("new.jsonl");
    let link = dir.path().join("debug.jsonl");
    std::os::unix::fs::symlink(&out, &link).unwrap();
    let link_path = link.to_str().unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--debug-unshown",
            link_path,
        ],
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing to a symbolic link {link_path}\n")
    );
    assert!(!out.exists());
}

#[test]
fn refuses_debug_unshown_that_is_a_hard_link_to_the_input() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let link = dir.path().join("debug.jsonl");
    std::fs::hard_link(&file, &link).unwrap();
    let before = sha(&file);
    let link_path = link.to_str().unwrap();
    let run = agr(
        dir.path(),
        &[file.to_str().unwrap(), "--debug-unshown", link_path],
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing over the recording {link_path}\n")
    );
    assert_eq!(sha(&file), before);
}

#[test]
fn refuses_debug_unshown_that_is_a_hard_link_to_the_output() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("turns.jsonl");
    std::fs::write(&out, "keep me\n").unwrap();
    let link = dir.path().join("debug.jsonl");
    std::fs::hard_link(&out, &link).unwrap();
    let before = sha(&out);
    let link_path = link.to_str().unwrap();
    let run = agr(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--debug-unshown",
            link_path,
        ],
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!("refusing to write the debug listing over the output {link_path}\n")
    );
    assert_eq!(sha(&out), before);
}

#[test]
fn coverage_is_written_and_leaves_the_turns_and_the_report_identical() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let args = [
        file.to_str().unwrap(),
        "--check",
        transcript.to_str().unwrap(),
    ];
    let plain = agr(dir.path(), &args);
    let side = dir.path().join("coverage.jsonl");
    let with = agr_coverage(dir.path(), &args, &side);
    assert_eq!(with.code(), 0, "{}", with.stderr());
    assert_eq!(plain.stdout(), with.stdout());
    assert_eq!(plain.stderr(), with.stderr());
    let text = std::fs::read_to_string(&side).unwrap();
    assert!(text.lines().count() >= 2, "{text}");
    text.lines()
        .for_each(|l| assert!(l.starts_with('{') && l.contains("\"how\""), "{l}"));
}

#[test]
fn coverage_refuses_to_overwrite_the_recording_the_output_or_the_transcript() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let out = dir.path().join("turns.jsonl");
    std::fs::write(&out, "keep me\n").unwrap();
    let (rec_sha, out_sha, tr_sha) = (sha(&file), sha(&out), sha(&transcript));
    let args = |extra: &[&str]| {
        let mut v = vec![
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
        ];
        v.extend_from_slice(extra);
        v.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    };
    let run = |target: &Path, extra: &[&str]| {
        let owned = args(extra);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        agr_coverage(dir.path(), &refs, target)
    };
    let over_recording = run(&file, &[]);
    assert_eq!(over_recording.code(), 1);
    assert_eq!(
        over_recording.stderr(),
        format!(
            "refusing to write the coverage over the recording {}\n",
            file.display()
        )
    );
    let over_output = run(&out, &["--output", out.to_str().unwrap()]);
    assert_eq!(over_output.code(), 1);
    assert_eq!(
        over_output.stderr(),
        format!(
            "refusing to write the coverage over the output {}\n",
            out.display()
        )
    );
    let over_transcript = run(&transcript, &[]);
    assert_eq!(over_transcript.code(), 1);
    assert_eq!(
        over_transcript.stderr(),
        format!(
            "refusing to write the coverage over the transcript {}\n",
            transcript.display()
        )
    );
    assert_eq!(
        (sha(&file), sha(&out), sha(&transcript)),
        (rec_sha, out_sha, tr_sha)
    );
}

#[test]
fn coverage_refuses_the_file_debug_unshown_writes() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let side = dir.path().join("side.jsonl");
    let run = agr_coverage(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
            "--debug-unshown",
            side.to_str().unwrap(),
        ],
        &side,
    );
    assert_eq!(run.code(), 1);
    assert_eq!(
        run.stderr(),
        format!(
            "refusing to write the coverage over the debug listing {}\n",
            side.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn coverage_refuses_a_symlink_and_a_hard_link_to_a_file_it_must_not_touch() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let before = (sha(&file), sha(&transcript));
    let args = [
        file.to_str().unwrap(),
        "--check",
        transcript.to_str().unwrap(),
    ];
    let link = dir.path().join("link.jsonl");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let through = agr_coverage(dir.path(), &args, &link);
    assert_eq!(through.code(), 1);
    assert!(
        through
            .stderr()
            .starts_with("refusing to write the coverage"),
        "{}",
        through.stderr()
    );
    let hard = dir.path().join("hard.jsonl");
    std::fs::hard_link(&transcript, &hard).unwrap();
    let over_hard = agr_coverage(dir.path(), &args, &hard);
    assert_eq!(over_hard.code(), 1);
    assert!(
        over_hard
            .stderr()
            .starts_with("refusing to write the coverage"),
        "{}",
        over_hard.stderr()
    );
    assert_eq!((sha(&file), sha(&transcript)), before);
}

/// The entries file `AGR_CHECK_COVERAGE` names, one record per output entry (R.10.1 part 1b).
fn entries_of(coverage: &Path) -> PathBuf {
    let mut name = coverage.as_os_str().to_owned();
    name.push(".entries");
    PathBuf::from(name)
}

#[test]
fn the_entries_file_holds_one_record_per_output_entry_with_its_block() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "in.cast");
    let out = dir.path().join("turns.jsonl");
    let side = dir.path().join("coverage.jsonl");
    let run = agr_coverage(
        dir.path(),
        &[file.to_str().unwrap(), "--output", out.to_str().unwrap()],
        &side,
    );
    assert_eq!(run.code(), 0, "{}", run.stderr());
    let turns: Vec<serde_json::Value> = std::fs::read_to_string(&out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let records: Vec<serde_json::Value> = std::fs::read_to_string(entries_of(&side))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(records.len(), turns.len(), "{records:?}");
    for (i, (r, t)) in records.iter().zip(&turns).enumerate() {
        assert_eq!(r["entry"], i, "{r}");
        assert_eq!(r["entry"], t["seq"], "{r}");
        assert_eq!(r["role"], t["role"], "{r}");
        assert_eq!(r["time"], t["time"], "{r}");
        assert!(r["running"].is_boolean(), "{r}");
        assert!(r.get("block").is_some(), "{r}");
    }
    assert!(records.iter().any(|r| r["block"].is_u64()), "{records:?}");
}

#[test]
fn the_entries_file_is_written_without_a_check_and_not_without_the_variable() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let side = dir.path().join("coverage.jsonl");
    let plain = agr(dir.path(), &[file.to_str().unwrap()]);
    assert_eq!(plain.code(), 0, "{}", plain.stderr());
    assert!(!entries_of(&side).exists());
    let with = agr_coverage(dir.path(), &[file.to_str().unwrap()], &side);
    assert_eq!(with.code(), 0, "{}", with.stderr());
    assert_eq!(plain.stdout(), with.stdout());
    assert!(entries_of(&side).exists());
    assert!(!side.exists(), "the coverage file needs a check");
}

#[test]
fn the_entries_file_refuses_the_output_and_a_symlink() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let side = dir.path().join("x");
    let out = entries_of(&side);
    std::fs::write(&out, "keep me\n").unwrap();
    let before = sha(&out);
    let over = agr_coverage(
        dir.path(),
        &[file.to_str().unwrap(), "--output", out.to_str().unwrap()],
        &side,
    );
    assert_eq!(over.code(), 1);
    assert_eq!(
        over.stderr(),
        format!(
            "refusing to write the entries over the output {}\n",
            out.display()
        )
    );
    assert_eq!(sha(&out), before);
    #[cfg(unix)]
    {
        let keep = dir.path().join("keep.txt");
        std::fs::write(&keep, "keep me\n").unwrap();
        let kept = sha(&keep);
        let side = dir.path().join("y");
        std::os::unix::fs::symlink(&keep, entries_of(&side)).unwrap();
        let through = agr_coverage(dir.path(), &[file.to_str().unwrap()], &side);
        assert_eq!(through.code(), 1);
        assert!(
            through
                .stderr()
                .starts_with("refusing to write the entries through a symlink"),
            "{}",
            through.stderr()
        );
        assert_eq!(sha(&keep), kept);
    }
}

#[test]
fn the_entries_file_refuses_the_recording() {
    let dir = TempDir::new().unwrap();
    let cast = inline_cast().write(dir.path(), "in.cast");
    let side = dir.path().join("x");
    let file = entries_of(&side);
    std::fs::copy(&cast, &file).unwrap();
    let before = sha(&file);
    let run = agr_coverage(dir.path(), &[file.to_str().unwrap()], &side);
    assert_eq!(run.code(), 1);
    // The odd extension adds a warning line first.
    assert!(
        run.stderr().ends_with(&format!(
            "refusing to write the entries over the recording {}\n",
            file.display()
        )),
        "{}",
        run.stderr()
    );
    assert_eq!(sha(&file), before);
}

fn lines_of(coverage: &Path) -> PathBuf {
    let mut name = coverage.as_os_str().to_owned();
    name.push(".lines");
    PathBuf::from(name)
}

#[test]
fn the_lines_file_has_one_record_per_printed_problem_and_listed_line() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Nothing like it.");
    let side = dir.path().join("coverage.jsonl");
    let args = [
        file.to_str().unwrap(),
        "--check",
        transcript.to_str().unwrap(),
    ];
    let plain = agr(dir.path(), &args);
    let with = agr_coverage(dir.path(), &args, &side);
    assert_eq!(with.code(), 1);
    assert_eq!(
        plain.stderr(),
        with.stderr(),
        "the printed lines stay equal"
    );
    let records: Vec<serde_json::Value> = std::fs::read_to_string(lines_of(&side))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!records.is_empty());
    let printed = with.stderr();
    for (i, r) in records.iter().enumerate() {
        let text = r["text"].as_str().unwrap();
        assert!(printed.lines().any(|l| l == text), "{r} not printed");
        assert_eq!(
            r["n"],
            records[..i]
                .iter()
                .filter(|p| p["kind"] == r["kind"])
                .count()
        );
        for key in ["entry", "block", "turn_entry", "turn_block", "item"] {
            assert!(r.get(key).is_some(), "{r}");
        }
    }
    assert!(records
        .iter()
        .any(|r| r["kind"] == "problem" && r["entry"].is_u64()));
    assert!(!lines_of(&dir.path().join("none.jsonl")).exists());
}

#[test]
fn the_lines_file_refuses_the_output_and_a_symlink() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let side = dir.path().join("x");
    let out = lines_of(&side);
    std::fs::write(&out, "keep me\n").unwrap();
    let before = sha(&out);
    let over = agr_coverage(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--check",
            transcript.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
        ],
        &side,
    );
    assert_eq!(over.code(), 1);
    assert_eq!(
        over.stderr(),
        format!(
            "refusing to write the lines over the output {}\n",
            out.display()
        )
    );
    assert_eq!(sha(&out), before);
    #[cfg(unix)]
    {
        let keep = dir.path().join("keep.txt");
        std::fs::write(&keep, "keep me\n").unwrap();
        let kept = sha(&keep);
        let side = dir.path().join("y");
        std::os::unix::fs::symlink(&keep, lines_of(&side)).unwrap();
        let through = agr_coverage(
            dir.path(),
            &[
                file.to_str().unwrap(),
                "--check",
                transcript.to_str().unwrap(),
            ],
            &side,
        );
        assert_eq!(through.code(), 1);
        assert!(
            through
                .stderr()
                .starts_with("refusing to write the lines through a symlink"),
            "{}",
            through.stderr()
        );
        assert_eq!(sha(&keep), kept);
    }
}

#[test]
fn the_entries_file_is_written_together_with_a_check_and_the_coverage_file() {
    let dir = TempDir::new().unwrap();
    let file = fullscreen_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let out = dir.path().join("turns.jsonl");
    let side = dir.path().join("coverage.jsonl");
    let args = [
        file.to_str().unwrap(),
        "--check",
        transcript.to_str().unwrap(),
        "--output",
        out.to_str().unwrap(),
    ];
    let plain = agr(dir.path(), &args);
    let plain_turns = std::fs::read(&out).unwrap();
    let with = agr_coverage(dir.path(), &args, &side);
    assert_eq!(plain.code(), with.code(), "{}", with.stderr());
    assert_eq!(
        plain.stderr(),
        with.stderr(),
        "the printed report stays equal"
    );
    assert_eq!(std::fs::read(&out).unwrap(), plain_turns);
    assert!(side.exists(), "the coverage file is written with a check");
    let turns = std::fs::read_to_string(&out).unwrap().lines().count();
    let records = std::fs::read_to_string(entries_of(&side)).unwrap();
    assert_eq!(records.lines().count(), turns, "{records}");
}

/// `agr transcript` with `AGR_CHECK_COVERAGE` and `AGR_UNSHOWN_DROPS` set.
fn agr_coverage_drops(home: &Path, args: &[&str], coverage: &Path, drops: &Path) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_agr"))
        .arg("transcript")
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("AGR_CHECK_COVERAGE", coverage)
        .env("AGR_UNSHOWN_DROPS", drops)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Run { out }
}

#[test]
fn the_entries_file_refuses_a_transcript_the_debug_listing_and_the_drop_times() {
    let dir = TempDir::new().unwrap();
    let file = inline_cast().write(dir.path(), "in.cast");
    let transcript = transcript_for(dir.path(), "Three files.");
    let side = dir.path().join("x");
    let target = entries_of(&side);
    let refused = |run: &Run, what: &str| {
        assert_eq!(run.code(), 1, "{}", run.stderr());
        assert!(
            run.stderr().ends_with(&format!(
                "refusing to write the entries over the {what} {}\n",
                target.display()
            )),
            "{}",
            run.stderr()
        );
    };
    // A transcript that sits where the entries file goes.
    std::fs::copy(&transcript, &target).unwrap();
    let before = sha(&target);
    let run = agr_coverage(
        dir.path(),
        &[file.to_str().unwrap(), "--check", target.to_str().unwrap()],
        &side,
    );
    refused(&run, "transcript");
    assert_eq!(sha(&target), before);
    // The debug listing named like the entries file.
    std::fs::write(&target, "keep me\n").unwrap();
    let before = sha(&target);
    let run = agr_coverage(
        dir.path(),
        &[
            file.to_str().unwrap(),
            "--debug-unshown",
            target.to_str().unwrap(),
        ],
        &side,
    );
    refused(&run, "debug listing");
    assert_eq!(sha(&target), before);
    // The drop times named like the entries file.
    let run = agr_coverage_drops(dir.path(), &[file.to_str().unwrap()], &side, &target);
    refused(&run, "drop times");
    assert_eq!(sha(&target), before);
    // The drop times file is another path to the entries file: a hard link and a symlink.
    #[cfg(unix)]
    {
        let hard = dir.path().join("hard.drops");
        std::fs::hard_link(&target, &hard).unwrap();
        let run = agr_coverage_drops(dir.path(), &[file.to_str().unwrap()], &side, &hard);
        refused(&run, "drop times");
        assert_eq!(sha(&target), before);
        let link = dir.path().join("link.drops");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let run = agr_coverage_drops(dir.path(), &[file.to_str().unwrap()], &side, &link);
        assert_eq!(run.code(), 1, "{}", run.stderr());
        assert!(
            run.stderr().ends_with(&format!(
                "refusing to write the coverage through a symlink {}\n",
                link.display()
            )),
            "{}",
            run.stderr()
        );
        assert_eq!(sha(&target), before);
    }
}
