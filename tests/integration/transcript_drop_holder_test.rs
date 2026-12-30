//! A dropped text is held only by the block it came from (decision 48, PLAN R.3 0b-1): equal text
//! in another block, or the text inside a longer one, is no cover. A drop with no owner is held
//! by nothing and stays listed.

use crate::helpers::ledger_blocks::*;
use agr::transcript::Ledger;

fn anchored(tail: &[agr::transcript::Block]) -> Vec<agr::transcript::Block> {
    let mut page = vec![user("one"), answer("two"), user("three")];
    page.extend(tail.iter().cloned());
    page
}

fn unshown(l: &Ledger, rule: &str) -> Vec<String> {
    l.lossy_texts()
        .get(rule)
        .map(|v| v.iter().map(|u| u.text.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_strip_row_with_no_owner_is_listed_though_a_block_holds_its_text() {
    let mut l = Ledger::new();
    l.follow(&anchored(&[]), 1000).unwrap();
    l.drop_strip_row("strip-held", "one");
    l.close().unwrap();
    assert_eq!(unshown(&l, "strip-held"), vec!["one".to_string()]);
}

#[test]
fn a_strip_row_with_no_owner_is_listed_though_a_block_holds_a_longer_text() {
    let mut l = Ledger::new();
    l.follow(
        &anchored(&[answer("a longer answer with one inside")]),
        1000,
    )
    .unwrap();
    l.drop_strip_row("strip-overwritten", "one inside");
    l.close().unwrap();
    assert_eq!(
        unshown(&l, "strip-overwritten"),
        vec!["one inside".to_string()]
    );
}

#[test]
fn a_vanished_unknown_block_is_listed_when_only_another_block_holds_its_text() {
    // The unknown block "two" vanishes, the answer "two" above is another block and holds nothing
    // of it: the block's own gap holds it (PLAN 0b-2 group d), never the answer.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("two"), unknown("two")], 1000)
        .unwrap();
    l.align(&[user("a"), answer("two"), user("c")], 2000)
        .unwrap();
    l.close().unwrap();
    let done = l.clone().finish_with(&|_| None, &|_| Vec::new());
    let rows = l.drop_log();
    let dropped: Vec<_> = rows.iter().filter(|d| d.text == "two").collect();
    assert!(
        !dropped.is_empty(),
        "no drop of the unknown block: {rows:?}"
    );
    for d in &dropped {
        assert!(!d.holds.is_empty(), "no holder named: {dropped:?}");
        for (seq, _, _) in &d.holds {
            let holder = seq.and_then(|s| done.entries.iter().find(|e| e.seq() == s));
            assert!(
                holder.is_some_and(
                    |e| e.role() == agr::transcript::Role::Gap && e.text() == Some("two")
                ),
                "held by {holder:?}, not by its own gap: {dropped:?}"
            );
        }
    }
}

fn running(rows: &str) -> agr::transcript::Block {
    tool(
        agr::transcript::ToolState::Running,
        &format!("Read(x)\n⎿  {rows}"),
    )
}

#[test]
fn rows_of_a_running_tool_are_not_held_by_an_answer_that_says_the_same() {
    // The answer holds the rows `one` word for word, it is another block and covers nothing: the
    // rows are held by the gap of their own note, never by the answer.
    let mut l = Ledger::new();
    let said = answer("Read(x)\n⎿  one");
    for (at, rows) in [(1000, "one"), (2000, "two")] {
        l.align(&[user("a"), said.clone(), running(rows)], at)
            .unwrap();
    }
    l.close().unwrap();
    let done = l.clone().finish_with(&|_| None, &|_| Vec::new());
    let log = l.drop_log();
    let dropped: Vec<_> = log
        .iter()
        .filter(|d| d.rule == "replaced-animation" && d.text.ends_with("one"))
        .collect();
    assert!(!dropped.is_empty(), "no drop of the rows `one`: {log:?}");
    for d in &dropped {
        assert!(!d.holds.is_empty(), "no holder named: {dropped:?}");
        for (seq, _, _) in &d.holds {
            let holder = seq.and_then(|s| done.entries.iter().find(|e| e.seq() == s));
            assert!(
                holder.is_some_and(|e| e.role() == agr::transcript::Role::Gap
                    && e.text().is_some_and(|t| t.ends_with("one"))),
                "held by {holder:?}, not by its own gap: {dropped:?}"
            );
        }
    }
}

#[test]
fn a_cut_block_a_held_text_covers_is_listed_as_cut_entry_cover() {
    // PLAN 0b-1 2.4: the cut tail `l2 l3` leaves no entry because the answer holds the text. The
    // output stays the same, the drop is listed under its own rule and reaches `rows not kept:`.
    let mut l = Ledger::new();
    l.follow(&[user("go"), answer("l1\nl2\nl3"), cut("l2\nl3")], 1000)
        .unwrap();
    assert_eq!(l.lossy_rows().get("cut-entry-cover"), Some(&2));
    let listed = l.lossy_texts();
    let cover = &listed["cut-entry-cover"];
    assert_eq!(cover.len(), 1, "{listed:?}");
    assert_eq!(
        (cover[0].text.as_str(), cover[0].held.name()),
        ("l2 l3", "none")
    );
    assert_eq!(cover[0].drops_at, vec![1000]);
    assert_eq!(shape(&l.finish()), vec!["User:go", "Assistant:l1\nl2\nl3"]);
}

#[test]
fn a_replaced_animation_drop_a_chrome_rule_settles_is_held_by_none_and_stays_listed() {
    // Pin (PLAN 0b-1 section 4): the chrome fate writes no entry, so nothing holds the drop and
    // the listing keeps it with `held: none`, the gauge never upgrades it.
    let mut l = Ledger::new();
    for (at, spin) in [(1000, "spin one"), (2000, "spin two")] {
        l.align(&[user("a"), answer("b"), unknown(spin)], at)
            .unwrap();
    }
    l.align(&[user("a"), answer("b"), user("c")], 3000).unwrap();
    let done = l.finish_with(&|t| t.starts_with("spin").then_some("spinner"), &|_| {
        Vec::new()
    });
    let listed: Vec<_> = done.unshown["replaced-animation"]
        .iter()
        .map(|u| (u.text.as_str(), u.held.name(), u.owner_seq))
        .collect();
    assert!(listed.contains(&("spin one", "none", None)), "{listed:?}");
    // The line names the fate, the gauge puts it in `chrome` by that fate alone.
    let fates: Vec<_> = done.unshown["replaced-animation"]
        .iter()
        .map(|u| (u.text.as_str(), u.fate.as_deref()))
        .collect();
    assert!(
        fates.contains(&("spin one", Some("chrome:spinner"))),
        "{fates:?}"
    );
}

#[test]
fn a_drop_of_a_block_that_retires_as_a_gap_is_held_by_that_gap() {
    // PLAN 0b-1 2.2: `b` is dropped on the scrolled-up page with its window block as owner, then
    // the settled `b` vanishes and becomes an unclassified gap. The gap keeps the block's id, so
    // it holds the drop whole and nothing is listed.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), user("c")], 1000).unwrap();
    l.align(&[answer("old"), user("a"), answer("b")], 1500)
        .unwrap();
    l.align(&[user("a"), done("Read(x)\n⎿  1 file")], 2000)
        .unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    let b = log
        .iter()
        .find(|d| d.rule == "skipped-scrolled-up" && d.text == "b")
        .expect("a drop of b");
    assert_eq!(
        b.holds.iter().map(|h| h.1.name()).collect::<Vec<_>>(),
        vec!["whole"],
        "{log:?}"
    );
}

#[test]
fn the_drop_log_keeps_the_rows_of_every_drop_for_the_gauge_recheck() {
    // PLAN 0b-1 3.4: the gauge tests a whole drop by the row-run rule, it needs the rows as drawn,
    // the collapsed text has lost them.
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), unknown("x\n  y")], 1000)
        .unwrap();
    l.align(&[user("a"), answer("b"), user("c")], 2000).unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    let d = log.iter().find(|d| d.text == "x y").expect("a drop");
    assert_eq!(d.raws, vec!["x\n  y".to_string()], "{log:?}");
}

