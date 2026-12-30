//! A page at its one proven place whose Unknown block above the run grew by rows is the window
//! moved on, not a scroll-up (PLAN step 0b-1a).

use crate::helpers::claude_cast::*;
use agr::transcript::{convert_report, Converted};
use tempfile::TempDir;

const COLS: usize = 60;
const ROWS: usize = 16;
const GREY: &str = "\x1b[38;2;153;153;153m";

fn converted(pages: &[Vec<String>]) -> Converted {
    let mut c = Cast::new(COLS as u32, ROWS as u32);
    c.out(0.1, "\x1b[?1049h");
    for page in pages {
        c.out(1.0, frame(COLS, ROWS, &rows(page)));
    }
    let dir = TempDir::new().unwrap();
    convert_report(&c.write(dir.path(), "a.cast")).unwrap()
}

fn notice(rows: &[&str]) -> String {
    rows.iter().map(|r| format!("  {r}\r\n")).collect()
}

fn calling() -> String {
    format!("{GREY}⏺{RESET} Calling toolhub…\r\n")
}

fn grey(text: &str) -> String {
    format!("{GREY}⏺{RESET} {text}\r\n")
}

fn window(notice_rows: &[&str]) -> Vec<String> {
    vec![
        answer("First answer here."),
        user("a question"),
        notice(notice_rows),
        grey("Waiting one"),
        grey("Waiting two"),
        calling(),
    ]
}

/// The window moved on: the call finished and two blocks came below it, the notice above shows
/// `rows`.
fn moved(rows: &[&str]) -> Vec<String> {
    vec![
        answer("First answer here."),
        user("a question"),
        notice(rows),
        grey("Waiting one"),
        grey("Waiting two"),
        tool("Called toolhub", "done"),
        answer("Second answer."),
        user("next one"),
    ]
}

// The notice starts with a plain row as in the recordings: a `⎿` row right under a prompt is
// local command output, not the notice.
const SHOWN: [&str; 3] = ["call completed", "⎿  limit reached", "   resets at 3am"];

fn skipped(done: &Converted) -> Vec<String> {
    done.report
        .drop_log
        .iter()
        .filter(|d| d.rule.starts_with("skipped-"))
        .map(|d| format!("{} {}", d.rule, d.text))
        .collect()
}

#[test]
fn a_notice_that_grew_a_row_above_the_run_is_the_window_moved_on() {
    let grown = [SHOWN[0], SHOWN[1], SHOWN[2], "   ask your admin"];
    let done = converted(&[window(&SHOWN), window(&SHOWN), moved(&grown), moved(&grown)]);
    let got: Vec<String> = done
        .entries
        .iter()
        .map(|e| format!("{:?}:{}", e.role(), e.text().unwrap_or_default()))
        .collect();
    assert!(skipped(&done).is_empty(), "{:?}\n{got:#?}", skipped(&done));
    for turn in [
        "Tool:Called toolhub\n⎿  done",
        "Assistant:Second answer.",
        "User:next one",
    ] {
        assert_eq!(
            got.iter().filter(|g| *g == turn).count(),
            1,
            "{turn}: {got:#?}"
        );
    }
    let admin = got.iter().filter(|g| g.contains("ask your admin")).count();
    assert_eq!(admin, 1, "the notice takes its new row once: {got:#?}");
}

#[test]
fn a_notice_whose_first_rows_changed_stays_a_skipped_page() {
    // Guard: not the same rows grown, the page is not proven to be the window moved on.
    let other = [
        "call stopped",
        "⎿  limit reached",
        "   resets at 3am",
        "   ask your admin",
    ];
    let done = converted(&[window(&SHOWN), window(&SHOWN), moved(&other), moved(&other)]);
    assert!(!skipped(&done).is_empty(), "{:?}", done.report.drop_log);
}

