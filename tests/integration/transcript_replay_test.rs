//! Integration tests for `convert`: inline sessions, resume, errors and the accounting.

use crate::helpers::claude_cast::*;
use agr::transcript::{convert, convert_report, Entry, Role};
use tempfile::TempDir;

/// `role:text@ms`, with `*` after the role on redrawn turns.
pub fn shape(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| {
            let flag = if e.is_redrawn() { "*" } else { "" };
            let text = e.text().unwrap_or("");
            format!("{:?}{flag}:{text}@{}", e.role(), e.time_ms())
        })
        .collect()
}

fn session() -> Cast {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("hello"));
    cast.out(1.0, answer("Hi there."));
    cast.out(1.0, tool("Read(a)", "Read 1 file"));
    cast.out(1.0, answer("Done."));
    cast.out(1.0, user("bye"));
    cast.out(1.0, footer(40));
    cast
}

#[test]
fn inline_session_gives_turns() {
    let dir = TempDir::new().unwrap();
    let path = session().write(dir.path(), "inline.cast");
    let entries = convert(&path).unwrap();
    assert_eq!(
        shape(&entries),
        vec![
            "User:hello@1000",
            "Assistant:Hi there.@2000",
            "Tool:Read(a)\n⎿  Read 1 file@3000",
            "Assistant:Done.@4000",
            "User:bye@5000",
        ]
    );
}

#[test]
fn gz_and_plain_give_same_entries() {
    let dir = TempDir::new().unwrap();
    let plain = convert(&session().write(dir.path(), "a.cast")).unwrap();
    let gz = convert(&session().write(dir.path(), "a.cast.gz")).unwrap();
    assert_eq!(shape(&plain), shape(&gz));
}

#[test]
fn inline_reprint_after_3j_no_repeats() {
    let mut cast = Cast::new(40, 6);
    let history = |cast: &mut Cast, t: f64| {
        for (i, text) in ["a", "b", "c", "d", "e", "f", "g"].iter().enumerate() {
            let row = if i % 2 == 0 { user(text) } else { answer(text) };
            cast.out(t, row);
        }
    };
    history(&mut cast, 1.0);
    cast.out(3.0, "\x1b[3J\x1b[2J\x1b[H");
    history(&mut cast, 0.1);
    cast.out(0.1, answer("h"));
    cast.out(0.1, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "reprint.cast")).unwrap();
    let texts: Vec<&str> = entries.iter().map(|e| e.text().unwrap()).collect();
    assert_eq!(texts, vec!["a", "b", "c", "d", "e", "f", "g", "h"]);
    assert_eq!(entries[0].time_ms(), 1000);
}

#[test]
fn inline_with_editor_excursion() {
    let mut cast = Cast::new(40, 6);
    cast.out(1.0, user("one"));
    cast.out(1.0, answer("two"));
    cast.out(1.0, lines(6));
    cast.out(
        1.0,
        "\x1b[?1049h\x1b[2J\x1b[Hediting a file\r\nmore editor text",
    );
    cast.out(1.0, "\x1b[?1049l\x1b[2J\x1b[H");
    cast.out(1.0, user("three"));
    cast.out(1.0, answer("four"));
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let c = convert_report(&cast.write(dir.path(), "editor.cast")).unwrap();
    let texts: Vec<&str> = c.entries.iter().map(|e| e.text().unwrap()).collect();
    assert_eq!(texts, vec!["one", "two", "three", "four"]);
}

#[test]
fn resize_mid_session_compares_after_rewrap() {
    let mut cast = Cast::new(40, 6);
    cast.out(1.0, user("question"));
    cast.out(1.0, answer("aaa bbb ccc ddd eee fff ggg"));
    cast.out(1.0, lines(6));
    cast.resize(1.0, 24, 6);
    cast.out(0.1, "\x1b[3J\x1b[2J\x1b[H");
    cast.out(0.1, user("question"));
    cast.out(
        0.1,
        format!("{}\r\n  fff ggg\r\n", row(&answer("aaa bbb ccc ddd eee"))),
    );
    cast.out(0.1, footer(24));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "resize.cast")).unwrap();
    let texts: Vec<&str> = entries.iter().map(|e| e.text().unwrap()).collect();
    assert_eq!(texts, vec!["question", "aaa bbb ccc ddd eee fff ggg"]);
}

