//! `cargo xtask live-check`: record scripted Claude Code sessions in tmux and check every
//! recording with `agr transcript --check` (ADR 8.1). One invocation is one pass.

mod cases;
pub mod pure;
mod scratch;
mod tmux;

use cases::{steps, Step, ALL};
use pure::{
    args_sh, end_turns, exercised, is_upstream, mangle_dir, ready_step, settings_json, Case,
    ReadyStep,
};
use scratch::Scratch;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tmux::Pane;

/// Seconds to wait for one prompt, ADR 8.1.
const TURN_TIMEOUT: u64 = 120;

pub struct LiveArgs {
    /// Only this session, as `<case>-<renderer>`, for example `qa-inline`.
    pub only: Option<String>,
    /// Keep the scratch dir even when the pass is clean.
    pub keep: bool,
}

enum Status {
    Clean,
    Wrong,
    NotExercised(String),
    Failed(String),
}

struct Outcome {
    label: String,
    status: Status,
    report: String,
}

fn project_dir(s: &Scratch, workdir: &Path) -> PathBuf {
    s.real_home
        .join(".claude/projects")
        .join(mangle_dir(&workdir.to_string_lossy()))
}

/// The session file Claude Code wrote last in this working dir.
fn newest_transcript(dir: &Path) -> Option<PathBuf> {
    let files = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"));
    files
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

fn read(path: &Option<PathBuf>) -> String {
    path.as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default()
}

/// Wait for the input box, answer the trust question of a new folder with yes on the way.
fn wait_ready(pane: &Pane) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(90);
    let mut last = String::new();
    while Instant::now() < end {
        if !pane.alive() {
            return Err(format!(
                "Claude Code exited before the input box, last screen:\n{last}"
            ));
        }
        let screen = pane.screen();
        match ready_step(&screen) {
            ReadyStep::PressEnter => pane.key("Enter")?,
            ReadyStep::PressDown => pane.key("Down")?,
            ReadyStep::Ready => return Ok(()),
            ReadyStep::Wait => {}
        }
        last = screen;
        sleep(Duration::from_millis(700));
    }
    Err(format!(
        "timeout waiting for the input box, last screen:\n{last}"
    ))
}

/// Wait until an assistant entry ended one more turn than before.
fn wait_turn(pane: &Pane, dir: &Path, before: usize) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(TURN_TIMEOUT);
    while Instant::now() < end {
        if end_turns(&read(&newest_transcript(dir))) > before {
            return Ok(());
        }
        if pane.screen().contains("Do you want to") {
            return Err(
                "Claude Code asked for a permission, the allow list does not cover it".to_string(),
            );
        }
        sleep(Duration::from_secs(1));
    }
    Err(format!(
        "timeout, no end_turn within {TURN_TIMEOUT} s, screen:\n{}",
        pane.screen()
    ))
}

fn play(pane: &Pane, dir: &Path, step: &Step) -> Result<(), String> {
    let before = end_turns(&read(&newest_transcript(dir)));
    match step {
        Step::Prompt(text) => {
            pane.type_line(text)?;
            wait_turn(pane, dir, before)
        }
        Step::Interrupt(text, secs) => {
            pane.type_line(text)?;
            sleep(Duration::from_secs(*secs));
            pane.key("Escape")?;
            sleep(Duration::from_secs(3));
            Ok(())
        }
        Step::Resume(filter) => {
            pane.type_line("/resume")?;
            sleep(Duration::from_secs(3));
            pane.type_line(filter)?;
            sleep(Duration::from_secs(5));
            wait_ready(pane)
        }
    }
}

