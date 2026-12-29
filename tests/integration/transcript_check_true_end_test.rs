//! Integration tests for the recording end of `--check` on a silence-removed cast (PLAN TRUE END,
//! part 1): the header start plus the clamped length lies before the real end, so the end is only
//! known from below, by the latest held stamp carried to the last row. An item before that lower
//! end is missing, one past it is after-recording-unproven, counted on its own. The upper end is
//! the header end on an unclamped cast and the file time on a clamped one, an item is proven after
//! the recording only `AFTER_END_FLOOR_S` (600 s) past it (PLAN TRUE END ONE STEP).

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against_clock, CheckReport};
use agr::transcript::{is_clamped, wall_clock, Clock, Entry, TurnRole};
use agr::AsciicastFile;

/// The clamped cast is 100 s long, the session it shows runs for hours of wall clock.
const END_MS: i64 = START_MS + 100_000;

fn clock(clamped: bool) -> Clock {
    Clock {
        start_ms: START_MS,
        end_ms: END_MS,
        clamped,
        ..Clock::default()
    }
}

fn run(entries: &[Entry], lines: &[String], clamped: bool) -> CheckReport {
    check_against_clock(entries, &lines.concat(), &clock(clamped), &[], "").unwrap()
}

/// A clamped cast whose file was last written `file_end_s` seconds after the start.
fn run_filed(entries: &[Entry], lines: &[String], file_end_s: i64) -> CheckReport {
    let clock = Clock {
        file_end_ms: Some(START_MS + file_end_s * 1000),
        ..clock(true)
    };
    check_against_clock(entries, &lines.concat(), &clock, &[], "").unwrap()
}

fn user(seq: u64, secs: u64, text: &str) -> Entry {
    Entry::turn(seq, secs * 1000, TurnRole::User, text)
}

fn missing_of(r: &CheckReport, what: &str) -> usize {
    r.problems
        .iter()
        .filter(|p| p.starts_with("missing:") && p.to_lowercase().contains(what))
        .count()
}

fn left_out(r: &CheckReport) -> u64 {
    *r.missing_excluded.get("after-recording").unwrap_or(&0)
}

/// "pick the blue kite" is held at 60 s of cast time with a stamp 5,000 s after the start, the
/// last row is drawn at 95 s: the recording ran at least until 5,035 s of wall clock.
fn kites() -> Vec<String> {
    vec![
        typed("start the lantern count", 1),
        assistant_text("Seven lanterns hang along the quiet pier.", 50),
        typed("pick the blue kite", 5_000),
        assistant_text("The blue kite rises over the hill.", 5_010),
        assistant_text("Every paper boat is folded twice.", 7_000),
    ]
}

fn kite_rows() -> Vec<Entry> {
    vec![
        user(1, 1, "start the lantern count"),
        Entry::turn(
            2,
            50_000,
            TurnRole::Assistant,
            "Seven lanterns hang along the quiet pier.",
        ),
        user(3, 60, "pick the blue kite"),
        Entry::unclassified(4, 95_000, "a plain row that holds nothing"),
    ]
}

#[test]
fn on_a_clamped_cast_an_item_stamped_before_the_lower_end_is_missing() {
    let r = run(&kite_rows(), &kites(), true);
    assert_eq!(missing_of(&r, "blue kite rises"), 1, "{:?}", r.problems);
    assert_eq!(r.missing, 1, "{}", r.line());
}

#[test]
fn on_a_clamped_cast_an_item_past_the_lower_end_is_after_recording_unproven() {
    let r = run(&kite_rows(), &kites(), true);
    assert_eq!(r.after_recording_unproven, 1, "{}", r.line());
    assert_eq!(left_out(&r), 0, "{:?}", r.missing_excluded);
    assert!(
        r.listed
            .iter()
            .any(|l| l.starts_with("listed: after-recording-unproven: answer every paper boat")),
        "{:?}",
        r.listed
    );
    assert!(
        r.line().contains(" after-recording-unproven 1"),
        "{}",
        r.line()
    );
    assert!(!r.ok(), "unproven counts against the finish line");
}

