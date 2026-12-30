//! A block the user scrolled back to under the new-messages pill, found nowhere on the placed
//! page, is a redraw of earlier output when every one of its rows is a whole row of one output
//! entry first seen at or before it, which left the window at or before it (ADR decisions 62 and
//! 63, PLAN SCROLLBACK DROP). One entry holds one copy per strip. It leaves the output as
//! `scrollback-redraw`, listed with its place and its holder. Anything less stays a gap.

use super::transcript_overlay_scroll_test::pill;
use super::transcript_overlay_test::{cast, page};
use crate::helpers::claude_cast::{answer as c_answer, tool as c_tool, user as c_user, Cast};
use crate::helpers::ledger_blocks::{answer, cut, shape, unknown, user};
use agr::transcript::{convert_report, Block, Converted, Finished, Ledger};
use tempfile::TempDir;

const LANTERN: &str = "copper lantern glows\nunder the slate roof";

fn finished(l: Ledger) -> Finished {
    l.finish_with(&|_| None, &|_| Vec::new())
}

/// The gaps of the output that hold `text`.
fn gaps_of(done: &Finished, text: &str) -> usize {
    shape(&done.entries)
        .iter()
        .filter(|t| t.starts_with("gap:") && t.ends_with(text))
        .count()
}

/// The ledger holds `page` from 1000 on, the conversation moves on and `page` leaves the window
/// at 1200.
fn moved_on(page: &[Block]) -> Ledger {
    moved_on_from(Ledger::new(), page)
}

fn moved_on_from(mut l: Ledger, page: &[Block]) -> Ledger {
    let tail = [user("onward"), answer("further on")];
    l.align(page, 1000).unwrap();
    l.align(&[page, &tail].concat(), 1100).unwrap();
    l.align(&tail, 1200).unwrap();
    l
}

/// `moved_on(page)`, then a pill strip shows `strip` at 2000.
fn scrolled_back_to(page: &[Block], strip: &[Block]) -> Finished {
    let mut l = moved_on(page);
    l.scrolled_back(strip, &vec![false; strip.len()], 2000);
    finished(l)
}

fn stays_a_gap(done: &Finished, text: &str) {
    assert!(
        done.scrollback_redraw.is_empty(),
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(gaps_of(done, text), 1, "{:?}", shape(&done.entries));
}

// --- (a) the drop, its record and its holder ---

#[test]
fn a_pill_strip_block_equal_to_one_earlier_entry_leaves_the_output_with_its_holder() {
    let done = scrolled_back_to(&[user("light it"), answer(LANTERN)], &[answer(LANTERN)]);
    assert_eq!(gaps_of(&done, LANTERN), 0, "{:?}", shape(&done.entries));
    assert_eq!(done.scrollback_redraw.len(), 1);
    let d = &done.scrollback_redraw[0];
    assert_eq!((d.time_ms, d.holder_seq), (2000, 1));
    assert_eq!(done.entries[d.holder_seq as usize].text(), Some(LANTERN));
}

#[test]
fn of_two_earlier_entries_that_hold_every_row_the_later_one_is_the_holder() {
    // (a2) The same text was committed twice before the strip: the record names the second one.
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer(LANTERN),
            user("again"),
            answer(LANTERN),
        ],
        &[answer(LANTERN)],
    );
    assert_eq!(
        done.scrollback_redraw.len(),
        1,
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(done.scrollback_redraw[0].holder_seq, 3);
}

#[test]
fn two_copies_on_one_strip_with_one_holder_are_one_record_and_one_gap() {
    // R1: one entry holds one copy per strip.
    let done = scrolled_back_to(
        &[user("light it"), answer(LANTERN)],
        &[answer(LANTERN), answer(LANTERN)],
    );
    assert_eq!(
        done.scrollback_redraw.len(),
        1,
        "{:?}",
        shape(&done.entries)
    );
    assert_eq!(gaps_of(&done, LANTERN), 1, "{:?}", shape(&done.entries));
}

