//! `agr transcript`: a Claude Code recording as JSONL turns.
//!
//! This is the only place that prints. Every failure is one line on stderr and exit 1.

use std::io::Write;
use std::path::Path;

use agr::transcript::{convert_report, write_jsonl};
use agr::Config;

/// Run the command, a failure prints its message and exits with 1.
#[cfg(not(tarpaulin_include))]
pub fn handle(
    file: &str,
    output: Option<&str>,
    check: &[String],
    unshown: Option<&str>,
) -> anyhow::Result<()> {
    match run(file, output, check, unshown) {
        Ok(()) => Ok(()),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1)
        }
    }
}

/// The files of a session chain as one text, in the order given. `None` without `--check`.
fn read_chain(paths: &[String]) -> Result<Option<String>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    let mut text = String::new();
    for path in paths {
        let part = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        text.push_str(&part);
        if !part.ends_with('\n') {
            text.push('\n');
        }
    }
    Ok(Some(text))
}

/// An error chain as one line.
fn one_line(error: &anyhow::Error) -> String {
    format!("{error:#}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The path with symlinks and `..` resolved. A file that does not exist yet is its resolved
/// parent folder plus its name.
fn resolved(path: &Path) -> Option<std::path::PathBuf> {
    if let Ok(full) = std::fs::canonicalize(path) {
        return Some(full);
    }
    let name = path.file_name()?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Some(std::fs::canonicalize(parent).ok()?.join(name))
}

/// Two existing paths that are one file under two hard links (same device and inode).
#[cfg(unix)]
fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_inode(_: &Path, _: &Path) -> bool {
    false
}

/// The same file under two names, also when neither exists yet or one is a hard link.
fn same_file(a: &Path, b: &Path) -> bool {
    if same_inode(a, b) {
        return true;
    }
    match (resolved(a), resolved(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The coverage file (`AGR_CHECK_COVERAGE`) must not be a symlink and must not be the recording,
/// the output, the debug listing or a transcript, under another name or as a hard link.
fn guard_coverage(
    path: &Path,
    input: &Path,
    output: Option<&str>,
    check: &[String],
    unshown: Option<&str>,
    what: &str,
) -> Result<(), String> {
    let shown = path.display();
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!(
            "refusing to write the {what} through a symlink {shown}"
        ));
    }
    let same = |other: &Path| same_file(path, other) || same_inode(path, other);
    if same(input) {
        return Err(format!(
            "refusing to write the {what} over the recording {shown}"
        ));
    }
    if output.is_some_and(|out| same(Path::new(out))) {
        return Err(format!(
            "refusing to write the {what} over the output {shown}"
        ));
    }
    if check.iter().any(|t| same(Path::new(t))) {
        return Err(format!(
            "refusing to write the {what} over the transcript {shown}"
        ));
    }
    if unshown.is_some_and(|u| same(Path::new(u))) {
        return Err(format!(
            "refusing to write the {what} over the debug listing {shown}"
        ));
    }
    Ok(())
}

fn run(
    file: &str,
    output: Option<&str>,
    check: &[String],
    unshown: Option<&str>,
) -> Result<(), String> {
    let config = Config::load().map_err(|e| one_line(&e))?;
    let input = super::resolve_existing_session(file, &config).map_err(|e| one_line(&e))?;
    if output.is_some_and(|out| same_file(Path::new(out), &input)) {
        return Err(format!("refusing to write over the recording {file}"));
    }
    if let Some(debug) = unshown {
        if std::fs::symlink_metadata(debug).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!(
                "refusing to write the debug listing to a symbolic link {debug}"
            ));
        }
        if same_file(Path::new(debug), &input) {
            return Err(format!(
                "refusing to write the debug listing over the recording {debug}"
            ));
        }
        if output.is_some_and(|out| same_file(Path::new(debug), Path::new(out))) {
            return Err(format!(
                "refusing to write the debug listing over the output {debug}"
            ));
        }
    }
    let coverage = std::env::var_os("AGR_CHECK_COVERAGE").map(std::path::PathBuf::from);
    if let Some(path) = &coverage {
        guard_coverage(path, &input, output, check, unshown, "coverage")?;
    }
    let drops = std::env::var_os("AGR_UNSHOWN_DROPS").map(std::path::PathBuf::from);
    if let Some(path) = &drops {
        guard_coverage(path, &input, output, check, unshown, "coverage")?;
        if coverage.as_deref() == Some(path.as_path()) {
            return Err(format!(
                "refusing to write the drop times over the coverage {}",
                path.display()
            ));
        }
    }
    let rc_records = std::env::var_os("AGR_RC_RECORDS").map(std::path::PathBuf::from);
    if let Some(path) = &rc_records {
        guard_coverage(path, &input, output, check, unshown, "rc records")?;
        if [coverage.as_deref(), drops.as_deref()].contains(&Some(path.as_path())) {
            return Err(format!(
                "refusing to write the rc records over another dump {}",
                path.display()
            ));
        }
    }
    // The entries file sits next to the coverage file, under the same guards on its own path.
    let entries = coverage.as_deref().map(entries_path);
    for (path, what) in [
        (entries.as_deref(), "entries"),
        (coverage.as_deref().map(lines_path).as_deref(), "lines"),
    ] {
        let Some(path) = path else { continue };
        guard_coverage(path, &input, output, check, unshown, what)?;
        if drops.as_deref().is_some_and(|d| same_file(d, path)) {
            return Err(format!(
                "refusing to write the {what} over the drop times {}",
                path.display()
            ));
        }
    }
    // Read the transcript first, a missing one fails before anything is printed.
    let transcript = read_chain(check)?;
    let converted = convert_report(&input).map_err(|e| one_line(&e))?;
    let mut bytes = Vec::new();
    write_jsonl(&converted.entries, &mut bytes).map_err(|e| e.to_string())?;
    match output {
        Some(out) => std::fs::write(out, &bytes).map_err(|e| format!("cannot write {out}: {e}"))?,
        None => std::io::stdout()
            .write_all(&bytes)
            .map_err(|e| e.to_string())?,
    }
    if let Some(path) = &entries {
        write_entries(&converted.entries, path)?;
    }
    if let Some(path) = unshown {
        write_unshown(&converted.report.unshown_texts, path)?;
    }
    if let Some(path) = &drops {
        write_drops(&converted.report, path)?;
    }
    if let Some(path) = &rc_records {
        write_rc_records(&converted.report, path)?;
    }
    if let Some(message) = &converted.no_turns {
        // The gaps are written above, the recording still holds no turn.
        return Err(message.clone());
    }
    converted.notes.iter().for_each(|note| eprintln!("{note}"));
    match transcript {
        Some(text) => run_check(&converted, &text, coverage.as_deref()),
        None => Ok(()),
    }
}

/// The entries file of the coverage file: its name with `.entries` appended.
fn entries_path(coverage: &Path) -> std::path::PathBuf {
    sibling(coverage, ".entries")
}

/// The lines file of the coverage file: its name with `.lines` appended.
fn lines_path(coverage: &Path) -> std::path::PathBuf {
    sibling(coverage, ".lines")
}

fn sibling(coverage: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = coverage.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// One JSON line per output entry of the final output: seq, role, time, the running-version mark
/// and the window block (`Entry::block`, the owner's for a fated gap), `null` without one.
fn write_entries(entries: &[agr::transcript::Entry], path: &Path) -> Result<(), String> {
    let mut out = String::new();
    for e in entries {
        let line = serde_json::json!({"entry": e.seq(), "role": e.role(), "time": e.time_ms() as f64 / 1000.0, "running": e.is_running_version(), "block": e.block(), "strips": e.strips()});
        out.push_str(&format!("{line}\n"));
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// One JSON line per printed problem and listed line, in the order they were pushed: its kind, its
/// index within that kind, the printed text, and where it comes from (`entry` and `block` of the
/// entry it is about, the gap's for a gap line at a turn's position with that turn as `turn_entry`
/// and `turn_block`, `item` of the transcript item). `null` where a line has none.
fn write_lines(report: &agr::transcript::CheckReport, path: &Path) -> Result<(), String> {
    let (mut problems, mut listed) = (report.problems.iter(), report.listed.iter());
    let (mut np, mut nl) = (0, 0);
    let mut out = String::new();
    for ids in &report.line_ids {
        let (kind, n, text) = if ids.problem {
            np += 1;
            ("problem", np - 1, problems.next())
        } else {
            nl += 1;
            ("listed", nl - 1, listed.next())
        };
        let text = text.ok_or("check line ids out of step with the printed lines")?;
        let line = serde_json::json!({"kind": kind, "n": n, "text": text, "entry": ids.entry, "block": ids.block, "turn_entry": ids.turn_entry, "turn_block": ids.turn_block, "item": ids.item});
        out.push_str(&format!("{line}\n"));
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The debug listing: one JSON line per distinct text shown nowhere, with its rule.
fn write_unshown(
    texts: &std::collections::BTreeMap<&'static str, Vec<agr::transcript::Unshown>>,
    path: &str,
) -> Result<(), String> {
    let mut out = String::new();
    for (rule, list) in texts {
        for t in list {
            let line = serde_json::json!({"rule": rule, "rows": t.rows, "times": t.times, "kind": t.kind, "raw": t.raw, "text": t.text, "owner_seq": t.owner_seq, "held": t.held.name(), "owner": t.owner, "drops_at": t.drops_at, "fate": t.fate});
            out.push_str(&format!("{line}\n"));
        }
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {path}: {e}"))
}

/// Every drop of every dropped text with its page time, every replaced block with its fate and
/// time, and every scroll-back redraw with its holder, one JSON line each, for the gate listing.
/// Opt-in by `AGR_UNSHOWN_DROPS`, the debug listing itself stays as it was.
fn write_drops(report: &agr::transcript::Report, path: &Path) -> Result<(), String> {
    let mut out = String::new();
    for d in &report.drop_log {
        let line = serde_json::json!({"kind": "drop", "rule": d.rule, "text": d.text, "rows": d.rows, "drops_at": d.drops_at, "unshown": d.unshown, "owner_seq": d.holds.iter().map(|h| h.0).collect::<Vec<_>>(), "held": d.holds.iter().map(|h| h.1.name()).collect::<Vec<_>>(), "first": d.holds.iter().map(|h| h.2).collect::<Vec<_>>(), "raw": d.raws});
        out.push_str(&format!("{line}\n"));
    }
    for i in 0..report.fated.len() {
        out.push_str(&format!("{}\n", report.fate_line(i)));
    }
    for d in &report.scrollback_redraw {
        let line = serde_json::json!({"kind": "scrollback-redraw", "text": d.text, "time": d.time_ms, "seq": d.seq, "holder_seq": d.holder_seq});
        out.push_str(&format!("{line}\n"));
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The strip blocks known by window block id (ADR 69), one JSON line each, then the counts by
/// name, ids, times, seqs and text digests only. Opt-in by `AGR_RC_RECORDS`, for the gate measure.
fn write_rc_records(report: &agr::transcript::Report, path: &Path) -> Result<(), String> {
    let mut out = String::new();
    for r in &report.rc_known {
        let line = serde_json::json!({"kind": "rc-known", "time": r.time_ms, "id": r.id, "rows": r.rows, "placed": r.placed, "scrollback": r.scrollback, "holder_seq": r.holder_seq, "text_sha": r.text_sha, "event": r.event, "first_row": r.first_row});
        out.push_str(&format!("{line}\n"));
    }
    for (event, first_row, fate, by_id) in &report.rc_blocks {
        let line = serde_json::json!({"kind": "rc-block", "event": event, "first_row": first_row, "fate": fate, "by_id": by_id});
        out.push_str(&format!("{line}\n"));
    }
    for (time, sha, strips) in &report.rc_redraws {
        let line = serde_json::json!({"kind": "rc-redraw", "time": time, "text_sha": sha, "strips": strips});
        out.push_str(&format!("{line}\n"));
    }
    let line = serde_json::json!({"kind": "rc-counts", "counts": report.rc});
    out.push_str(&format!("{line}\n"));
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Match the turns against a Claude Code transcript, print the report, fail on a wrong turn.
fn run_check(
    converted: &agr::transcript::Converted,
    text: &str,
    coverage: Option<&Path>,
) -> Result<(), String> {
    let report = converted.check(text)?;
    for (text, versions) in &converted.report.versioned {
        let head: String = text.chars().take(70).collect();
        eprintln!("{versions} versions: {head}");
    }
    report.problems.iter().for_each(|p| eprintln!("{p}"));
    report.listed.iter().for_each(|l| eprintln!("{l}"));
    report.sessions.iter().for_each(|l| eprintln!("{l}"));
    // For the loss gauge: where every item of the transcript is in the output.
    if let Some(path) = coverage {
        std::fs::write(path, report.coverage.join("\n")).map_err(|e| e.to_string())?;
        write_lines(&report, &lines_path(path))?;
    }
    let lossy = &converted.report.lossy;
    if !lossy.is_empty() {
        let unshown = &converted.report.lossy_unshown;
        let rows: Vec<String> = lossy
            .iter()
            .map(|(rule, n)| {
                format!(
                    "{rule} {n} (shown nowhere {})",
                    unshown.get(rule).unwrap_or(&0)
                )
            })
            .collect();
        eprintln!("rows not kept: {}", rows.join(", "));
    }
    if !report.missing_excluded.is_empty() {
        let kinds: Vec<String> = report
            .missing_excluded
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect();
        eprintln!("missing left out: {}", kinds.join(", "));
    }
    let dropped = &converted.report.dropped;
    if !dropped.is_empty() {
        let fates: Vec<String> = dropped.iter().map(|(k, n)| format!("{k} {n}")).collect();
        eprintln!("replaced rows by fate: {}", fates.join(", "));
    }
    eprintln!("{}", report.line());
    eprintln!("{}", report.refused_line());
    eprintln!("{}", report.moved_line());
    if let Some(note) = &report.end_note {
        eprintln!("{note}");
    }
    if report.ok() {
        Ok(())
    } else {
        std::process::exit(1)
    }
}