#[test]
fn control_an_unclamped_cast_keeps_its_end_and_leaves_all_three_out_as_after_recording() {
    // The prompt stamped 4,900 s past the end loses its hold (P1d after-end half) and joins the two answers.
    let r = run(&kite_rows(), &kites(), false);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(left_out(&r), 3, "{:?}", r.missing_excluded);
    assert_eq!(r.after_recording_unproven, 0, "{}", r.line());
}

#[test]
fn the_hold_that_sets_the_lower_end_is_named() {
    let r = run(&kite_rows(), &kites(), true);
    let note = r.end_note.clone().unwrap_or_default();
    assert!(
        note.starts_with("recording end: clamped, lower 5035.000 s, set by item 2 held at seq 3,"),
        "{note}"
    );
    assert!(note.contains("upper none, unproven"), "{note}");
    assert_eq!(
        run(&kite_rows(), &kites(), false).end_note,
        Some("recording end: span 100.000 s, proven".to_string())
    );
}

/// A `make` call still drawn running at 30 s of cast time, its result stamped at `done` seconds.
fn running(done: i64) -> (Vec<Entry>, Vec<String>) {
    let lines = vec![
        typed("start the lantern count", 1),
        bash("t1", "make lanterns", 2),
        tool_result("t1", done),
        typed("pick the blue kite", 5_000),
    ];
    let rows = vec![
        user(1, 1, "start the lantern count"),
        Entry::turn(2, 30_000, TurnRole::Tool, "Bash(make lanterns)").running(),
        user(3, 60, "pick the blue kite"),
        Entry::unclassified(4, 95_000, "a plain row that holds nothing"),
    ];
    (rows, lines)
}

#[test]
fn on_a_clamped_cast_a_running_row_whose_result_lies_before_the_lower_end_is_stale() {
    let (rows, lines) = running(3_000);
    let r = run(&rows, &lines, true);
    assert_eq!(r.stale_running, 1, "{:?}", r.problems);
    assert_eq!(r.stale_running_unproven, 0, "{}", r.line());
}

#[test]
fn on_a_clamped_cast_a_running_row_whose_result_lies_past_the_lower_end_is_stale_running_unproven()
{
    let (rows, lines) = running(6_000);
    let r = run(&rows, &lines, true);
    assert_eq!(r.stale_running, 0, "{:?}", r.problems);
    assert_eq!(r.stale_running_unproven, 1, "{}", r.line());
    assert!(
        r.listed
            .iter()
            .any(|l| l.starts_with("listed: stale-running-unproven: Tool Bash(make lanterns)")),
        "{:?}",
        r.listed
    );
    assert!(
        r.line().contains(" stale-running-unproven 1"),
        "{}",
        r.line()
    );
    assert!(!r.ok());
}

#[test]
fn control_on_an_unclamped_cast_a_result_past_the_end_is_no_stale_row() {
    let (rows, lines) = running(3_000);
    let r = run(&rows, &lines, false);
    assert_eq!(
        (r.stale_running, r.stale_running_unproven),
        (0, 0),
        "{}",
        r.line()
    );
}

fn cast(header: &str, gaps: &[f64]) -> AsciicastFile {
    let mut t = String::from(header);
    for g in gaps {
        t.push_str(&format!("\n[{g}, \"o\", \"x\"]"));
    }
    AsciicastFile::parse_str(&t).unwrap()
}

#[test]
fn a_cast_with_no_header_limit_is_clamped_when_its_largest_interval_of_at_most_10_s_repeats() {
    let head = r#"{"version": 3, "term": {"cols": 80, "rows": 24}, "timestamp": 1800000000}"#;
    assert!(is_clamped(&cast(head, &[0.5, 2.0, 0.3, 2.0])));
    assert!(!is_clamped(&cast(head, &[0.5, 30.0, 2.0, 2.0])));
    assert!(!is_clamped(&cast(head, &[0.5, 2.0, 0.3])));
    assert!(!is_clamped(&cast(head, &[12.0, 12.0, 0.3])));
}