#[test]
fn two_copies_on_one_strip_with_two_holders_are_two_records() {
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer(LANTERN),
            user("again"),
            answer(LANTERN),
        ],
        &[answer(LANTERN), answer(LANTERN)],
    );
    assert_eq!(gaps_of(&done, LANTERN), 0, "{:?}", shape(&done.entries));
    // Records come in item order.
    let holders: Vec<u64> = done
        .scrollback_redraw
        .iter()
        .map(|d| d.holder_seq)
        .collect();
    assert_eq!(holders, [1, 3]);
}

#[test]
fn one_holder_covers_a_copy_on_each_of_two_strips() {
    let mut l = moved_on(&[user("light it"), answer(LANTERN)]);
    l.scrolled_back(&[answer(LANTERN), user("onward")], &[false, false], 2000);
    l.align(&[user("onward"), answer("further on"), user("then")], 2500)
        .unwrap();
    l.scrolled_back(&[answer(LANTERN), user("then")], &[false, false], 3000);
    let done = finished(l);
    assert_eq!(gaps_of(&done, LANTERN), 0, "{:?}", shape(&done.entries));
    assert_eq!(done.scrollback_redraw.len(), 2);
}

// --- R3: the holder left the window at or before the strip ---

#[test]
fn a_block_whose_equal_is_still_on_the_screen_keeps_the_gap() {
    let mut l = Ledger::new();
    l.align(&[user("light it"), answer(LANTERN)], 1000).unwrap();
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn a_block_whose_equal_leaves_the_screen_only_after_the_strip_keeps_the_gap() {
    let tail = [user("onward"), answer("further on")];
    let page = [user("light it"), answer(LANTERN)];
    let mut l = Ledger::new();
    l.align(&page, 1000).unwrap();
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    l.align(&[&page[..], &tail].concat(), 2500).unwrap();
    l.align(&tail, 3000).unwrap();
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn a_block_committed_early_that_still_stands_on_the_screen_keeps_the_gap() {
    // `settled one` vanishes from the page: the blocks above it go into the history at once and
    // stay in the window. The holder is still on the screen when the user scrolls back.
    let mut l = Ledger::new();
    l.align(
        &[
            user("light it"),
            answer(LANTERN),
            answer("settled one"),
            user("bottom"),
        ],
        1000,
    )
    .unwrap();
    for at in [1100, 1200, 1300] {
        l.align(
            &[
                user("light it"),
                answer(LANTERN),
                answer("settled one"),
                user("bottom"),
            ],
            at,
        )
        .unwrap();
    }
    l.align(&[user("light it"), answer(LANTERN), user("bottom")], 1500)
        .unwrap();
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    stays_a_gap(&finished(l), LANTERN);
}

// --- guard: the items are final when the rule reads them ---

#[test]
fn a_gap_put_in_above_the_holder_moves_the_holder_seq_with_it() {
    // `loose` lands after `light it`, above the holder: the holder seq is the holder's final one.
    let done = scrolled_back_to(
        &[user("light it"), answer(LANTERN)],
        &[user("light it"), unknown("loose"), answer(LANTERN)],
    );
    assert_eq!(
        done.scrollback_redraw.len(),
        1,
        "{:?}",
        shape(&done.entries)
    );
    let seq = done.scrollback_redraw[0].holder_seq as usize;
    assert_eq!(done.entries[seq].text(), Some(LANTERN));
    assert_eq!(seq, 2, "{:?}", shape(&done.entries));
}

// --- what stays a gap ---

#[test]
fn a_row_found_nowhere_keeps_the_gap() {
    // (b)
    let done = scrolled_back_to(
        &[user("light it"), answer(LANTERN)],
        &[answer("copper lantern glows\nover the tin roof")],
    );
    stays_a_gap(&done, "copper lantern glows\nover the tin roof");
}

#[test]
fn a_dialog_page_keeps_the_gap() {
    // (c) A dialog page is no scroll-back view.
    let mut l = moved_on(&[user("light it"), answer(LANTERN)]);
    l.align(&[unknown(LANTERN)], 2000).unwrap();
    l.align(&[user("onward"), answer("further on")], 3000)
        .unwrap();
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn a_block_without_a_non_blank_row_keeps_the_gap() {
    // (d)
    let done = scrolled_back_to(&[user("light it"), answer(LANTERN)], &[unknown("  \n  ")]);
    assert!(
        done.scrollback_redraw.is_empty(),
        "{:?}",
        shape(&done.entries)
    );
}

#[test]
fn a_skipped_page_keeps_the_gap() {
    // (e) A page the ledger skipped is no pill strip.
    let mut l = moved_on(&[user("light it"), answer(LANTERN)]);
    l.skipped_page(&[answer(LANTERN)], 2000);
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn a_key_a_skipped_page_fed_too_keeps_the_gap() {
    // (f) One key, fed by a pill strip and by a page without a place.
    let mut l = moved_on(&[user("light it"), answer(LANTERN)]);
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    l.skipped_page(&[answer(LANTERN)], 3000);
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn a_row_that_is_only_part_of_a_longer_row_keeps_the_gap() {
    // (g)
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer("copper lantern glows brightly\nunder the slate roof"),
        ],
        &[answer(LANTERN)],
    );
    stays_a_gap(&done, LANTERN);
}

#[test]
fn rows_found_only_in_a_version_that_left_the_output_keep_the_gap() {
    // (h) The window block read LANTERN, then changed: the earlier version is no output entry.
    let mut first = Ledger::new();
    first
        .align(&[user("light it"), answer(LANTERN)], 900)
        .unwrap();
    let mut l = moved_on_from(
        first,
        &[
            user("light it"),
            answer("copper lantern glows\nunder the reed roof"),
        ],
    );
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    // The replaced version gets a fate of its own at the end, the strip's copy is still a gap.
    let done = finished(l);
    assert!(
        done.scrollback_redraw.is_empty(),
        "{:?}",
        shape(&done.entries)
    );
    assert!(gaps_of(&done, LANTERN) >= 1, "{:?}", shape(&done.entries));
}

#[test]
fn text_equal_only_to_a_later_entry_keeps_the_gap() {
    // (i)
    let mut l = Ledger::new();
    l.align(&[user("light it")], 1000).unwrap();
    l.scrolled_back(&[answer(LANTERN)], &[false], 1500);
    let tail = [user("onward"), answer("further on")];
    let page = [user("light it"), answer(LANTERN)];
    l.align(&page, 2000).unwrap();
    l.align(&[&page[..], &tail].concat(), 2100).unwrap();
    l.align(&tail, 2200).unwrap();
    stays_a_gap(&finished(l), LANTERN);
}

#[test]
fn rows_spread_over_several_earlier_entries_keep_the_gap() {
    // (j) Each row is a whole row of an earlier entry, no one entry holds both.
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer("copper lantern glows\nand then it dims"),
            answer("rain falls\nunder the slate roof"),
        ],
        &[answer(LANTERN)],
    );
    stays_a_gap(&done, LANTERN);
}

#[test]
fn two_equal_rows_the_holder_has_apart_keep_the_gap() {
    // R4: the rows stand in the holder as one run in the same order, a set of rows is no proof.
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer("copper lantern glows\nunder the slate roof\ncopper lantern glows"),
        ],
        &[answer("copper lantern glows\ncopper lantern glows")],
    );
    stays_a_gap(&done, "copper lantern glows\ncopper lantern glows");
}