#[test]
fn rows_a_partly_try_took_are_free_again_when_the_drop_ends_whole() {
    // Shape of review-drop-fix. The `rowA` version is tried on the call's entry first and takes
    // its row `Grep foo` as partly, then its own note gap holds it whole. The row is free again:
    // the scrolled-up redraw of `rowZ` (no note) is held whole by the call's entry.
    let run = |rows: &str| {
        tool(
            agr::transcript::ToolState::Running,
            &format!("Grep foo\n⎿  {rows}"),
        )
    };
    let mut l = Ledger::new();
    l.align(&[user("a"), answer("b"), run("rowA")], 1000)
        .unwrap();
    l.align(&[user("a"), answer("b"), run("rowZ")], 2000)
        .unwrap();
    l.align(&[answer("old"), user("a"), answer("b"), run("rowZ")], 3000)
        .unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    let z = log
        .iter()
        .find(|d| d.rule == "skipped-scrolled-up" && d.text.ends_with("rowZ"))
        .expect("the scrolled-up drop of rowZ");
    assert_eq!(
        z.holds.iter().map(|h| h.1.name()).collect::<Vec<_>>(),
        vec!["whole"],
        "{log:?}"
    );
}

/// A redraw burst brings the answer back (restore_ghosts): its gap goes, and the history ends
/// with `question` and `Ran 3`, committed and still in the window.
fn restored() -> Ledger {
    let base = vec![
        user("question"),
        done("Ran 3 shell commands"),
        answer("Checking the first part before I answer."),
        tool(
            agr::transcript::ToolState::Running,
            "Running 1 shell command…",
        ),
    ];
    let mut hidden = base.clone();
    hidden[2] = unknown("/menu entry");
    let mut l = Ledger::new();
    l.trigger_redraw();
    l.align(&base, 1000).unwrap();
    l.align(&hidden, 2000).unwrap();
    l.align(&base, 3000).unwrap();
    l.end_burst(3500);
    l
}

