//! Stage 5c pass condition on real recordings: no turns are lost and gaps drop (read only).

use agr::transcript::{convert_report, GapReason, Role};
use std::path::{Path, PathBuf};

fn recordings_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("AGR_RECORDINGS_DIR") {
        let dir = PathBuf::from(dir);
        assert!(
            dir.is_dir(),
            "AGR_RECORDINGS_DIR is not a folder: {}",
            dir.display()
        );
        return Ok(dir);
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let dir = Path::new(&home).join("recorded_agent_sessions/claude");
    dir.is_dir()
        .then_some(dir.clone())
        .ok_or(format!("{} does not exist", dir.display()))
}

/// The cases come from a file outside the repository, one per line, tab separated: the recording
/// file name, at least this many user and assistant turns, fewer unclassified gaps than this.
/// `AGR_REAL_COUNTS` names the file, else `~/.config/agr/real-counts.txt`. Without the file the
/// test is skipped, so no recording name is in the repository.
fn cases() -> Result<Vec<(String, usize, usize)>, String> {
    let path = match std::env::var_os("AGR_REAL_COUNTS") {
        Some(path) => PathBuf::from(path),
        None => {
            let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
            Path::new(&home).join(".config/agr/real-counts.txt")
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let mut parts = line.split('\t');
        let (Some(file), Some(turns), Some(gaps)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("bad line in {}: {line}", path.display()));
        };
        let number = |t: &str| {
            t.trim()
                .parse::<usize>()
                .map_err(|e| format!("{line}: {e}"))
        };
        out.push((file.to_string(), number(turns)?, number(gaps)?));
    }
    Ok(out)
}

fn count(entries: &[agr::transcript::Entry], role: Role) -> usize {
    entries.iter().filter(|e| e.role() == role).count()
}

#[test]
#[ignore = "needs recordings and a cases file outside the repository"]
fn turn_count_does_not_drop() {
    let dir = match recordings_dir() {
        Ok(dir) => dir,
        Err(why) => {
            eprintln!("SKIPPED turn_count_does_not_drop: {why}, set AGR_RECORDINGS_DIR to run it");
            return;
        }
    };
    let cases = match cases() {
        Ok(cases) => cases,
        Err(why) => {
            eprintln!("SKIPPED turn_count_does_not_drop: {why}");
            return;
        }
    };
    for (file, min_turns, max_gaps) in cases {
        let file = file.as_str();
        let path = dir.join(file);
        if !path.exists() {
            eprintln!("SKIPPED {file}: not in {}", dir.display());
            continue;
        }
        let entries = convert_report(&path)
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .entries;
        let (users, answers, tools) = (
            count(&entries, Role::User),
            count(&entries, Role::Assistant),
            count(&entries, Role::Tool),
        );
        let gaps = entries
            .iter()
            .filter(|e| e.reason() == Some(GapReason::Unclassified))
            .count();
        eprintln!("{file}: {users} user, {answers} assistant, {tools} tool turns, {gaps} unclassified gaps");
        assert!(
            users + answers >= min_turns,
            "{file}: {} user and assistant turns, want at least {min_turns}",
            users + answers
        );
        assert!(
            gaps < max_gaps,
            "{file}: {gaps} gaps, want fewer than {max_gaps}"
        );
    }
}
