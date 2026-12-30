//! A strip block is known by its window block id (ADR 69, RC-PLAN): its rows stand at one place of
//! the row canvas, those rows came from one window block, and the one block item with that id
//! holds the strip block whole. Each refusal keeps today's gap and is counted by name.

use super::transcript_overlay_test::{cast, page, shaded};
use super::transcript_replay_test::shape;
use crate::helpers::claude_cast::*;
use crate::helpers::ledger_blocks::{answer as block_answer, unknown, user as block_user};
use agr::transcript::{convert_report, Converted, Ledger, RcLog, Role};
use tempfile::TempDir;

/// A continuation row of the block above it.
fn line(text: &str) -> String {
    format!("  {text}\r\n")
}

fn blank() -> String {
    " \r\n".to_string()
}

/// The marker of a page the user scrolled up on, without the new-messages pill.
fn jump() -> String {
    format!("{}\r\n", shaded("Jump to bottom (click) ↓"))
}

fn kettle() -> Vec<String> {
    vec![
        answer("amber kettle hums softly"),
        line("beside the quiet harbour"),
        line("while gulls circle twice"),
    ]
}

fn fern() -> String {
    answer("drowsy fern unfolds")
}

fn orchard() -> Vec<String> {
    vec![
        answer("dusky orchard sways"),
        line("as violet clouds drift"),
    ]
}

/// The last page: the conversation moved on, the opening blocks left the screen.
fn bottom() -> Vec<String> {
    [
        vec![user("one more")],
        orchard(),
        vec![user("fine"), answer("ok")],
    ]
    .concat()
}