#[test]
fn a_page_above_the_window_top_is_no_history_when_the_items_there_are_window_blocks() {
    // The page shows the whole window with `Ran 3` once more above it. The items before the window
    // top are window blocks, not history the window let go: the page is not a plain redraw of the
    // history, its extra block is dropped and listed.
    let mut l = restored();
    l.align(
        &[
            done("Ran 3 shell commands"),
            user("question"),
            done("Ran 3 shell commands"),
            answer("Checking the first part before I answer."),
            tool(
                agr::transcript::ToolState::Running,
                "Running 1 shell command…",
            ),
        ],
        4000,
    )
    .unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    assert!(
        log.iter()
            .any(|d| d.text == "Ran 3 shell commands"
                && d.holds.iter().any(|h| h.1.name() != "whole")),
        "{log:?}"
    );
}

#[test]
fn a_redraw_above_the_window_never_owns_a_block_that_is_still_in_the_window() {
    // The scrolled-up page draws `Ran 3` once more above the run. The item one place before the
    // window top is a window block, not history, so that redraw has no owner and stays listed.
    let mut l = restored();
    l.align(
        &[
            done("Ran 3 shell commands"),
            user("question"),
            done("Ran 3 shell commands"),
            answer("Checking the first part before I answer."),
        ],
        4000,
    )
    .unwrap();
    l.close().unwrap();
    let log = l.drop_log();
    let ran = log
        .iter()
        .find(|d| d.rule == "skipped-scrolled-up" && d.text == "Ran 3 shell commands")
        .expect("the scrolled-up drops of Ran 3");
    assert!(ran.holds.iter().any(|h| h.1.name() == "none"), "{log:?}");
}