#[test]
fn resume_header_marks_the_opening_history_only() {
    let mut cast = Cast::new(40, 8).command("claude --resume abc");
    for (t, row) in [
        (0.1, user("old q")),
        (0.1, answer("old a")),
        (0.1, user("old q2")),
        (0.1, answer("old a2")),
    ] {
        cast.out(t, row);
    }
    // The history is drawn, the input box waits.
    cast.out(0.1, footer(40));
    cast.out(5.0, "\r\n");
    cast.out(0.1, user("new q"));
    cast.out(1.0, answer("new a"));
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "resume.cast")).unwrap();
    let turns = entries.iter().filter(|e| e.role() != Role::Gap);
    let flags: Vec<bool> = turns.map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![true, true, true, true, false, false]);
}

#[test]
fn slash_resume_marks_the_burst_inline() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("hi"));
    cast.out(1.0, answer("hello"));
    cast.out(1.0, user("/resume"));
    cast.out(0.2, user("old q"));
    cast.out(0.1, answer("old a"));
    cast.out(0.1, footer(40));
    cast.out(5.0, "\r\n");
    cast.out(0.1, user("new q"));
    cast.out(1.0, answer("new a"));
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "slash.cast")).unwrap();
    let turns = entries.iter().filter(|e| e.role() != Role::Gap);
    let flags: Vec<bool> = turns.map(Entry::is_redrawn).collect();
    assert_eq!(flags, vec![false, false, false, true, true, false, false]);
}

/// The session picker draws rows and waits for a choice before the history is drawn.
#[test]
fn the_session_picker_does_not_use_up_the_resume_burst() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("hi"));
    cast.out(1.0, answer("hello"));
    cast.out(1.0, user("/resume"));
    cast.out(0.2, "Resume session (1 of 6)\r\n");
    cast.out(0.1, "Esc to cancel\r\n");
    cast.out(3.0, user("old q"));
    cast.out(0.1, answer("old a"));
    cast.out(0.1, footer(40));
    cast.out(5.0, "\r\n");
    cast.out(0.1, user("new q"));
    cast.out(1.0, answer("new a"));
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "picker.cast")).unwrap();
    let turns: Vec<String> = entries
        .iter()
        .filter(|e| e.role() != Role::Gap)
        .map(|e| {
            format!(
                "{}{}",
                e.text().unwrap_or(""),
                if e.is_redrawn() { "*" } else { "" }
            )
        })
        .collect();
    assert_eq!(
        turns,
        vec!["hi", "hello", "/resume", "old q*", "old a*", "new q", "new a"]
    );
}

#[test]
fn a_codex_recording_is_an_error() {
    let mut cast = Cast::new(40, 8).command("codex --model x");
    cast.out(1.0, user("hi"));
    let dir = TempDir::new().unwrap();
    let path = cast.write(dir.path(), "codex.cast");
    let err = convert(&path).unwrap_err().to_string();
    let want = format!(
        "agr transcript supports Claude Code recordings only, {} recorded 'codex --model x'",
        path.display()
    );
    assert_eq!(err, want);
}

#[test]
fn a_recording_without_markers_is_an_error() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, "just some plain text\r\nand more\r\n");
    let dir = TempDir::new().unwrap();
    let path = cast.write(dir.path(), "plain.cast");
    let err = convert(&path).unwrap_err().to_string();
    assert_eq!(
        err,
        format!("no Claude Code turns found in {}", path.display())
    );
}

#[test]
fn the_report_counts_close() {
    let dir = TempDir::new().unwrap();
    let c = convert_report(&session().write(dir.path(), "r.cast")).unwrap();
    c.report.check().unwrap();
    assert_eq!(c.report.ledger.blocks_in, c.report.blocks_fed);
    assert!(c.report.rows_in_blocks > 0 && c.entries.iter().all(|e| e.role() != Role::Gap));
}

fn roles(entries: &[Entry]) -> Vec<String> {
    let text = |e: &Entry| {
        e.text()
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .to_string()
    };
    entries
        .iter()
        .filter(|e| e.role() != Role::Gap)
        .map(|e| format!("{:?}:{}", e.role(), text(e)))
        .collect()
}

/// Claude Code repaints the whole screen in place when a frame is taller than the terminal, the
/// rows above never scroll into the history.
#[test]
fn rows_erased_by_a_full_repaint_are_not_lost() {
    let mut cast = Cast::new(40, 8);
    let before = rows(&[user("go"), answer("Alpha."), tool("Read(a)", "Read 1 file")]);
    cast.out(1.0, frame(40, 8, &before));
    cast.out(
        1.0,
        frame(40, 8, &rows(&[answer("Beta."), answer("Gamma.")])),
    );
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "repaint.cast")).unwrap();
    assert_eq!(
        roles(&entries),
        vec![
            "User:go",
            "Assistant:Alpha.",
            "Tool:Read(a)",
            "Assistant:Beta.",
            "Assistant:Gamma."
        ]
    );
}

