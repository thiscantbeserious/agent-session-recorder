//! Integration tests for the position of every `--check` problem, missing and coverage line
//! (PLAN R.3 step 0): the gate lists texts by output seq and time, so every line names where.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, CheckReport};
use agr::transcript::{Entry, TurnRole};

const END_MS: i64 = START_MS + 600_000;

fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
    check_against(entries, &lines.concat(), START_MS, END_MS).unwrap()
}

fn user(seq: u64, ms: u64, text: &str) -> Entry {
    Entry::turn(seq, ms, TurnRole::User, text)
}

fn problem<'a>(r: &'a CheckReport, start: &str) -> &'a str {
    r.problems
        .iter()
        .find(|p| p.starts_with(start))
        .unwrap_or_else(|| panic!("no `{start}` line in {:?}", r.problems))
}

#[test]
fn a_turn_with_no_match_names_its_seq_and_time() {
    let r = check(&[user(7, 4200, "never typed")], &[typed("hello there", 1)]);
    assert!(
        problem(&r, "no match").ends_with("[seq 7, time 4.200]"),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_duplicate_names_the_seq_of_the_second_copy() {
    let lines = [typed("hello there", 1)];
    let entries = [user(3, 1000, "hello there"), user(9, 2000, "hello there")];
    let r = check(&entries, &lines);
    assert!(
        problem(&r, "duplicate").ends_with("[seq 9, time 2.000]"),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_missing_item_names_the_last_matched_seq_and_its_own_time() {
    let lines = [
        typed("start the work", 1),
        assistant_text("The build is green and nothing else changed.", 5),
    ];
    let r = check(&[user(2, 1000, "start the work")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert!(
        problem(&r, "missing:").ends_with("[after seq 2, time 5.000]"),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_missing_item_before_every_matched_turn_says_none() {
    let lines = [
        typed("first words of the run", 1),
        typed("second words of the run", 5),
    ];
    let r = check(&[user(4, 5000, "second words of the run")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert!(
        problem(&r, "missing:").ends_with("[after seq none, time 1.000]"),
        "{:?}",
        r.problems
    );
}

#[test]
fn every_coverage_line_holds_its_position() {
    let lines = [
        typed("start the work", 1),
        assistant_text("The build is green and nothing else changed.", 5),
    ];
    let r = check(&[user(2, 1000, "start the work")], &lines);
    let dump: Vec<serde_json::Value> = r
        .coverage
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let held = dump.iter().find(|d| d["kind"] == "prompt").unwrap();
    assert_eq!(
        (held["seq"].as_u64(), held["time"].as_f64()),
        (Some(2), Some(1.0))
    );
    let lost = dump.iter().find(|d| d["kind"] == "answer").unwrap();
    assert_eq!(lost["seq"], serde_json::Value::Null, "{lost}");
    assert_eq!(
        (lost["after"].as_u64(), lost["time"].as_f64()),
        (Some(2), Some(5.0))
    );
}

fn listed<'a>(r: &'a CheckReport, bucket: &str) -> Vec<&'a str> {
    let start = format!("listed: {bucket}: ");
    r.listed
        .iter()
        .filter(|l| l.starts_with(&start))
        .map(String::as_str)
        .collect()
}

/// The gap and its turn come from the same window block, the proof of an earlier version.
fn blocked(mut e: Entry) -> Entry {
    e.set_block(Some(7));
    e
}

#[test]
fn an_earlier_version_gap_is_listed_at_the_turn_that_took_it() {
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green now.", 2),
    ];
    let entries = [
        user(1, 500, "go"),
        blocked(Entry::unclassified(2, 900, "The deploy finished and all")),
        blocked(Entry::turn(
            3,
            1500,
            TurnRole::Assistant,
            "The deploy finished and all checks are green now.",
        )),
    ];
    let r = check(&entries, &lines);
    assert_eq!(r.earlier_version_gaps, 1, "{:?}", r.problems);
    let got = listed(&r, "earlier-version-gaps");
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(got[0].ends_with("[seq 3, time 1.500]"), "{got:?}");
}

#[test]
fn an_item_after_the_recording_is_listed_as_left_out() {
    let lines = [
        typed("start the work", 1),
        typed("a prompt after the end", 1300),
    ];
    let r = check(&[user(2, 1000, "start the work")], &lines);
    let got = listed(&r, "missing-left-out/after-recording");
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(got[0].ends_with("[after seq 2, time 1300.000]"), "{got:?}");
}

#[test]
fn a_pre_start_item_the_screen_does_not_prove_is_listed() {
    let lines = [
        typed("history before the start", -100),
        typed("start the work", 1),
    ];
    let r = check(&[user(2, 1000, "start the work")], &lines);
    assert_eq!(r.pre_start_unproven, 1, "{:?}", r.problems);
    let got = listed(&r, "pre-start-unproven");
    assert_eq!(got.len(), 1, "{:?}", r.listed);
    assert!(
        got[0].ends_with("[after seq none, time -100.000]"),
        "{got:?}"
    );
}

#[test]
fn a_resume_without_a_following_turn_is_a_problem_line() {
    let r = check(&[user(5, 2000, "/resume")], &[typed("start the work", 1)]);
    // the line is new, the count is not: an open /resume was one wrong before
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
    let line = problem(&r, "end of run");
    assert!(line.ends_with("[seq 5, time 2.000]"), "{line}");
}

/// The scripts hold their own self-tests (made-up lines, no recordings): the listing rows, the
/// completeness check against the check line counts and the gauge rows.
fn script_selftest(args: &[&str]) -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    let out = match std::process::Command::new("python3")
        .current_dir(root)
        .arg("-I")
        .args(args)
        .output()
    {
        Ok(out) => out,
        Err(_) => return String::new(), // no python3 on this machine
    };
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_listing_script_checks_rows_against_the_counts() {
    script_selftest(&["scripts/gate_listing.py"]);
}

#[test]
fn the_gauge_lists_one_row_per_count_that_moved() {
    let said = script_selftest(&["scripts/loss_gauge.py"]);
    assert!(said.is_empty() || said.contains("(listing)"), "{said}");
    script_selftest(&["scripts/recount.py", "--selftest"]);
}

#[test]
fn the_byte_check_script_refuses_a_run_that_wrote_nothing() {
    let said = script_selftest(&["scripts/bytecheck.py", "--selftest"]);
    assert!(
        said.is_empty() || said.contains("bytecheck self-test ok"),
        "{said}"
    );
}

fn row(text_digest: &str, ms: f64, seq: u64) -> String {
    serde_json::json!({"rec": "r", "source": "gauge", "rule": "strip-held", "column": "strip-held/other",
        "digest": text_digest, "time": ms, "seq": seq, "tie": false, "head": "x"})
    .to_string()
}

#[test]
fn the_gate_diff_shows_a_drop_that_moved_to_another_page_time_and_not_a_shifted_seq() {
    let dir = std::env::temp_dir().join(format!("agr-gate-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (first, trial) = (dir.join("first.jsonl"), dir.join("trial.jsonl"));
    std::fs::write(&first, [row("aa", 1.0, 3), row("aa", 1.0, 3)].join("\n")).unwrap();
    // one copy moves to another page time, the other only gets a new seq (a gap went in earlier)
    std::fs::write(&trial, [row("aa", 1.0, 4), row("aa", 5.0, 9)].join("\n")).unwrap();
    let out = std::process::Command::new("python3")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["-I", "scripts/gate_listing.py", "diff"])
        .args([&first, &trial])
        .output();
    let _ = std::fs::remove_dir_all(&dir);
    let Ok(out) = out else { return }; // no python3 on this machine
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("risen 1 fallen 1"), "{said}");
    assert!(said.contains("RISEN") && said.contains("FALLEN"), "{said}");
}

#[test]
fn the_gate_diff_prints_two_rows_of_one_key_as_two_lines_each_with_its_own_seq() {
    let dir = std::env::temp_dir().join(format!("agr-gate-diff-rows-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (first, trial) = (dir.join("first.jsonl"), dir.join("trial.jsonl"));
    std::fs::write(&first, row("bb", 9.0, 1)).unwrap();
    // two rows with the same text and time at two seqs rise together
    std::fs::write(
        &trial,
        [
            row("bb", 9.0, 1),
            row("aa", 1.0, 7219),
            row("aa", 1.0, 7229),
        ]
        .join("\n"),
    )
    .unwrap();
    let out = std::process::Command::new("python3")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["-I", "scripts/gate_listing.py", "diff"])
        .args([&first, &trial])
        .output();
    let _ = std::fs::remove_dir_all(&dir);
    let Ok(out) = out else { return }; // no python3 on this machine
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("risen 2 fallen 0"), "{said}");
    assert!(
        said.contains("seq 7219") && said.contains("seq 7229"),
        "{said}"
    );
    assert_eq!(
        said.lines().filter(|l| l.starts_with("RISEN")).count(),
        2,
        "{said}"
    );
}

/// The `(rule, column)` pairs of a table written as a list of string pairs between `start` and the
/// first `end` after it: Rust `("a", "b")` or Python `('a', 'b')`.
fn rule_pairs(text: &str, start: &str, end: &str) -> Vec<(String, String)> {
    let from = text.find(start).unwrap_or_else(|| panic!("no {start:?}"));
    let block = &text[from + start.len()..];
    let block = &block[..block.find(end).unwrap_or_else(|| panic!("no end {end:?}"))];
    let quoted: Vec<&str> = block.split(['"', '\'']).skip(1).step_by(2).collect();
    quoted
        .chunks(2)
        .map(|p| (p[0].to_string(), p[1].to_string()))
        .collect()
}

#[test]
fn the_rule_to_column_table_of_the_check_fields_equals_the_one_of_the_gate_listing() {
    // The binary names the check fields a row leaves and enters (PLAN P1d after-end half), the
    // gate counts problem lines into the same columns: one table in two languages, kept equal here.
    let root = env!("CARGO_MANIFEST_DIR");
    let rust = std::fs::read_to_string(format!("{root}/src/transcript/claude/check.rs")).unwrap();
    let python = std::fs::read_to_string(format!("{root}/scripts/gate_listing.py")).unwrap();
    let ours = rule_pairs(&rust, "const RULES: &[(&str, &str)] = &[", "];");
    let gate = rule_pairs(&python, "RULES = (", "\n)");
    assert!(ours.len() >= 15, "{ours:?}");
    assert_eq!(ours, gate);
}