/// The same shapes through the whole converter, on made-up casts (PLAN R.3 0b-1 (i), (x)).
mod through_convert {
    use crate::helpers::claude_cast::*;
    use agr::transcript::{convert_report, Converted};
    use tempfile::TempDir;

    const COLS: usize = 40;
    const ROWS: usize = 12;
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

    fn running(rows: &str) -> String {
        format!("{GREY}⏺{RESET} Read(x)\r\n  ⎿  {rows}\r\n")
    }

    fn listed(done: &Converted, rule: &str, ends: &str) -> Vec<(u64, &'static str)> {
        done.report
            .unshown_texts
            .get(rule)
            .into_iter()
            .flatten()
            .filter(|u| u.text.ends_with(ends))
            .map(|u| (u.times, u.held.name()))
            .collect()
    }

    fn page(tail: String) -> Vec<String> {
        vec![user("hello"), answer("Hi there."), tail]
    }

    fn scrolled_held(pages: &[Vec<String>], text: &str) -> Vec<&'static str> {
        let done = converted(pages);
        done.report
            .drop_log
            .iter()
            .filter(|d| d.rule.starts_with("skipped-") && d.text.ends_with(text))
            .flat_map(|d| d.holds.iter().map(|h| h.1.name()))
            .collect()
    }

    #[test]
    fn a_redraw_above_the_window_at_one_proven_offset_is_held_by_its_history_item() {
        // `one` scrolled off the top and is history, the user scrolls up: the page's run `first
        // answer, two` is the window top at one offset, so `one` lies on the item right before the
        // window and is held whole by it.
        let pages = vec![
            vec![user("one"), answer("first answer"), user("two")],
            vec![answer("first answer"), user("two"), answer("second answer")],
            vec![user("one"), answer("first answer"), user("two")],
            vec![answer("first answer"), user("two"), answer("second answer")],
        ];
        let held = scrolled_held(&pages, "one");
        assert!(!held.is_empty(), "no scrolled-up drop of `one`");
        assert!(held.iter().all(|h| *h == "whole"), "{held:?}");
    }

    #[test]
    fn a_redraw_above_a_tied_run_stays_listed() {
        // The run `ok` stands twice in the window: no single offset is proven, `one` has no
        // owner and stays listed.
        let pages = vec![
            vec![user("one"), answer("ok"), user("x")],
            vec![answer("ok"), user("x"), answer("ok")],
            vec![user("one"), answer("ok")],
            vec![answer("ok"), user("x"), answer("ok")],
        ];
        let held = scrolled_held(&pages, "one");
        assert!(!held.is_empty(), "no scrolled-up drop of `one`");
        assert!(held.iter().all(|h| *h == "none"), "{held:?}");
    }

    #[test]
    fn a_redraw_above_the_window_across_a_cut_gap_stays_listed() {
        // The running call scrolled off the top unfinished: a cut gap follows it in the history.
        // The redraw of the call right above the window top lies on that gap, no block of the
        // history is at its place, so it has no owner and stays listed.
        let pages = vec![
            vec![
                user("zero"),
                running("tee"),
                answer("first answer"),
                user("two"),
            ],
            vec![answer("first answer"), user("two"), answer("second answer")],
            vec![running("tee"), answer("first answer"), user("two")],
            vec![answer("first answer"), user("two"), answer("second answer")],
        ];
        let held = scrolled_held(&pages, "tee");
        assert!(!held.is_empty(), "no scrolled-up drop of the call");
        assert!(held.iter().all(|h| *h == "none"), "{held:?}");
    }

    /// The drops of the replaced rows that end with `ends`, each with the entry that holds it.
    fn held_by(done: &Converted, ends: &str) -> Vec<(Option<u64>, bool)> {
        done.report
            .drop_log
            .iter()
            .filter(|d| d.rule == "replaced-animation" && d.text.ends_with(ends))
            .flat_map(|d| d.holds.iter().map(|h| h.0))
            .map(|seq| {
                let entry = seq.and_then(|s| done.entries.iter().find(|e| e.seq() == s));
                let own = entry.is_some_and(|e| {
                    e.role() == agr::transcript::Role::Gap
                        && e.text().is_some_and(|t| t.ends_with(ends))
                });
                (seq, own)
            })
            .collect()
    }

    #[test]
    fn t_u_t_by_one_running_tool_keeps_the_first_run_of_t_in_a_gap_and_lists_the_second() {
        // Blocker (u): the two runs of `tee` are two drops, never one merged row that counts the
        // text once. The first is held whole by the gap of its note, the second finds that gap's
        // row taken and stays listed, held only partly by the finished call.
        let mut pages: Vec<_> = ["tee", "you", "tee", "vee"]
            .iter()
            .map(|r| page(running(r)))
            .collect();
        pages.push(page(tool("Read(x)", "Read 1 file")));
        let done = converted(&pages);
        let tee = held_by(&done, "tee");
        assert_eq!(tee.len(), 2, "{tee:?}");
        assert_eq!(tee.iter().filter(|(_, own)| *own).count(), 1, "{tee:?}");
        let listed = listed(&done, "replaced-animation", "tee");
        assert_eq!(listed.len(), 1, "{:?}", done.report.unshown_texts);
        assert!(listed.iter().all(|(times, _)| *times == 1), "{listed:?}");
    }

    #[test]
    fn a_holder_row_serves_one_drop_only_the_others_keep_a_gap_of_their_own() {
        // Blocker (t): the finished call holds the first row `Read(x)` once, no version holds all
        // its rows there, so every version is a gap with its text and holds itself.
        let mut pages: Vec<_> = ["tee", "you", "vee"]
            .iter()
            .map(|r| page(running(r)))
            .collect();
        pages.push(page(tool("Read(x)", "Read 1 file")));
        let done = converted(&pages);
        for t in ["tee", "you", "vee"] {
            let held = held_by(&done, t);
            assert_eq!(held.len(), 1, "{t}: {held:?}");
            assert!(held.iter().all(|(_, own)| *own), "{t}: {held:?}");
        }
    }
}