#[test]
fn two_equal_rows_the_holder_has_once_keep_the_gap() {
    // R4
    let done = scrolled_back_to(
        &[user("light it"), answer(LANTERN)],
        &[answer("copper lantern glows\ncopper lantern glows")],
    );
    stays_a_gap(&done, "copper lantern glows\ncopper lantern glows");
}

#[test]
fn rows_the_holder_has_far_apart_keep_the_gap() {
    // R4
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer("copper lantern glows\nand the wick burns low\nunder the slate roof"),
        ],
        &[answer(LANTERN)],
    );
    stays_a_gap(&done, LANTERN);
}

#[test]
fn rows_the_holder_has_in_the_other_order_keep_the_gap() {
    // R4
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer("under the slate roof\ncopper lantern glows"),
        ],
        &[answer(LANTERN)],
    );
    stays_a_gap(&done, LANTERN);
}

#[test]
fn rows_that_are_one_run_inside_a_longer_holder_leave_the_output() {
    // R4: a run inside a longer holder is still one run.
    let done = scrolled_back_to(
        &[
            user("light it"),
            answer(
                "the night is still\ncopper lantern glows\nunder the slate roof\nand all is quiet",
            ),
        ],
        &[answer(LANTERN)],
    );
    assert_eq!(gaps_of(&done, LANTERN), 0, "{:?}", shape(&done.entries));
    assert_eq!(done.scrollback_redraw.len(), 1);
}