/// The opening (`user`, kettle, fern) on screen, then a second turn, then the bottom page:
/// the opening has left the window. `over` is drawn after that, then the bottom page again.
fn opening_then(over: &[String]) -> Converted {
    let opening = [vec![user("tell me a verse")], kettle(), vec![fern()]].concat();
    let second = [vec![user("say a verse")], orchard()].concat();
    let third = [
        vec![fern()],
        second.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    convert(&[
        opening.clone(),
        [opening, second].concat(),
        third,
        bottom(),
        over.to_vec(),
        bottom(),
    ])
}

fn convert(pages: &[Vec<String>]) -> Converted {
    let mut c = cast();
    for p in pages {
        page(&mut c, 1.0, p);
    }
    let dir = TempDir::new().unwrap();
    convert_report(&c.write(dir.path(), "canvas.cast")).unwrap()
}

fn gaps_with(got: &Converted, text: &str) -> usize {
    got.entries
        .iter()
        .filter(|e| e.role() == Role::Gap && e.text().is_some_and(|t| t.starts_with(text)))
        .count()
}

fn count(got: &Converted, name: &str) -> u64 {
    got.report.rc.get(name).copied().unwrap_or(0)
}

#[test]
fn a_strip_block_at_its_canvas_place_held_whole_by_its_item_leaves_no_gap() {
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let got = opening_then(&over);
    let all = shape(&got.entries);
    assert_eq!(gaps_with(&got, "tell me a verse"), 0, "{all:?}");
    assert_eq!(gaps_with(&got, "drowsy fern unfolds"), 0, "{all:?}");
    assert_eq!(count(&got, "rc_known"), 3, "{:?}", got.report.rc);
    // Each known block names the output entry that holds it.
    assert_eq!(got.report.rc_known.len(), 3);
    for r in &got.report.rc_known {
        let seq = r.holder_seq.expect("a holder entry");
        let held = got.entries.iter().find(|e| e.seq() == seq).unwrap();
        assert_ne!(held.role(), Role::Gap, "{all:?}");
    }
}

#[test]
fn a_strip_that_fits_two_canvas_places_keeps_its_gap() {
    // The same answer pair stands twice, the strip shows only that pair: two places tie.
    let pair = [kettle(), vec![fern()]].concat();
    let first = [vec![user("tell me a verse")], pair.clone()].concat();
    let both = [first.clone(), vec![user("say a verse")], pair.clone()].concat();
    let third = [
        vec![fern(), user("say a verse")],
        pair.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    let over = [pair, vec![blank(), jump()]].concat();
    let got = convert(&[first, both, third, bottom(), over, bottom()]);
    assert_eq!(
        gaps_with(&got, "drowsy fern unfolds"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert_eq!(count(&got, "rc_tie"), 2, "{:?}", got.report.rc);
    assert_eq!(count(&got, "rc_known"), 0, "{:?}", got.report.rc);
}

#[test]
fn a_strip_with_no_anchor_on_the_canvas_keeps_its_gap() {
    // One text row and blanks: no 4-row window with 2 text rows.
    let over = vec![user("tell me a verse"), blank(), blank(), blank(), jump()];
    let got = opening_then(&over);
    assert_eq!(
        gaps_with(&got, "tell me a verse"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert_eq!(count(&got, "rc_no_anchor"), 1, "{:?}", got.report.rc);
    assert_eq!(count(&got, "rc_known"), 0, "{:?}", got.report.rc);
}

#[test]
fn a_strip_block_with_a_row_off_its_canvas_slot_keeps_its_gap() {
    // The answer shows one row more than the canvas holds at its place.
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![line("and one row more"), fern(), jump()],
    ]
    .concat();
    let got = opening_then(&over);
    assert_eq!(
        gaps_with(&got, "amber kettle hums softly"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert_eq!(count(&got, "rc_strip_conflict"), 3, "{:?}", got.report.rc);
    assert_eq!(count(&got, "rc_known"), 0, "{:?}", got.report.rc);
}

#[test]
fn a_strip_block_whose_canvas_rows_carry_no_one_id_keeps_its_gap() {
    // A scrolled-up page is placed on the canvas but proves no window block: its rows carry no
    // id, the strip over them keeps today's result.
    let opening = [vec![user("tell me a verse")], kettle(), vec![fern()]].concat();
    let second = [vec![user("say a verse")], orchard()].concat();
    let third = [
        vec![fern()],
        second.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    let scrolled = [opening.clone(), vec![user("say a verse")]].concat();
    let over = [opening.clone(), vec![jump()]].concat();
    let got = convert(&[
        opening.clone(),
        [opening, second].concat(),
        third,
        bottom(),
        scrolled,
        bottom(),
        over,
        bottom(),
    ]);
    assert_eq!(
        gaps_with(&got, "drowsy fern unfolds"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert_eq!(count(&got, "rc_two_ids"), 3, "{:?}", got.report.rc);
    assert_eq!(count(&got, "rc_known"), 0, "{:?}", got.report.rc);
}

#[test]
fn a_repeated_call_keeps_both_occurrences_and_the_strip_copy_leaves() {
    let call = tool("Bash(ls the shed)", "rake and spade");
    let first = vec![user("tell me a verse"), call.clone(), fern()];
    let both = [
        first.clone(),
        vec![user("say a verse"), call.clone(), fern()],
    ]
    .concat();
    let third = [
        vec![fern(), user("say a verse"), call.clone(), fern()],
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    let over = vec![user("say a verse"), call.clone(), fern(), jump()];
    let got = convert(&[first, both, third, bottom(), over, bottom()]);
    let all = shape(&got.entries);
    let calls = got
        .entries
        .iter()
        .filter(|e| {
            e.role() == Role::Tool && e.text().is_some_and(|t| t.starts_with("Bash(ls the shed)"))
        })
        .count();
    assert_eq!(calls, 2, "{all:?}");
    assert_eq!(gaps_with(&got, "say a verse"), 0, "{all:?}");
    assert_eq!(gaps_with(&got, "drowsy fern unfolds"), 0, "{all:?}");
    assert_eq!(count(&got, "rc_known"), 3, "{:?}", got.report.rc);
    // The strip shows the second turn: its holders are the second call's entries.
    let second_call = got
        .entries
        .iter()
        .filter(|e| e.role() == Role::Tool)
        .nth(1)
        .unwrap()
        .seq();
    assert!(
        got.report
            .rc_known
            .iter()
            .any(|r| r.holder_seq == Some(second_call)),
        "{all:?}"
    );
}

#[test]
fn a_dialog_page_never_takes_the_canvas_path() {
    // Rows with no marker only: a dialog page. Its rows equal canvas rows, it stays a gap.
    let over = vec![
        line("amber kettle hums softly"),
        line("beside the quiet harbour"),
        line("while gulls circle twice"),
        line("drowsy fern unfolds"),
    ];
    let got = opening_then(&over);
    assert_eq!(
        gaps_with(&got, "amber kettle hums softly"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert!(got.report.rc.is_empty(), "{:?}", got.report.rc);
}

// --- the holder (ledger): one block item of the id, holding the strip block whole ---

/// `page` aligned at 1000, then `later` at 1100 and the window moved on at 1200: the strip
/// `strip`, its blocks carrying the ids `page` got, comes at 2000.
fn strip_by_id(
    page: &[agr::transcript::Block],
    later: &[agr::transcript::Block],
    strip: &[agr::transcript::Block],
) -> (RcLog, Vec<String>) {
    let mut l = Ledger::new();
    l.align(page, 1000).unwrap();
    let ids = l.window_ids(page).unwrap();
    l.align(later, 1100).unwrap();
    l.align(&[block_user("onward"), block_answer("further on")], 1200)
        .unwrap();
    l.scrolled(strip, &vec![false; strip.len()], 2000);
    l.strip_ids(ids);
    l.close().unwrap();
    let rc = l.rc_take();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    (rc, crate::helpers::ledger_blocks::shape(&done.entries))
}

#[test]
fn the_item_of_the_id_that_holds_other_rows_keeps_the_gap() {
    // The 0to19ot 8060 shape: the block grew to other rows after the strip's version, the item
    // holds the later text, the strip's rows are not in it as one run.
    let page = [block_user("look in the shed"), block_answer("rake and")];
    let later = [
        block_user("look in the shed"),
        block_answer("rake and spade"),
    ];
    let (rc, all) = strip_by_id(
        &page,
        &later,
        &[block_user("look in the shed"), block_answer("rake and")],
    );
    assert_eq!(
        rc.counts.get("rc_not_whole"),
        Some(&1),
        "{:?} {all:?}",
        rc.counts
    );
    assert!(
        all.iter()
            .any(|t| t.starts_with("gap:") && t.ends_with("rake and")),
        "{all:?}"
    );
}

#[test]
fn an_id_with_no_block_item_keeps_the_gap() {
    // The window block was unknown rows: no block item holds them.
    let page = [
        block_user("look in the shed"),
        unknown("a row with no marker"),
    ];
    let (rc, all) = strip_by_id(
        &page,
        &page,
        &[
            block_user("look in the shed"),
            unknown("a row with no marker"),
        ],
    );
    assert_eq!(
        rc.counts.get("rc_no_item"),
        Some(&1),
        "{:?} {all:?}",
        rc.counts
    );
    assert!(
        all.iter()
            .any(|t| t.starts_with("gap:") && t.ends_with("a row with no marker")),
        "{all:?}"
    );
}

#[test]
fn a_strip_with_one_row_off_its_canvas_slot_knows_none_of_its_blocks() {
    // The strip draws another prompt where the opening prompt stood: no real scroll does that,
    // so the blocks that do stand at their place prove nothing either, their gaps stay.
    let over = [vec![user("some other ask")], kettle(), vec![fern(), jump()]].concat();
    let got = opening_then(&over);
    assert_eq!(
        gaps_with(&got, "drowsy fern unfolds"),
        1,
        "{:?}",
        shape(&got.entries)
    );
    assert_eq!(count(&got, "rc_known"), 0, "{:?}", got.report.rc);
    assert_eq!(count(&got, "rc_strip_conflict"), 3, "{:?}", got.report.rc);
}

#[test]
fn each_rc_record_names_the_digest_of_the_rows_its_holder_holds() {
    // The gate measure finds the gap a record stands for by its time and the digest of its text,
    // whitespace collapsed: the digest is that of rows the holder entry holds.
    use sha2::{Digest, Sha256};
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let mut c = cast();
    let opening = [vec![user("tell me a verse")], kettle(), vec![fern()]].concat();
    let second = [vec![user("say a verse")], orchard()].concat();
    let third = [
        vec![fern()],
        second.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    for p in [
        opening.clone(),
        [opening, second].concat(),
        third,
        bottom(),
        over,
        bottom(),
    ] {
        page(&mut c, 1.0, &p);
    }
    let dir = TempDir::new().unwrap();
    let input = c.write(dir.path(), "canvas.cast");
    let records = dir.path().join("rc.jsonl");
    let turns = dir.path().join("turns.jsonl");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_agr"))
        .arg("transcript")
        .arg(&input)
        .arg("-o")
        .arg(&turns)
        .env("NO_COLOR", "1")
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join(".config"))
        .env("AGR_RC_RECORDS", &records)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let entries: Vec<serde_json::Value> = std::fs::read_to_string(&turns)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let known: Vec<serde_json::Value> = std::fs::read_to_string(&records)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|r| r["kind"] == "rc-known")
        .collect();
    assert_eq!(known.len(), 3);
    let digest = |rows: &[&str]| {
        let text = rows
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        format!("{:x}", Sha256::digest(text.as_bytes()))
    };
    for r in &known {
        let sha = r["text_sha"].as_str().expect("a text digest");
        let n = r["rows"].as_u64().unwrap() as usize;
        let holder = entries
            .iter()
            .find(|e| e["seq"] == r["holder_seq"])
            .expect("the holder entry");
        let lines: Vec<&str> = holder["text"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        assert!(
            lines.windows(n).any(|w| digest(w) == sha),
            "{r} not held by {holder}"
        );
    }
}

/// One run of the binary over the pages: the turns, the `.entries` lines of the coverage dump and
/// the lines of the rc records. The cast event index of page `n` is `n + 1`, event 0 is the
/// alternate screen switch `cast()` writes first.
fn run_listings(
    pages: &[Vec<String>],
    env: &[(&str, &str)],
) -> (
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
) {
    let mut c = cast();
    for p in pages {
        page(&mut c, 1.0, p);
    }
    let dir = TempDir::new().unwrap();
    let input = c.write(dir.path(), "canvas.cast");
    let records = dir.path().join("rc.jsonl");
    let turns = dir.path().join("turns.jsonl");
    let coverage = dir.path().join("cov.jsonl");
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_agr"));
    cmd.arg("transcript")
        .arg(&input)
        .arg("-o")
        .arg(&turns)
        .env("NO_COLOR", "1")
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join(".config"))
        .env("AGR_RC_RECORDS", &records)
        .env("AGR_CHECK_COVERAGE", &coverage)
        .stdin(std::process::Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let read = |p: &std::path::Path| -> Vec<serde_json::Value> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let mut entries_path = coverage.into_os_string();
    entries_path.push(".entries");
    (
        read(&turns),
        read(std::path::Path::new(&entries_path)),
        read(&records),
    )
}

/// The identity of the strip blocks each gap that starts with one of `texts` came from, per gap:
/// the cast event index of the strip and the index of the block's first row in it. A gap the store
/// merged from several strips names each of them.
fn strip_ids_of_gaps(
    turns: &[serde_json::Value],
    entries: &[serde_json::Value],
    texts: &[&str],
) -> Vec<Vec<(u64, u64)>> {
    let mut out = Vec::new();
    for t in turns.iter().filter(|t| t["role"] == "gap") {
        let text = t["text"].as_str().unwrap_or("");
        if !texts.iter().any(|x| text.starts_with(x)) {
            continue;
        }
        let e = entries
            .iter()
            .find(|e| e["entry"] == t["seq"])
            .expect("an entry line per turn");
        let strips = e["strips"].as_array().expect("a gap names its strips");
        out.push(
            strips
                .iter()
                .map(|s| (s[0].as_u64().unwrap(), s[1].as_u64().unwrap()))
                .collect(),
        );
    }
    out
}

fn opening_pages(over: &[String]) -> Vec<Vec<String>> {
    let opening = [vec![user("tell me a verse")], kettle(), vec![fern()]].concat();
    let second = [vec![user("say a verse")], orchard()].concat();
    let third = [
        vec![fern()],
        second.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    vec![
        opening.clone(),
        [opening, second].concat(),
        third,
        bottom(),
        over.to_vec(),
        bottom(),
    ]
}

#[test]
fn each_kept_strip_gap_names_the_cast_event_and_first_row_of_its_strip_block() {
    // The strip with one row off its slot refuses its three blocks (`rc_strip_conflict`) and keeps
    // the gaps of the other prompt and the fern, both drawn by the one strip at event 5.
    let over = [vec![user("some other ask")], kettle(), vec![fern(), jump()]].concat();
    let (turns, entries, _) = run_listings(&opening_pages(&over), &[]);
    let ids = strip_ids_of_gaps(&turns, &entries, &["some other ask", "drowsy fern unfolds"]);
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.iter().all(|g| g.len() == 1 && g[0].0 == 5), "{ids:?}");
    let mut rows: Vec<u64> = ids.iter().map(|g| g[0].1).collect();
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(rows.len(), 2, "one first row per block: {ids:?}");
}

#[test]
fn a_gap_kept_by_a_tie_names_its_cast_event_and_first_row_too() {
    // The same answer pair stands twice, the strip shows only that pair: two places tie and the
    // gap comes through the store, not through a place.
    let pair = [kettle(), vec![fern()]].concat();
    let first = [vec![user("tell me a verse")], pair.clone()].concat();
    let both = [first.clone(), vec![user("say a verse")], pair.clone()].concat();
    let third = [
        vec![fern(), user("say a verse")],
        pair.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    let over = [pair, vec![blank(), jump()]].concat();
    let pages = vec![first, both, third, bottom(), over, bottom()];
    let (turns, entries, _) = run_listings(&pages, &[]);
    let ids = strip_ids_of_gaps(&turns, &entries, &["drowsy fern unfolds"]);
    assert_eq!(ids.len(), 1, "{ids:?}");
    assert!(ids[0].iter().all(|(event, _)| *event == 5), "{ids:?}");
    assert!(!ids[0].is_empty(), "{ids:?}");
}

#[test]
fn each_rc_record_names_the_cast_event_and_first_row_of_its_strip_block() {
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let (_, _, records) = run_listings(&opening_pages(&over), &[]);
    let known: Vec<&serde_json::Value> =
        records.iter().filter(|r| r["kind"] == "rc-known").collect();
    assert_eq!(known.len(), 3);
    assert!(known.iter().all(|r| r["event"] == 5), "{known:?}");
    let rows: Vec<u64> = known
        .iter()
        .map(|r| r["first_row"].as_u64().expect("a first row"))
        .collect();
    assert!(rows.windows(2).all(|w| w[0] < w[1]), "{rows:?}");
}

/// The scenarios of this file as page lists, by name: the same casts the tests above draw.
fn rc_off_scenarios() -> Vec<(&'static str, Vec<Vec<String>>)> {
    let known = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let off_slot = [
        vec![user("tell me a verse")],
        kettle(),
        vec![line("and one row more"), fern(), jump()],
    ]
    .concat();
    let other = [vec![user("some other ask")], kettle(), vec![fern(), jump()]].concat();
    let no_anchor = vec![user("tell me a verse"), blank(), blank(), blank(), jump()];
    let pair = [kettle(), vec![fern()]].concat();
    let first = [vec![user("tell me a verse")], pair.clone()].concat();
    let both = [first.clone(), vec![user("say a verse")], pair.clone()].concat();
    let third = [
        vec![fern(), user("say a verse")],
        pair.clone(),
        vec![user("one more")],
        orchard(),
    ]
    .concat();
    let tie_over = [pair, vec![blank(), jump()]].concat();
    vec![
        ("known", opening_pages(&known)),
        ("off_slot", opening_pages(&off_slot)),
        ("other_ask", opening_pages(&other)),
        ("no_anchor", opening_pages(&no_anchor)),
        (
            "tie",
            vec![first, both, third, bottom(), tie_over, bottom()],
        ),
    ]
}

#[test]
fn output_with_rc_off_is_byte_equal_to_the_output_before_rc() {
    // The expected files are the turns of the same casts converted by the build before RC
    // (a6f01ae7), invented text only. `AGR_RC_OFF` skips the RC lookup, so no gap leaves by id.
    let dir = "tests/fixtures/rc_off";
    let mut differs_with_rc_on = 0;
    for (name, pages) in rc_off_scenarios() {
        let want = std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap();
        let (_, _, off_records) = run_listings(&pages, &[("AGR_RC_OFF", "1")]);
        let got = run_turns_bytes(&pages, &[("AGR_RC_OFF", "1")]);
        assert_eq!(got, want, "{name}: RC off differs from the pre-RC output");
        assert!(
            off_records.iter().all(|r| r["kind"] != "rc-known"),
            "{name}: RC off made a record"
        );
        if run_turns_bytes(&pages, &[]) != want {
            differs_with_rc_on += 1;
        }
    }
    // A comparison that could not fail proves nothing: RC on changes at least one scenario.
    assert!(differs_with_rc_on >= 1);
}

/// The bytes of the turns file the binary writes for the pages.
fn run_turns_bytes(pages: &[Vec<String>], env: &[(&str, &str)]) -> String {
    let mut c = cast();
    for p in pages {
        page(&mut c, 1.0, p);
    }
    let dir = TempDir::new().unwrap();
    let input = c.write(dir.path(), "canvas.cast");
    let turns = dir.path().join("turns.jsonl");
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_agr"));
    cmd.arg("transcript")
        .arg(&input)
        .arg("-o")
        .arg(&turns)
        .env("NO_COLOR", "1")
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join(".config"))
        .stdin(std::process::Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(&turns).unwrap()
}

#[test]
fn the_gap_rc_removes_names_the_event_and_first_row_of_the_record_that_stands_for_it() {
    // Guard for the gate measure: a base gap (RC off) and the record RC wrote for it carry the one
    // identity, so the measure binds them by it and never by text.
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let pages = opening_pages(&over);
    let (_, _, on) = run_listings(&pages, &[]);
    let (turns, entries, off) = run_listings(&pages, &[("AGR_RC_OFF", "1")]);
    let records: Vec<(u64, u64)> = on
        .iter()
        .filter(|r| r["kind"] == "rc-known")
        .map(|r| {
            (
                r["event"].as_u64().unwrap(),
                r["first_row"].as_u64().unwrap(),
            )
        })
        .collect();
    let gaps = strip_ids_of_gaps(
        &turns,
        &entries,
        &["tell me a verse", "amber kettle", "drowsy fern"],
    );
    assert!(off.iter().all(|r| r["kind"] != "rc-known"));
    assert!(!gaps.is_empty());
    for g in gaps.iter().flatten() {
        assert!(records.contains(g), "{g:?} has no record in {records:?}");
    }
}

/// Two strips draw the same blocks, at 2000 and 3000. The first knows them by `ids`, the second by
/// none. The entries as (role, time, text).
fn two_strips(ids: Option<Vec<Option<u64>>>) -> (Vec<(Role, u64, String)>, RcLog) {
    let page = [
        block_user("look in the shed"),
        block_answer("rake and spade"),
    ];
    let mut l = Ledger::new();
    l.align(&page, 1000).unwrap();
    let window = l.window_ids(&page).unwrap();
    l.align(&[block_user("onward"), block_answer("further on")], 1200)
        .unwrap();
    let strip = [
        block_user("look in the shed"),
        block_answer("rake and spade"),
    ];
    l.scrolled(&strip, &[false, false], 2000);
    l.strip_ids(ids.map_or(vec![None, None], |_| window.clone()));
    l.scrolled(&strip, &[false, false], 3000);
    l.strip_ids(vec![None, None]);
    l.close().unwrap();
    let rc = l.rc_take();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    let out = done
        .entries
        .iter()
        .map(|e| (e.role(), e.time_ms(), e.text().unwrap_or("").to_string()))
        .collect();
    (out, rc)
}

#[test]
fn a_gap_whose_strip_blocks_are_not_all_known_by_id_is_the_gap_without_rc() {
    // The first strip is known by id, the second is not: the key still has a strip block that
    // draws its gap, so the gap stays where and when its first strip put it, as without RC.
    let (with_rc, rc) = two_strips(Some(Vec::new()));
    let (without, _) = two_strips(None);
    assert_eq!(rc.counts.get("rc_known"), Some(&2), "{:?}", rc.counts);
    assert_eq!(with_rc, without);
}

#[test]
fn a_gap_whose_strip_blocks_are_all_known_by_id_leaves() {
    // Guard: the same two strips both known by id leave no gap of that key.
    let page = [
        block_user("look in the shed"),
        block_answer("rake and spade"),
    ];
    let mut l = Ledger::new();
    l.align(&page, 1000).unwrap();
    let window = l.window_ids(&page).unwrap();
    l.align(&[block_user("onward"), block_answer("further on")], 1200)
        .unwrap();
    for t in [2000, 3000] {
        l.scrolled(&page, &[false, false], t);
        l.strip_ids(window.clone());
    }
    l.close().unwrap();
    let rc = l.rc_take();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    assert_eq!(rc.counts.get("rc_known"), Some(&4), "{:?}", rc.counts);
    assert!(
        done.entries
            .iter()
            .all(|e| e.role() != Role::Gap || e.text().is_none_or(str::is_empty)),
        "{:?}",
        crate::helpers::ledger_blocks::shape(&done.entries)
    );
}

#[test]
fn a_key_with_a_strip_block_not_known_by_id_is_counted_as_mixed() {
    let (_, rc) = two_strips(Some(Vec::new()));
    assert_eq!(rc.counts.get("rc_mixed_key"), Some(&2), "{:?}", rc.counts);
}

#[test]
fn every_strip_block_is_listed_with_its_identity_and_fate() {
    // The records file lists each strip block, known by id or not, so the gate measure can name
    // a record no gap stands for.
    let over = [
        vec![user("tell me a verse")],
        kettle(),
        vec![fern(), jump()],
    ]
    .concat();
    let (_, _, on) = run_listings(&opening_pages(&over), &[]);
    let (_, _, off) = run_listings(&opening_pages(&over), &[("AGR_RC_OFF", "1")]);
    let blocks = |v: &[serde_json::Value]| -> Vec<(u64, u64, String, bool)> {
        v.iter()
            .filter(|r| r["kind"] == "rc-block")
            .map(|r| {
                (
                    r["event"].as_u64().unwrap(),
                    r["first_row"].as_u64().unwrap(),
                    r["fate"].as_str().unwrap().to_string(),
                    r["by_id"].as_bool().unwrap(),
                )
            })
            .collect()
    };
    let (b_on, b_off) = (blocks(&on), blocks(&off));
    assert!(b_on.len() >= 3, "{b_on:?}");
    assert!(b_off.iter().all(|b| !b.3), "{b_off:?}");
    // The same blocks with the same fate, only the id mark differs.
    let strip = |v: &[(u64, u64, String, bool)]| -> Vec<(u64, u64, String)> {
        v.iter().map(|b| (b.0, b.1, b.2.clone())).collect()
    };
    assert_eq!(strip(&b_on), strip(&b_off));
    assert!(b_on.iter().any(|b| b.3));
}

#[test]
fn a_stored_cut_block_stitched_into_a_ledger_block_is_listed_as_stitched() {
    // A strip block that continues exactly one ledger block is its own end: no gap and no
    // redraw, so the records file must say what became of it (the gate names every record by it).
    let page = [
        block_user("look in the shed"),
        block_answer("rake and spade\nhoe and trowel\nbucket and twine"),
    ];
    let mut l = Ledger::new();
    l.align(&page, 1000).unwrap();
    l.align(&[block_user("onward"), block_answer("further on")], 1200)
        .unwrap();
    let strip = [crate::helpers::ledger_blocks::cut(
        "hoe and trowel\nbucket and twine\nsack and string",
    )];
    l.scrolled(&strip, &[false], 2000);
    l.strip_ids(vec![None]);
    l.strip_origin(7, vec![Some(0)]);
    l.close().unwrap();
    let rc = l.rc_take();
    let fates: Vec<&str> = rc.blocks.iter().map(|b| b.fate).collect();
    assert_eq!(fates, vec!["stitched"], "{fates:?}");
}