#[test]
fn an_answer_only_an_ambiguous_page_drew_is_listed_though_a_longer_prompt_holds_its_text() {
    let mut l = aligned(&[
        vec![
            user("x"),
            answer("y"),
            user("q"),
            user("x"),
            answer("y"),
            user("the pump is ok now"),
        ],
        vec![user("x"), answer("pump is ok"), user("new")],
        vec![user("x"), answer("y"), user("new"), answer("done")],
    ]);
    l.close().unwrap();
    let rows = l.drop_log();
    let dropped: Vec<_> = rows.iter().filter(|d| d.text == "pump is ok").collect();
    assert!(!dropped.is_empty(), "no drop of the answer: {rows:?}");
    assert!(dropped.iter().all(|d| d.unshown), "{dropped:?}");
}

#[test]
fn an_answer_only_an_ambiguous_page_drew_is_listed_though_another_answer_has_the_same_text() {
    let mut l = aligned(&[
        vec![
            user("x"),
            answer("y"),
            user("q"),
            user("x"),
            answer("y"),
            answer("pump is ok"),
        ],
        vec![user("x"), answer("pump is ok"), user("new")],
        vec![user("x"), answer("y"), user("new"), answer("done")],
    ]);
    l.close().unwrap();
    let rows = l.drop_log();
    let dropped: Vec<_> = rows.iter().filter(|d| d.text == "pump is ok").collect();
    assert!(!dropped.is_empty(), "no drop of the answer: {rows:?}");
    assert!(dropped.iter().all(|d| d.unshown), "{dropped:?}");
}