#[test]
fn a_one_row_block_keeps_the_gap() {
    // (k) Decision 63: at least 2 non-blank rows.
    let done = scrolled_back_to(
        &[user("light it"), answer("copper lantern glows")],
        &[answer("copper lantern glows")],
    );
    stays_a_gap(&done, "copper lantern glows");
}

#[test]
fn an_entry_that_never_stood_in_the_window_holds_no_copy() {
    // A page scrolled up by the window's top shows a block above it: a gap at its place without a
    // window block. It holds the rows as one run, but never left the window, so R3 is unproven.
    let mut l = moved_on(&[user("light it"), answer("plain words")]);
    l.align(
        &[
            answer("copper lantern glows\nunder the slate roof\nall night long"),
            user("onward"),
            answer("further on"),
        ],
        1300,
    )
    .unwrap();
    l.scrolled_back(&[answer(LANTERN)], &[false], 2000);
    let done = finished(l);
    assert!(
        shape(&done.entries)
            .iter()
            .any(|t| t.starts_with("gap:") && t.ends_with("all night long")),
        "{:?}",
        shape(&done.entries)
    );
    stays_a_gap(&done, LANTERN);
}

#[test]
fn a_cut_entry_holds_no_copy() {
    let done = scrolled_back_to(&[user("light it"), cut(LANTERN)], &[answer(LANTERN)]);
    assert!(
        done.scrollback_redraw.is_empty(),
        "{:?}",
        shape(&done.entries)
    );
}

// --- the carrier and the check, through a recording ---

fn fence() -> String {
    c_tool("Bash(paint fence)", "fence painted green")
}

fn steps(to: usize) -> Vec<String> {
    (2..to)
        .flat_map(|i| {
            [
                c_user(&format!("step {i}")),
                c_answer(&format!("reply {i}")),
            ]
        })
        .collect()
}

/// The fence call scrolls off the screen, the user scrolls back up to `shown` under the pill.
fn scrolled_back_cast(shown: &[String]) -> Cast {
    let mut c = cast();
    page(&mut c, 1.0, &[c_user("paint the fence"), fence()]);
    let mut p = vec![c_user("paint the fence"), fence(), c_answer("done one")];
    page(&mut c, 1.0, &p);
    p.extend(steps(6));
    page(&mut c, 1.0, &p);
    let mut placed = vec![c_answer("done one")];
    placed.extend(steps(7));
    page(&mut c, 1.0, &placed);
    let mut frame = shown.to_vec();
    frame.push(pill());
    page(&mut c, 1.0, &frame);
    placed.push(c_answer("last one"));
    page(&mut c, 1.0, &placed);
    c
}

fn converted(c: &Cast) -> Converted {
    let dir = TempDir::new().unwrap();
    convert_report(&c.write(dir.path(), "scrollback.cast")).unwrap()
}

#[test]
fn a_block_drawn_under_the_pill_is_dropped_and_its_record_reaches_the_report() {
    let got = converted(&scrolled_back_cast(&[fence()]));
    let gaps: Vec<_> = got
        .entries
        .iter()
        .filter(|e| e.role() == agr::transcript::Role::Gap)
        .filter_map(|e| e.text())
        .collect();
    assert!(gaps.is_empty(), "{gaps:?}");
    let d = &got.report.scrollback_redraw;
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].time_ms, d[0].holder_seq), (5100, 1));
    assert_eq!(d[0].seq, 13);
}