#[test]
fn rows_a_repaint_draws_again_are_not_taken_twice() {
    let mut cast = Cast::new(40, 8);
    let first = rows(&[user("go"), answer("Alpha.")]);
    cast.out(1.0, frame(40, 8, &first));
    let second = rows(&[user("go"), answer("Alpha."), answer("Beta.")]);
    cast.out(1.0, frame(40, 8, &second));
    cast.out(1.0, frame(40, 8, &second));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "again.cast")).unwrap();
    assert_eq!(
        roles(&entries),
        vec!["User:go", "Assistant:Alpha.", "Assistant:Beta."]
    );
}

#[test]
fn a_row_the_repaint_keeps_below_new_rows_is_not_taken_twice() {
    let mut cast = Cast::new(40, 10);
    let old = [
        user("go"),
        answer("Alpha."),
        tool("Write(a.md)", "Wrote 2 lines"),
        tool("Bash(ls)", "Waiting…"),
    ];
    cast.out(1.0, frame(40, 10, &rows(&old)));
    let new = [
        row("     diff tail"),
        tool("Bash(ls)", "ok"),
        answer("Beta."),
    ];
    cast.out(1.0, frame(40, 10, &rows(&new)));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "below.cast")).unwrap();
    assert_eq!(
        roles(&entries),
        vec![
            "User:go",
            "Assistant:Alpha.",
            "Tool:Write(a.md)",
            "Tool:Bash(ls)",
            "Assistant:Beta."
        ]
    );
}

#[test]
fn a_repaint_written_in_several_chunks_is_judged_once_it_is_drawn() {
    let mut cast = Cast::new(40, 10);
    let old = [user("go"), answer("Alpha."), answer("Beta.")];
    cast.out(1.0, frame(40, 10, &rows(&old)));
    let erase: String = (1..=10).map(|r| format!("\x1b[{r};1H\x1b[2K")).collect();
    let new = [answer("Alpha."), answer("Beta."), answer("Gamma.")];
    cast.split(
        1.0,
        &[&format!("\x1b[H{erase}"), &frame(40, 10, &rows(&new))],
    );
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "chunks.cast")).unwrap();
    assert_eq!(
        roles(&entries),
        vec![
            "User:go",
            "Assistant:Alpha.",
            "Assistant:Beta.",
            "Assistant:Gamma."
        ]
    );
}

#[test]
fn a_repaint_that_scrolls_the_screen_takes_only_the_rows_that_left() {
    let mut cast = Cast::new(40, 8);
    let all = [
        user("go"),
        answer("Alpha."),
        answer("Beta."),
        answer("Gamma."),
    ];
    cast.out(1.0, frame(40, 8, &rows(&all)));
    let shifted = [answer("Beta."), answer("Gamma."), answer("Delta.")];
    cast.out(1.0, frame(40, 8, &rows(&shifted)));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "shift.cast")).unwrap();
    assert_eq!(
        roles(&entries),
        vec![
            "User:go",
            "Assistant:Alpha.",
            "Assistant:Beta.",
            "Assistant:Gamma.",
            "Assistant:Delta."
        ]
    );
}

/// A row Claude Code erases in place, without it ever scrolling off, was still a turn.
#[test]
fn a_row_erased_in_place_is_not_lost() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("go"));
    cast.out(1.0, "\x1b[1A\x1b[2K\x1b[1B");
    cast.out(1.0, answer("Beta."));
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "erased.cast")).unwrap();
    assert_eq!(roles(&entries), vec!["User:go", "Assistant:Beta."]);
}

#[test]
fn a_row_overwritten_in_place_is_an_update_not_a_turn() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, tool("Bash(ls)", "Waiting…"));
    cast.out(1.0, "\x1b[1A\x1b[2K  ⎿  ok\r\n");
    cast.out(1.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "over.cast")).unwrap();
    assert_eq!(roles(&entries), vec!["Tool:Bash(ls)"]);
}