fn claude_args(case: Case) -> Vec<String> {
    let mut args: Vec<String> = [
        "--model",
        "haiku",
        "--setting-sources",
        "project,local",
        "--settings",
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    args.push(settings_json());
    if case == Case::KindsAuto {
        args.extend(["--permission-mode".to_string(), "auto".to_string()]);
    }
    args.extend([
        "--mcp-config".to_string(),
        String::new(),
        "--strict-mcp-config".to_string(),
    ]);
    args
}

/// Record one session, returns the cast file and the transcript of the session.
fn record(
    s: &Scratch,
    case: Case,
    inline: bool,
    resume_id: Option<&str>,
    label: &str,
) -> Result<(PathBuf, PathBuf), String> {
    let workdir = fs::canonicalize(s.workdir(&format!(
        "{}-{}",
        cases::workdir(case),
        if inline { "inline" } else { "fullscreen" }
    ))?)
    .map_err(|e| e.to_string())?;
    let mut args = claude_args(case);
    let at = args
        .iter()
        .position(|a| a.is_empty())
        .expect("mcp config placeholder");
    args[at] = s.mcp_config.to_string_lossy().to_string();
    let args_file = s.root.join(format!("args-{label}.sh"));
    fs::write(&args_file, args_sh(&args)).map_err(|e| e.to_string())?;
    let renderer = if inline {
        ("CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN", "1")
    } else {
        ("CLAUDE_CODE_NO_FLICKER", "1")
    };
    let path = format!(
        "{}:{}",
        s.shim_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let env = [
        ("HOME", s.home.to_string_lossy().to_string()),
        ("TERM", "xterm-256color".to_string()),
        ("AGR_LIVE_ARGS_SH", args_file.to_string_lossy().to_string()),
        (renderer.0, renderer.1.to_string()),
    ];
    // The resume argument is on the recorded command line, as a user types it (header command).
    let visible: Vec<String> = match (case, resume_id) {
        (Case::ResumeStart, Some(id)) => vec!["--resume".to_string(), id.to_string()],
        _ => Vec::new(),
    };
    let command = pure::pane_command(&s.agr.to_string_lossy(), &path, label, &visible);
    let pane = Pane::start(&s.socket, label, &workdir.to_string_lossy(), &env, &command)?;
    let dir = project_dir(s, &workdir);
    let result = (|| {
        wait_ready(&pane)?;
        steps(case)
            .iter()
            .try_for_each(|step| play(&pane, &dir, step))?;
        pane.type_line("/exit")?;
        pane.wait_screen(60, "the recording to finish", |_| !pane.alive())
    })();
    pane.kill();
    result?;
    let transcript = newest_transcript(&dir).ok_or("no transcript was written")?;
    Ok((find_cast(&s.rec, label)?, transcript))
}

fn find_cast(rec: &Path, label: &str) -> Result<PathBuf, String> {
    let dir = rec.join("claude");
    let found = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            name.starts_with(label) && (name.ends_with(".cast") || name.ends_with(".cast.gz"))
        });
    found.ok_or_else(|| format!("no recording named {label} in {}", dir.display()))
}

/// `agr transcript --check`: stdout is the JSONL, stderr the report, the code 1 on a wrong turn.
fn check(s: &Scratch, cast: &Path, transcript: &Path) -> Result<(String, String, bool), String> {
    let out = Command::new(&s.agr)
        .arg("transcript")
        .arg(cast)
        .arg("--check")
        .arg(transcript)
        .env("HOME", &s.home)
        .output()
        .map_err(|e| e.to_string())?;
    let report = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Ok((
        String::from_utf8_lossy(&out.stdout).to_string(),
        report,
        out.status.success(),
    ))
}

/// One session. An upstream error (the API, not the harness) is recorded once more under another
/// name. A second one leaves the case not exercised, it is never a pass.
fn session(s: &Scratch, case: Case, inline: bool, qa_id: &mut Option<String>) -> Outcome {
    let first = attempt(s, case, inline, qa_id, "");
    let upstream = |o: &Outcome| matches!(&o.status, Status::Failed(why) if is_upstream(why));
    if !upstream(&first) {
        return first;
    }
    println!("UPSTREAM {}, recording it once more", first.label);
    let mut second = attempt(s, case, inline, qa_id, "retry-");
    if upstream(&second) {
        second.status = Status::NotExercised("upstream error twice".to_string());
    }
    second
}