#[test]
fn a_one_row_block_drawn_under_the_pill_stays_a_gap() {
    let got = converted(&scrolled_back_cast(&[c_answer("done one")]));
    assert!(got.report.scrollback_redraw.is_empty());
    assert!(
        got.entries
            .iter()
            .any(|e| e.role() == agr::transcript::Role::Gap && e.text() == Some("done one")),
        "{:?}",
        got.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
}

fn no_redraw(c: &Cast) {
    let got = converted(c);
    assert!(
        got.report.scrollback_redraw.is_empty(),
        "{:?}",
        got.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
}

fn ran() -> String {
    c_tool("Bash(true)", "ok")
}

/// The fence call scrolls off the screen, the window holds two equal calls, then `frames` are
/// drawn: a frame that shows one of the two calls ties, it is placed nowhere.
fn tied_frames(frames: &[Vec<String>]) -> Cast {
    let mut c = cast();
    page(&mut c, 1.0, &[c_user("paint the fence"), fence()]);
    let first = [c_user("paint the fence"), fence(), c_answer("done one")];
    page(&mut c, 1.0, &first);
    let mut old = vec![
        c_answer("done one"),
        ran(),
        c_answer("one"),
        ran(),
        c_answer("two"),
    ];
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    for frame in frames {
        page(&mut c, 0.1, frame);
    }
    old.push(c_answer("five"));
    page(&mut c, 1.0, &old);
    page(&mut c, 1.0, &old);
    c
}

#[test]
fn the_tied_frame_holds_the_fence_under_the_pill_as_a_redraw() {
    // The guards below are only worth something if the same frame with the pill drops.
    let got = converted(&tied_frames(&[vec![fence(), ran(), pill()]]));
    assert_eq!(
        got.report.scrollback_redraw.len(),
        1,
        "{:?}",
        got.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
}

#[test]
fn a_tied_frame_without_the_pill_is_no_redraw() {
    no_redraw(&tied_frames(&[vec![fence(), ran()]]));
}

#[test]
fn a_strip_whose_first_frame_had_no_pill_is_no_redraw() {
    // The pill frame is the tied frame scrolled up by one block, one strip with it.
    no_redraw(&tied_frames(&[
        vec![fence(), ran()],
        vec![c_user("paint the fence"), fence(), pill()],
    ]));
}

#[test]
fn a_strip_restarted_on_a_frame_without_the_pill_is_no_redraw() {
    // Two tied frames chain, the second scrolled down below the fence. The pill frame chains to
    // the second but draws other text over the row above the fence, which only the first drew:
    // the strip restarts with the frames before as its base, and the frame just before had no
    // pill.
    no_redraw(&tied_frames(&[
        vec![c_answer("long before"), fence(), ran()],
        vec![ran(), c_answer("hours")],
        vec![c_answer("much later"), fence(), ran(), pill()],
    ]));
}

/// The fence prompt and call as the transcript has them, one second into the recording.
fn fence_transcript() -> String {
    let stamp = |secs: i64| {
        chrono::DateTime::from_timestamp_millis(1_700_000_000_000 + secs * 1000)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    };
    [
        serde_json::json!({"type": "user", "isSidechain": false, "timestamp": stamp(1),
            "message": {"role": "user", "content": "paint the fence"}}),
        serde_json::json!({"type": "assistant", "isSidechain": false, "timestamp": stamp(1),
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "paint fence"}}]}}),
        serde_json::json!({"type": "user", "isSidechain": false, "timestamp": stamp(1),
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "fence painted green"}]}}),
    ]
    .iter()
    .map(|v| format!("{v}\n"))
    .collect()
}

#[test]
fn the_check_counts_the_drop_in_its_own_column_and_lists_it_with_its_holder() {
    let report = converted(&scrolled_back_cast(&[fence()]))
        .check(&fence_transcript())
        .unwrap();
    assert_eq!(report.scrollback_redraw, 1);
    assert_eq!(report.duplicates, 0, "{:?}", report.problems);
    assert!(
        report.line().contains(" scrollback-redraw 1"),
        "{}",
        report.line()
    );
    let listed: Vec<_> = report
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: scrollback-redraw: "))
        .collect();
    assert_eq!(
        listed,
        [
            "listed: scrollback-redraw: Bash(paint fence) ⎿ fence painted green holder seq 1 [seq 13, time 5.100]"
        ],
        "{:?}",
        report.listed
    );
}

#[test]
fn the_column_is_no_failure_of_the_check() {
    let report = converted(&scrolled_back_cast(&[fence()]))
        .check(&fence_transcript())
        .unwrap();
    let mut without = report.clone();
    without.scrollback_redraw = 0;
    assert_eq!(report.ok(), without.ok());
}