/// The submitted `/resume` row stays on screen while the picker is drawn, then the picker and the
/// row itself are erased in place and the history is drawn from there.
#[test]
fn the_resume_prompt_survives_the_picker_being_torn_down_in_place() {
    let mut cast = Cast::new(40, 12);
    cast.out(1.0, user("hi"));
    cast.out(1.0, answer("hello"));
    cast.out(1.0, user("/resume"));
    cast.out(0.5, "Resume session (1 of 6)\r\nEsc to cancel\r\n");
    cast.out(2.0, "\x1b[2K\x1b[1A\x1b[2K\x1b[1A\x1b[2K\x1b[1A\x1b[2K");
    cast.out(0.1, answer("old a"));
    cast.out(5.0, footer(40));
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "picker2.cast")).unwrap();
    let all = roles(&entries);
    assert_eq!(
        all.iter().filter(|r| *r == "User:/resume").count(),
        1,
        "{all:?}"
    );
}

fn report_of(cast: &Cast, name: &str) -> agr::transcript::Report {
    let dir = TempDir::new().unwrap();
    convert_report(&cast.write(dir.path(), name))
        .unwrap()
        .report
}

#[test]
fn a_row_erased_right_after_it_was_set_is_counted_not_kept() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, user("go"));
    cast.out(0.1, "\x1b[1A\x1b[2K\x1b[1B");
    cast.out(1.0, answer("Beta."));
    cast.out(1.0, footer(40));
    let report = report_of(&cast, "unsettled.cast");
    assert_eq!(report.erased_unsettled, 1);
    assert_eq!(report.overwritten_vanished, 0);
}

#[test]
fn a_settled_row_overwritten_with_text_that_shows_nowhere_is_counted() {
    let mut cast = Cast::new(40, 8);
    cast.out(1.0, answer("Alpha one."));
    cast.out(1.0, format!("\x1b[1A\x1b[2K{}", answer("Other words")));
    cast.out(1.0, footer(40));
    assert_eq!(report_of(&cast, "vanished.cast").overwritten_vanished, 1);
    let mut growing = Cast::new(40, 8);
    growing.out(1.0, answer("Alpha"));
    growing.out(1.0, format!("\x1b[1A\x1b[2K{}", answer("Alpha one.")));
    growing.out(1.0, footer(40));
    assert_eq!(report_of(&growing, "grew.cast").overwritten_vanished, 0);
}

/// A repaint of a frame that now fits the screen draws the top again, so everything moves down.
#[test]
fn a_repaint_that_moves_the_content_down_takes_no_row_twice() {
    let mut cast = Cast::new(40, 12);
    let old = [
        user("go"),
        answer("Alpha one."),
        answer("Beta two."),
        answer("Gamma three."),
        answer("Delta four."),
        answer("Epsilon is cut"),
        row("✽ Shimmying… (1s)"),
    ];
    cast.out(1.0, frame(40, 12, &rows(&old)));
    let new = [
        row("top row again"),
        user("go"),
        answer("Alpha one."),
        answer("Beta two."),
        answer("Gamma three."),
        answer("Delta four."),
        answer("Epsilon is cut off at the end."),
    ];
    let drawn = frame(40, 12, &rows(&new));
    let erase: String = (1..=12).map(|r| format!("\x1b[{r};1H\x1b[2K")).collect();
    cast.split(1.0, &[&format!("\x1b[H{erase}"), &drawn]);
    let dir = TempDir::new().unwrap();
    let entries = convert(&cast.write(dir.path(), "down.cast")).unwrap();
    let all = roles(&entries);
    let count = |t: &str| all.iter().filter(|r| r.as_str() == t).count();
    assert_eq!(count("User:go"), 1, "{all:?}");
    assert_eq!(count("Assistant:Alpha one."), 1, "{all:?}");
    assert_eq!(count("Assistant:Delta four."), 1, "{all:?}");
    let epsilons = all
        .iter()
        .filter(|r| r.starts_with("Assistant:Epsilon"))
        .count();
    assert_eq!(epsilons, 1, "{all:?}");
}

/// A live cast of Claude Code 2.1.322 in tmux (harness text only, the work folder renamed): at
/// 10.485 s it repaints the whole screen in place and the first banner row, which had scrolled
/// off, is drawn again, so everything moves down by one row. No row may come out twice.
#[test]
fn the_in_place_repaint_of_a_live_cast_gives_each_turn_once() {
    let path = std::path::Path::new("tests/fixtures/interrupt_inline_repaint.cast");
    let entries = convert(path).unwrap();
    let all = roles(&entries);
    let count = |text: &str| all.iter().filter(|r| r.as_str() == text).count();
    assert_eq!(
        count("User:Write 60 numbered sentences about trees, one per line."),
        1,
        "{all:?}"
    );
    assert_eq!(count("User:Say hi."), 1, "{all:?}");
}
