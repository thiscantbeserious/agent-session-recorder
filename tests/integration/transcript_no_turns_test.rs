//! A recording with no Claude turn still writes the text it drew as gap entries, and exits 1
//! with `no Claude Code turns found` (PLAN step 0c, R.8 question 14).

use crate::helpers::claude_cast::*;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

fn agr(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agr"))
        .arg("transcript")
        .args(args)
        .env("NO_COLOR", "1")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// A hook error row and a typed `/plugin`, no prompt was ever submitted.
fn no_turn_cast(dir: &Path) -> std::path::PathBuf {
    let mut cast = Cast::new(60, 8);
    cast.out(
        0.5,
        "  \u{23bf}  SessionStart:startup hook error: made-up failure\r\n",
    );
    cast.out(1.0, "\r\n");
    cast.out(1.0, "/plugin");
    cast.write(dir, "noturn.cast")
}

fn roles(jsonl: &str) -> Vec<String> {
    jsonl
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).unwrap()["role"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn a_recording_with_no_turn_writes_its_gaps_to_the_output_file_and_exits_1() {
    let dir = TempDir::new().unwrap();
    let file = no_turn_cast(dir.path());
    let out = dir.path().join("out.jsonl");
    let run = agr(
        dir.path(),
        &[file.to_str().unwrap(), "-o", out.to_str().unwrap()],
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("no Claude Code turns found"), "{stderr}");
    let written = std::fs::read_to_string(&out).unwrap_or_default();
    assert_eq!(roles(&written), vec!["gap", "gap"], "{written}");
    assert!(
        written.contains("hook error") && written.contains("/plugin"),
        "{written}"
    );
}

#[test]
fn a_recording_with_no_turn_writes_its_gaps_to_stdout_and_exits_1() {
    let dir = TempDir::new().unwrap();
    let file = no_turn_cast(dir.path());
    let run = agr(dir.path(), &[file.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("no Claude Code turns found"), "{stderr}");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(roles(&stdout), vec!["gap", "gap"], "{stdout}");
}