#[test]
fn a_grown_notice_above_a_tied_run_stays_a_skipped_page() {
    // Guard (Ledger, the tie is easier to set up by blocks): `W1, W2` stands twice in the
    // window, no single place is proven, the grown notice above it proves nothing.
    use crate::helpers::ledger_blocks as b;
    use agr::transcript::{Ledger, ToolState};
    let run = |t: &str| b::tool(ToolState::Running, t);
    let mut l = Ledger::new();
    l.align(
        &[
            b::unknown("⎿  limit reached\n   resets at 3am"),
            run("W1"),
            run("W2"),
            run("Calling toolhub…"),
            run("W1"),
            run("W2"),
        ],
        1000,
    )
    .unwrap();
    l.align(
        &[
            b::unknown("⎿  limit reached\n   resets at 3am\n   ask your admin"),
            run("W1"),
            run("W2"),
            b::answer("Second answer."),
            b::user("next one"),
        ],
        2000,
    )
    .unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    assert!(log.iter().any(|d| d.rule == "skipped-ambiguous"), "{log:?}");
    // The skipped page leaves its rows as gaps, no turn takes them.
    let entries = l.finish();
    assert!(
        entries
            .iter()
            .filter(|e| e.role() != agr::transcript::Role::Gap)
            .all(|e| !e.text().unwrap_or_default().contains("Second answer.")),
        "{:?}",
        crate::helpers::ledger_blocks::shape(&entries)
    );
}

#[test]
fn a_notice_that_shrank_stays_a_skipped_page() {
    // Guard: fewer rows is no growth.
    let fewer = [SHOWN[0], SHOWN[1]];
    let done = converted(&[window(&SHOWN), window(&SHOWN), moved(&fewer), moved(&fewer)]);
    assert!(!skipped(&done).is_empty(), "{:?}", done.report.drop_log);
}

#[test]
fn a_notice_with_a_row_put_between_its_rows_stays_a_skipped_page() {
    // Guard: the old rows must stand first and in order, a row between them is a changed notice.
    let between = [SHOWN[0], SHOWN[1], "   ask your admin", SHOWN[2]];
    let done = converted(&[
        window(&SHOWN),
        window(&SHOWN),
        moved(&between),
        moved(&between),
    ]);
    assert!(!skipped(&done).is_empty(), "{:?}", done.report.drop_log);
}

#[test]
fn a_collapsed_notice_on_either_side_stays_a_skipped_page() {
    // Guard (Ledger, the parser sets `collapsed` only on tools): a collapsed block hides rows,
    // its rows prove no growth.
    use crate::helpers::ledger_blocks as b;
    use agr::transcript::{Block, ToolState};
    let run = |t: &str| b::tool(ToolState::Running, t);
    let notice = |text: &str, collapsed: bool| Block {
        collapsed,
        ..b::unknown(text)
    };
    for (old, new) in [(true, false), (false, true), (true, true)] {
        let mut l = b::aligned(&[
            vec![
                b::answer("First answer here."),
                notice("call completed\n⎿  limit reached", old),
                run("W1"),
                run("W2"),
            ],
            vec![
                b::answer("First answer here."),
                notice("call completed\n⎿  limit reached\n   ask your admin", new),
                run("W1"),
                run("W2"),
                b::answer("Second answer."),
            ],
        ]);
        l.close().unwrap();
        let log = l.drop_log();
        assert!(
            log.iter().any(|d| d.rule.starts_with("skipped-")),
            "{old} {new}: {log:?}"
        );
    }
}

#[test]
fn an_empty_notice_that_got_rows_stays_a_skipped_page() {
    // Guard (Ledger): a window block with no rows has no rows to grow from.
    use crate::helpers::ledger_blocks as b;
    use agr::transcript::ToolState;
    let run = |t: &str| b::tool(ToolState::Running, t);
    let mut l = b::aligned(&[
        vec![
            b::answer("First answer here."),
            b::unknown(""),
            run("W1"),
            run("W2"),
        ],
        vec![
            b::answer("First answer here."),
            b::unknown("ask your admin"),
            run("W1"),
            run("W2"),
            b::answer("Second answer."),
        ],
    ]);
    l.close().unwrap();
    let log = l.drop_log();
    assert!(
        log.iter().any(|d| d.rule.starts_with("skipped-")),
        "{log:?}"
    );
}

/// A running call: its head row and the rows under it.
fn running(head: &str, rows: &str) -> String {
    format!("{GREY}⏺{RESET} {head}\r\n  ⎿  {rows}\r\n")
}