fn attempt(
    s: &Scratch,
    case: Case,
    inline: bool,
    qa_id: &mut Option<String>,
    prefix: &str,
) -> Outcome {
    let label = format!(
        "{prefix}{}-{}",
        cases::name(case),
        if inline { "inline" } else { "fullscreen" }
    );
    let fail = |why: String| Outcome {
        label: label.clone(),
        status: Status::Failed(why),
        report: String::new(),
    };
    let (cast, transcript) = match record(s, case, inline, qa_id.as_deref(), &label) {
        Ok(files) => files,
        Err(why) => return fail(why),
    };
    if case == Case::Qa {
        *qa_id = transcript
            .file_stem()
            .map(|n| n.to_string_lossy().to_string());
    }
    let (jsonl, mut report, mut ok) = match check(s, &cast, &transcript) {
        Ok(result) => result,
        Err(why) => return fail(why),
    };
    if matches!(case, Case::Kinds | Case::KindsAuto) {
        // A probe: the table is the result, a wrong turn would only be about the kinds.
        let table = pure::kinds_table(&fs::read_to_string(&transcript).unwrap_or_default(), &jsonl);
        report = format!("\n{}", table.join("\n"));
        ok = true;
    }
    let status = match (
        ok,
        exercised(
            case,
            &fs::read_to_string(&transcript).unwrap_or_default(),
            &jsonl,
        ),
    ) {
        (false, _) => Status::Wrong,
        (true, Err(why)) => Status::NotExercised(why),
        (true, Ok(())) => Status::Clean,
    };
    Outcome {
        label,
        status,
        report,
    }
}

fn wanted(only: &Option<String>, case: Case, inline: bool) -> bool {
    let label = format!(
        "{}-{}",
        cases::name(case),
        if inline { "inline" } else { "fullscreen" }
    );
    only.as_ref().map_or(true, |o| *o == label)
}

/// One pass. Returns `true` when every session was exercised and nothing was wrong.
pub fn run(args: LiveArgs, agr: &Path) -> Result<bool, String> {
    let s = Scratch::create(agr)?;
    println!(
        "scratch dir {} (claude runs with --model haiku on your login)",
        s.root.display()
    );
    let mut outcomes = Vec::new();
    let mut dirs = std::collections::BTreeSet::new();
    for inline in [true, false] {
        let mut qa_id = None;
        let probe = args.only.as_deref().is_some_and(|o| o.starts_with("kinds"));
        let cases: Vec<Case> = if probe {
            vec![Case::Kinds, Case::KindsAuto]
        } else {
            ALL.to_vec()
        };
        for case in cases.into_iter().filter(|c| wanted(&args.only, *c, inline)) {
            println!(
                "recording {}-{} ...",
                cases::name(case),
                if inline { "inline" } else { "fullscreen" }
            );
            let outcome = session(&s, case, inline, &mut qa_id);
            println!("  {}: {}", outcome.label, summary(&outcome));
            dirs.insert(mangle_dir(
                &s.root
                    .join("work")
                    .join(format!(
                        "{}-{}",
                        cases::workdir(case),
                        if inline { "inline" } else { "fullscreen" }
                    ))
                    .to_string_lossy(),
            ));
            outcomes.push(outcome);
        }
    }
    let clean = outcomes.iter().all(|o| matches!(o.status, Status::Clean));
    println!(
        "\nthe pass is {}",
        if clean { "clean" } else { "not clean" }
    );
    println!("transcript folders Claude Code left under ~/.claude/projects (yours to delete):");
    dirs.iter()
        .for_each(|d| println!("  {}/{d}", s.real_home.join(".claude/projects").display()));
    if clean && !args.keep && !args.only.as_deref().is_some_and(|o| o.starts_with("kinds")) {
        s.remove();
    } else {
        println!("scratch kept at {}", s.root.display());
    }
    Ok(clean)
}

fn summary(o: &Outcome) -> String {
    match &o.status {
        Status::Clean => format!("clean   {}", o.report),
        Status::Wrong => format!("WRONG   {}", o.report),
        Status::NotExercised(why) => format!("NOT EXERCISED ({why})   {}", o.report),
        Status::Failed(why) => format!("FAILED ({why})"),
    }
}

/// Build `agr` in the existing target dir and return its path.
pub fn build_agr() -> anyhow::Result<PathBuf> {
    let status = Command::new("cargo")
        .args(["build", "--bin", "agr"])
        .status()?;
    anyhow::ensure!(status.success(), "cargo build --bin agr failed");
    let root = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .output()?
            .stdout,
    )?;
    Ok(PathBuf::from(root.trim()).join("target/debug/agr"))
}