#[test]
fn a_cast_with_a_header_limit_is_clamped_when_two_intervals_equal_it() {
    let head = r#"{"version": 3, "term": {"cols": 80, "rows": 24}, "timestamp": 1800000000, "idle_time_limit": 3.0}"#;
    assert!(is_clamped(&cast(head, &[0.5, 3.0, 0.3, 3.0, 2.9])));
    assert!(!is_clamped(&cast(head, &[0.5, 2.0, 0.3, 2.0])));
}

/// Two held items and an answer stamped `late_s` seconds after the start. On the clamped cast the
/// holds carry no further than the header end, so both ends are 100 s on the unclamped cast and
/// the lower end is 100 s on the clamped one.
fn drift(late_s: i64) -> (Vec<Entry>, Vec<String>) {
    let lines = vec![
        typed("start the lantern count", 1),
        assistant_text("Seven lanterns hang along the quiet pier.", 50),
        assistant_text("A paper boat drifts past the jetty.", late_s),
    ];
    let rows = vec![
        user(1, 1, "start the lantern count"),
        Entry::turn(
            2,
            50_000,
            TurnRole::Assistant,
            "Seven lanterns hang along the quiet pier.",
        ),
        Entry::unclassified(3, 95_000, "a plain row that holds nothing"),
    ];
    (rows, lines)
}

#[test]
fn on_an_unclamped_cast_an_item_599_s_past_the_end_is_after_recording_unproven() {
    let (rows, lines) = drift(100 + 599);
    let r = run(&rows, &lines, false);
    assert_eq!(r.after_recording_unproven, 1, "{}", r.line());
    assert_eq!((r.missing, left_out(&r)), (0, 0), "{}", r.line());
}

#[test]
fn on_an_unclamped_cast_an_item_601_s_past_the_end_is_after_recording() {
    let (rows, lines) = drift(100 + 601);
    let r = run(&rows, &lines, false);
    assert_eq!(r.after_recording_unproven, 0, "{}", r.line());
    assert_eq!((r.missing, left_out(&r)), (0, 1), "{}", r.line());
}

#[test]
fn on_a_clamped_cast_an_item_599_s_past_the_file_time_is_after_recording_unproven() {
    let (rows, lines) = drift(200 + 599);
    let r = run_filed(&rows, &lines, 200);
    assert_eq!(r.after_recording_unproven, 1, "{}", r.line());
    assert_eq!((r.missing, left_out(&r)), (0, 0), "{}", r.line());
}

#[test]
fn on_a_clamped_cast_an_item_601_s_past_the_file_time_is_after_recording() {
    let (rows, lines) = drift(200 + 601);
    let r = run_filed(&rows, &lines, 200);
    assert_eq!(r.after_recording_unproven, 0, "{}", r.line());
    assert_eq!((r.missing, left_out(&r)), (0, 1), "{}", r.line());
}