#[test]
fn a_running_call_whose_head_changed_in_place_lists_the_old_head() {
    // The rows under the head stay, the head row changes: the old head is a listed drop. A
    // ticking timer, ` · 2s` or `(3s)`, is no head change, and its listed form is 0b-2's (Q13).
    let page = |call: String| vec![answer("First answer here."), user("a question"), call];
    let done = converted(&[
        page(running("Calling toolhub…", "query: usage limits")),
        page(running("Calling toolhub…", "query: usage limits")),
        page(running("Checking the usage limits", "query: usage limits")),
        page(running(
            "Checking the usage limits · 3s",
            "query: usage limits",
        )),
        page(running(
            "Checking the usage limits · 4s",
            "query: usage limits",
        )),
        page(tool("Called toolhub", "done")),
    ]);
    let heads: Vec<&str> = done
        .report
        .drop_log
        .iter()
        .filter(|d| d.rule == "replaced-animation")
        .map(|d| d.text.lines().next().unwrap_or_default())
        .collect();
    assert_eq!(
        heads
            .iter()
            .filter(|h| h.starts_with("Calling toolhub"))
            .count(),
        1,
        "{heads:?}"
    );
    // The listed old head reaches the output, a later version of the call does not take its place.
    let got: Vec<String> = done
        .entries
        .iter()
        .map(|e| format!("{:?}:{}", e.role(), e.text().unwrap_or_default()))
        .collect();
    assert!(
        got.iter()
            .any(|g| g.contains("Calling toolhub…\n⎿  query: usage limits")),
        "{got:#?}"
    );
}

#[test]
fn a_running_call_with_three_heads_over_the_same_rows_keeps_each_earlier_head_as_a_version() {
    // Decision 48 and Q1: a head drawn over in place is an earlier version of the call, a generic
    // `Running 1 shell command…` head as well.
    let page = |call: String| vec![answer("First answer here."), user("a question"), call];
    let rows = "$ grep -n AppDelegate Sources";
    let done = converted(&[
        page(running("Running 1 shell command…", rows)),
        page(running("Running 1 shell command…", rows)),
        page(running("Mapping the hub windows", rows)),
        page(running("Mapping the hub windows · 2s", rows)),
        page(running("Checking the hub page and its wiring", rows)),
        page(running("Checking the hub page and its wiring", rows)),
        page(tool("Ran 1 shell command", "12 matches")),
    ]);
    let versions: Vec<&str> = done
        .entries
        .iter()
        .filter(|e| e.is_running_version())
        .filter_map(|e| e.text())
        .collect();
    for head in ["Running 1 shell command…\n", "Mapping the hub windows"] {
        assert_eq!(
            versions.iter().filter(|v| v.starts_with(head)).count(),
            1,
            "{head}: {versions:?}"
        );
    }
}

#[test]
fn a_bracket_timer_ticking_on_one_head_gives_no_gap_per_tick() {
    // A ticking timer, ` · 2s` or `(3s)`, is no head change: no earlier version per tick.
    let page = |call: String| vec![answer("First answer here."), user("a question"), call];
    let mut pages: Vec<Vec<String>> = ["(3s)", "(3s)", "(4s)", "(5s)", "(6s)"]
        .iter()
        .map(|t| page(running(&format!("Bash(ls -la) {t}"), "$ ls -la")))
        .collect();
    pages.push(page(tool("Bash(ls -la)", "total 0")));
    let done = converted(&pages);
    let gaps: Vec<String> = done
        .entries
        .iter()
        .filter(|e| e.role() == agr::transcript::Role::Gap)
        .filter_map(|e| e.text().map(str::to_string))
        .collect();
    assert!(gaps.len() <= 1, "a gap per timer tick: {gaps:#?}");
}

/// Ledger pages of one running call drawn with each head and rows, then finished as `done`.
fn running_drawings(drawings: &[(&str, &str)], done: &str) -> Vec<String> {
    use crate::helpers::ledger_blocks as b;
    use agr::transcript::{Ledger, ToolState};
    let mut l = Ledger::new();
    for (i, (head, rows)) in drawings.iter().enumerate() {
        let call = b::tool(ToolState::Running, &format!("{head}\n⎿  {rows}"));
        l.align(
            &[b::user("a"), b::answer("b"), call],
            1000 + 1000 * i as u64,
        )
        .unwrap();
    }
    l.align(&[b::user("a"), b::answer("b"), b::done(done)], 9000)
        .unwrap();
    l.finish_with(&|_| None, &|_| Vec::new())
        .entries
        .iter()
        .map(|e| format!("{:?}:{}", e.role(), e.text().unwrap_or_default()))
        .collect()
}

#[test]
fn a_head_whose_bracket_argument_starts_with_a_digit_is_no_timer() {
    // `Fetch(10.0.0.1)` to `Fetch(10.0.0.2)` is a head change: a bracket is a timer only after a
    // space and with timer-shaped parts.
    let got = running_drawings(
        &[
            ("Fetch(10.0.0.1)", "waiting"),
            ("Fetch(10.0.0.2)", "waiting"),
        ],
        "Fetch(10.0.0.2)\n⎿  ok",
    );
    assert!(
        got.iter().any(|g| g.contains("10.0.0.1")),
        "the old head is gone: {got:#?}"
    );
}

#[test]
fn rows_whose_bracket_argument_starts_with_a_digit_are_other_rows() {
    // The rows side: `$ ping (10.0.0.1)` to `$ ping (10.0.0.2)` under one head is another call.
    let got = running_drawings(
        &[
            ("Running 1 shell command…", "$ ping (10.0.0.1)"),
            ("Running 1 shell command…", "$ ping (10.0.0.2)"),
        ],
        "Ran 1 shell command\n⎿  ok",
    );
    assert!(
        got.iter().any(|g| g.contains("10.0.0.1")),
        "the old rows are gone: {got:#?}"
    );
}

#[test]
fn a_flip_back_to_grown_rows_keeps_the_grown_drawing() {
    // The block flips back to an earlier title over grown rows: the same owner and head cannot
    // prove the earlier note holds them, the fuller drawing stays its own version (decision 48).
    let page = |call: String| vec![answer("First answer here."), user("a question"), call];
    let done = converted(&[
        page(running("Checking the pump", "$ toolhub status")),
        page(running("Checking the valve", "$ toolhub status")),
        page(running(
            "Checking the pump",
            "$ toolhub status and pressure",
        )),
        page(running(
            "Checking the seal",
            "$ toolhub status and pressure",
        )),
        page(tool("Ran 1 shell command", "done")),
    ]);
    let gaps: Vec<&str> = done
        .entries
        .iter()
        .filter(|e| e.role() == agr::transcript::Role::Gap)
        .filter_map(|e| e.text())
        .collect();
    assert!(
        gaps.iter()
            .any(|g| g.starts_with("Checking the pump") && g.contains("and pressure")),
        "{gaps:#?}"
    );
}

#[test]
fn a_running_head_that_flips_back_to_an_earlier_title_keeps_one_version_per_title() {
    // One window block: `Checking the pump` to `Checking the valve` and back, over the same rows. Each
    // distinct head of the block is one earlier version, the title it flips back to is no second one.
    let page = |call: String| vec![answer("First answer here."), user("a question"), call];
    let rows = "$ toolhub status pump";
    let done = converted(&[
        page(running("Checking the pump", rows)),
        page(running("Checking the pump", rows)),
        page(running("Checking the valve", rows)),
        page(running("Checking the valve · 2s", rows)),
        page(running("Checking the pump · 3s", rows)),
        page(running("Checking the pump · 4s", rows)),
        page(running("Checking the valve · 5s", rows)),
        page(tool("Ran 1 shell command", "pump ok")),
    ]);
    let gaps: Vec<&str> = done
        .entries
        .iter()
        .filter(|e| e.role() == agr::transcript::Role::Gap)
        .filter_map(|e| e.text())
        .collect();
    for head in ["Checking the pump", "Checking the valve"] {
        assert_eq!(
            gaps.iter().filter(|g| g.starts_with(head)).count(),
            1,
            "{head}: {gaps:#?}"
        );
    }
}