#[test]
fn the_end_note_names_the_file_time_as_the_upper_end_of_a_clamped_cast() {
    let r = run_filed(&kite_rows(), &kites(), 6_000);
    assert_eq!(
        r.end_note.as_deref(),
        Some(
            "recording end: clamped, lower 5035.000 s, set by item 2 held at seq 3, \
             upper mtime 6000.000 s, unproven"
        )
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert_eq!(left_out(&r), 1, "paper boat at 7,000 s, past 6,600 s");
    assert_eq!(r.after_recording_unproven, 0, "{}", r.line());
}

#[test]
fn a_hold_stamped_601_s_past_the_file_time_is_refused_and_leaves_the_lower_end() {
    let r = run_filed(&kite_rows(), &kites(), 5_000 - 601);
    assert!(
        r.listed.iter().any(|l| l.starts_with(
            "listed: refused-after-recording: prompt pick the blue kite [held by seq 3 in pass 1, margin 601.000] [after seq "
        )),
        "{:?}",
        r.listed
    );
    assert_eq!(r.held_after_file_end, 0, "{}", r.line());
    let note = r.end_note.clone().unwrap_or_default();
    assert!(
        note.starts_with("recording end: clamped, lower 100.000 s, set by the header,"),
        "{note}"
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(left_out(&r), 3, "{}", r.line());
}

#[test]
fn a_hold_stamped_599_s_past_the_file_time_stays_in_the_lower_end_and_the_band_between_is_unproven()
{
    let r = run_filed(&kite_rows(), &kites(), 5_000 - 599);
    assert!(
        !r.listed.iter().any(|l| l.contains("held-after-file-end")),
        "{:?}",
        r.listed
    );
    let note = r.end_note.clone().unwrap_or_default();
    assert!(note.contains("lower 5035.000 s, set by item 2"), "{note}");
    assert!(
        r.listed
            .iter()
            .any(|l| l == "listed: end-contradiction: lower 5035.000 s above upper 4401.000 s"),
        "{:?}",
        r.listed
    );
    // The blue kite answer at 5,010 s lies past the file time and before the lower end.
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.after_recording_unproven, 1, "{}", r.line());
    assert_eq!(left_out(&r), 1, "{}", r.line());
}

#[test]
fn on_an_unclamped_cast_a_running_row_whose_result_lies_within_600_s_past_the_end_is_unproven() {
    let (rows, lines) = running(300);
    let r = run(&rows, &lines, false);
    assert_eq!(
        (r.stale_running, r.stale_running_unproven),
        (0, 1),
        "{}",
        r.line()
    );
}

#[test]
fn on_a_clamped_cast_a_running_row_whose_result_lies_601_s_past_the_file_time_is_no_stale_row() {
    let (rows, lines) = running(5_100 + 601);
    let r = run_filed(&rows, &lines, 5_100);
    assert_eq!(
        (r.stale_running, r.stale_running_unproven),
        (0, 0),
        "{}",
        r.line()
    );
    let (rows, lines) = running(5_100 + 599);
    let r = run_filed(&rows, &lines, 5_100);
    assert_eq!(
        (r.stale_running, r.stale_running_unproven),
        (0, 1),
        "{}",
        r.line()
    );
}

/// 12 s of cast, 40.5 s of silence removed by agr in two intervals.
const MARKED: &str = r#"{"version": 3, "term": {"cols": 80, "rows": 24}, "timestamp": 1800000000, "agr_idle_removed": [[2.5, 30.0], [12.0, 10.5]]}"#;

#[test]
fn an_agr_mark_with_the_removed_seconds_gives_the_original_length_as_a_proven_end() {
    let c = wall_clock(&cast(MARKED, &[0.5, 2.0, 2.0, 7.5]), None).unwrap();
    assert_eq!(c.end_ms - c.start_ms, 52_500, "{c:?}");
    assert!(c.mark && !c.clamped, "{c:?}");
    let marked = Clock {
        mark: true,
        ..clock(false)
    };
    let r = check_against_clock(&kite_rows(), &kites().concat(), &marked, &[], "").unwrap();
    assert_eq!(
        r.end_note.as_deref(),
        Some("recording end: mark 100.000 s, proven")
    );
}

#[test]
fn a_repaired_mark_is_no_proven_end() {
    let head = r#"{"version": 3, "term": {"cols": 80, "rows": 24}, "timestamp": 1800000000, "agr_idle_removed": [[2.5, 30.0], [12.0, 10.5]], "agr_idle_removed_repaired_at": 4.5}"#;
    let c = wall_clock(&cast(head, &[0.5, 2.0, 2.0, 7.5]), None).unwrap();
    assert!(!c.mark, "{c:?}");
    assert_eq!(c.end_ms - c.start_ms, 12_000, "{c:?}");
}

#[test]
fn the_file_time_reaches_the_clock_as_a_value() {
    let head = r#"{"version": 3, "term": {"cols": 80, "rows": 24}, "timestamp": 1800000000}"#;
    let c = wall_clock(&cast(head, &[0.5, 2.0, 0.3, 2.0]), Some(1_800_000_900_000)).unwrap();
    assert!(c.clamped && !c.mark, "{c:?}");
    assert_eq!(c.file_end_ms, Some(1_800_000_900_000));
}

/// The line with `sessionId` set.
fn of_session(session: &str, line: String) -> String {
    let mut v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    v["sessionId"] = serde_json::json!(session);
    format!("{v}\n")
}

/// The coverage line of the item whose text holds `what`.
fn cover_of(r: &CheckReport, what: &str) -> serde_json::Value {
    let line = r
        .coverage
        .iter()
        .find(|l| l.contains(what))
        .unwrap_or_else(|| panic!("no coverage line for {what}: {:?}", r.coverage));
    serde_json::from_str(line).unwrap()
}

/// A clamped cast with two sessions (PLAN P1d with TRUE END): the old session starts at 1 s, the
/// new one three days in, the file was last written at 1,000 s. The answer at 2,000 s is held by a
/// row drawn inside its session but stamped past the floor of the file time, the call of the new
/// session is held by a row drawn before that session started. Neither rule hides the other's
/// result on the same cast: the pre-session row holds nothing and the late hold is refused (the
/// after-end half of P1d part 2), the answer lands in after-recording and the lower end is unmoved.
#[test]
fn on_a_clamped_cast_with_two_sessions_a_pre_session_row_holds_nothing_and_a_late_hold_is_refused()
{
    const OLD: &str = "aaaaaaaa-1111-4111-8111-111111111111";
    const NEW: &str = "bbbbbbbb-2222-4222-8222-222222222222";
    const D: i64 = 3 * 86_400;
    let lines = [
        of_session(OLD, typed("start the lantern count", 1)),
        of_session(
            OLD,
            assistant_text("The lanterns are lit along the pier.", 2_000),
        ),
        of_session(NEW, bash("b1", "make lanterns", D)),
        of_session(NEW, tool_result("b1", D + 1)),
    ];
    let rows = [
        user(1, 1, "start the lantern count"),
        Entry::turn(
            2,
            50_000,
            TurnRole::Assistant,
            "The lanterns are lit along the pier.",
        ),
        Entry::turn(3, 60_000, TurnRole::Tool, "Ran 1 shell command"),
    ];
    let r = run_filed(&rows, &lines, 1_000);
    assert_eq!(
        cover_of(&r, "make lanterns")["how"],
        "none",
        "{:?}",
        r.coverage
    );
    let answer = cover_of(&r, "lanterns are lit");
    assert_eq!(answer["how"], "none", "{:?}", r.coverage);
    assert_eq!(answer["reason"], "after_recording", "{:?}", r.coverage);
    let late: Vec<&String> = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: refused-after-recording:"))
        .collect();
    assert_eq!(late.len(), 1, "{:?}", r.listed);
    assert!(
        late[0].contains(" [held by seq 2 in pass 1, margin 1000.000] [after seq "),
        "{late:?}"
    );
    assert_eq!(r.held_after_file_end, 0, "{}", r.line());
    let note = r.end_note.clone().unwrap_or_default();
    assert!(
        note.starts_with(
            "recording end: clamped, lower 100.000 s, set by the header, upper mtime 1000.000 s,"
        ),
        "{note}"
    );
    // The refused hold leaves the lower end where the recording has it without that row.
    let without = [rows[0].clone(), rows[2].clone()];
    let bare = run_filed(&without, &lines, 1_000);
    assert_eq!(bare.end_note, r.end_note, "{:?}", bare.listed);
    assert_eq!(bare.held_after_file_end, 0, "{}", bare.line());
}
