//! Integration tests for `--check`: every turn is matched against a Claude Code transcript.

use crate::helpers::transcript_lines::*;
use agr::transcript::claude::{check_against, CheckReport};
use agr::transcript::{Entry, PlainGap, TurnRole};
use serde_json::json;

const END_MS: i64 = START_MS + 600_000;

fn check(entries: &[Entry], lines: &[String]) -> CheckReport {
    check_against(entries, &lines.concat(), START_MS, END_MS).unwrap()
}

fn user(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::User, text)
}

fn answer(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::Assistant, text)
}

fn tool(text: &str) -> Entry {
    Entry::turn(0, 0, TurnRole::Tool, text)
}

fn redrawn(role: TurnRole, text: &str) -> Entry {
    Entry::redrawn_turn(0, 0, role, text)
}

#[test]
fn typed_prompt_matches() {
    let r = check(&[user("hello there")], &[typed("hello there", 1)]);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn sidechain_and_tag_messages_ignored() {
    let lines = [
        sidechain("hello there", 1),
        typed("<system-reminder>noise</system-reminder>", 2),
        typed("hello there", 3),
    ];
    let r = check(&[user("hello there")], &lines);
    assert!(r.ok());
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn slash_command_matches_command_name_entry() {
    let r = check(&[user("/model opus")], &[command("/model", "opus", 1)]);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn pasted_text_placeholder_matches() {
    let long = "a very long pasted text\nwith many lines";
    let r = check(&[user("[Pasted text #1 +30 lines]")], &[typed(long, 1)]);
    assert!(r.ok(), "{}", r.line());
}

#[test]
fn assistant_words_in_order_match() {
    let lines = [
        typed("hi", 1),
        assistant_text("Session works. On branch main, the tree is clean.", 2),
    ];
    let r = check(
        &[user("hi"), answer("Session works. On branch main, clean.")],
        &lines,
    );
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.answers, (1, 1));
}

#[test]
fn markdown_markup_ignored() {
    let text = "## Result\n\n| name | count |\n|------|-------|\n| `a` | **3** |\n\n- first item\n- second item";
    let lines = [typed("go", 1), assistant_text(text, 2)];
    let screen = "Result\n  name  count\n  a     3\n• first item\n• second item";
    let r = check(&[user("go"), answer(screen)], &lines);
    assert!(r.ok(), "{}", r.line());
}

#[test]
fn a_made_up_answer_is_wrong() {
    let lines = [typed("hi", 1), assistant_text("Session works.", 2)];
    let r = check(&[user("hi"), answer("Something else entirely")], &lines);
    assert!(!r.ok());
    assert_eq!(r.wrong, 1);
}

#[test]
fn tool_matches_by_position() {
    let lines = [
        typed("go", 1),
        bash("t1", "ls -la /tmp", 2),
        tool_result("t1", 3),
    ];
    let r = check(&[user("go"), tool("Bash(ls -la)\n⎿  total 0")], &lines);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.tools, (1, 1));
}

#[test]
fn more_tool_turns_than_tool_use_is_wrong() {
    let lines = [typed("go", 1), bash("t1", "ls", 2), tool_result("t1", 3)];
    let r = check(
        &[user("go"), tool("Bash(ls)\n⎿  a"), tool("Bash(ls)\n⎿  a")],
        &lines,
    );
    assert!(!r.ok());
    assert!(r.wrong + r.duplicates >= 1);
}

#[test]
fn order_going_back_is_wrong() {
    let lines = [typed("first", 1), typed("second", 2)];
    let r = check(&[user("second"), user("first")], &lines);
    assert!(!r.ok());
    assert_eq!(r.wrong, 1);
}

#[test]
fn report_line_format() {
    let lines = [
        typed("hi", 1),
        assistant_text("Hello.", 2),
        bash("t1", "ls", 3),
        tool_result("t1", 4),
    ];
    let entries = [
        user("hi"),
        answer("Hello."),
        tool("Bash(ls)\n⎿  a (ctrl+o to expand)"),
        Entry::gap(0, 0, PlainGap::Collapsed),
    ];
    let r = check(&entries, &lines);
    assert_eq!(
        r.line(),
        "check: prompts 1/1 answers 1/1 tools 1/1 wrong 0 duplicates 0 stale-running 0 gaps collapsed=1 cut=0 unseen=0 unclassified=0 redrawn=0 redrawn-turns 0 wrong-flags 0 missing-flags 0 missing 0 after-recording-unproven 0 stale-running-unproven 0 held-after-file-end 0 end-contradiction 0 erased-unsettled 0 overwritten-vanished 0 unverified 0 earlier-version-gaps 0 scrollback-redraw 0 queued-preview-gaps 0 queued-preview-found 0 pre-start-unproven 0 answers-from-thinking 0 gap-copies-no-turn 0 continued-repeat 0"
    );
}

#[test]
fn redrawn_turns_match_like_others() {
    let lines = [
        typed("old question", -3600),
        assistant_text("old answer", -3599),
        typed("new question", 5),
    ];
    let entries = [
        redrawn(TurnRole::User, "old question"),
        redrawn(TurnRole::Assistant, "old answer"),
        user("new question"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.redrawn_matched, 2);
}

#[test]
fn flag_on_new_entry_is_wrong_flag() {
    let r = check(
        &[redrawn(TurnRole::User, "typed now")],
        &[typed("typed now", 5)],
    );
    assert!(!r.ok());
    assert_eq!(r.wrong_flags, 1);
}

#[test]
fn an_old_and_a_new_window_for_a_group_row_is_reported_as_a_flag_problem() {
    // The resume draws the old prompt again. One shell call from before the recording and one
    // new call are both free for a single group row. Only the age of the call tells which one the
    // row is, so the check does not pick by the flag and does not pass it: it reports the flag.
    let lines = [
        typed("old prompt", -30),
        bash("b0", "make old", -20),
        tool_result("b0", -19),
        bash("b1", "make new", 5),
        tool_result("b1", 6),
    ];
    let new_row = [
        redrawn(TurnRole::User, "old prompt"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&new_row, &lines);
    assert_eq!((r.wrong_flags, r.missing_flags), (0, 1), "{:?}", r.problems);
    let old_row = [
        redrawn(TurnRole::User, "old prompt"),
        redrawn(TurnRole::Tool, "Ran 1 shell command"),
    ];
    let r = check(&old_row, &lines);
    assert_eq!((r.wrong_flags, r.missing_flags), (1, 0), "{:?}", r.problems);
}

#[test]
fn an_other_age_window_that_a_later_row_was_planned_on_but_did_not_take_is_still_a_doubt() {
    // Two old calls and a new one. The redrawn row takes the first old call. The new row is
    // planned on the new call but takes the first free window after the cursor, which is the
    // second old call (reported as its own missing flag). The new call stays free, so the age
    // is still the only evidence for the redrawn row: a wrong flag, whatever the plan said.
    let lines = [
        typed("old prompt", -30),
        bash("b0", "make old one", -20),
        tool_result("b0", -19),
        bash("b1", "make old two", -18),
        tool_result("b1", -17),
        bash("b2", "make new", 5),
        tool_result("b2", 6),
    ];
    let rows = [
        redrawn(TurnRole::User, "old prompt"),
        redrawn(TurnRole::Tool, "Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&rows, &lines);
    assert_eq!(r.wrong_flags, 1, "{:?}", r.problems);
}

#[test]
fn a_redrawn_group_row_pairs_with_the_old_call_and_a_new_row_with_the_new_one() {
    let lines = [
        typed("old prompt", -30),
        bash("b0", "make old", -20),
        tool_result("b0", -19),
        bash("b1", "make new", 5),
        tool_result("b1", 6),
    ];
    let rows = [
        redrawn(TurnRole::User, "old prompt"),
        redrawn(TurnRole::Tool, "Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&rows, &lines);
    assert!(r.ok(), "{:?}", r.problems);
    assert_eq!((r.wrong_flags, r.missing_flags), (0, 0));
    assert_eq!(r.redrawn_matched, 2);
}

#[test]
fn missing_flag_on_old_entry_exits_1() {
    let r = check(&[user("old question")], &[typed("old question", -3600)]);
    assert!(!r.ok());
    assert_eq!(r.missing_flags, 1);
}

#[test]
fn report_counts_flags() {
    let lines = [typed("old", -100), typed("new", 5), typed("older", -50)];
    let entries = [
        redrawn(TurnRole::User, "old"),
        redrawn(TurnRole::User, "new"),
        user("older"),
    ];
    let r = check(&entries, &lines);
    assert_eq!(
        (r.redrawn_matched, r.wrong_flags, r.missing_flags),
        (2, 1, 1)
    );
    assert!(r
        .line()
        .contains("redrawn-turns 2 wrong-flags 1 missing-flags 1"));
}

#[test]
fn slash_resume_matches_before_redrawn() {
    let lines = [typed("old question", -3600), typed("new", 5)];
    let ok = check(
        &[
            user("/resume"),
            redrawn(TurnRole::User, "old question"),
            user("new"),
        ],
        &lines,
    );
    assert!(ok.ok(), "{}", ok.line());
    let wrong = check(&[user("/resume"), user("new")], &[typed("new", 5)]);
    assert!(!wrong.ok());
}

#[test]
fn tool_pairs_by_name_and_visible_args() {
    let lines = [
        typed("go", 1),
        bash("t1", "cargo test --lib", 2),
        tool_result("t1", 3),
        bash("t2", "cargo build", 4),
        tool_result("t2", 5),
    ];
    let entries = [
        user("go"),
        tool("Bash(cargo test…)\n⎿  ok"),
        tool("Bash(cargo build)\n⎿  ok"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.tools, (2, 2));
    let swapped = check(
        &[
            user("go"),
            tool("Bash(cargo build)\n⎿  ok"),
            tool("Bash(cargo test…)\n⎿  ok"),
        ],
        &lines,
    );
    assert!(!swapped.ok());
}

#[test]
fn duplicate_tool_turn_is_wrong() {
    let lines = [typed("go", 1), bash("t1", "ls", 2), tool_result("t1", 3)];
    let running = tool("Bash(ls)").running();
    let gap = Entry::unclassified(0, 0, "Bash(ls)\n⎿  a");
    let r = check(&[user("go"), running, gap], &lines);
    assert!(!r.ok());
    assert_eq!(r.duplicates, 1);
}

#[test]
fn duplicate_assistant_or_user_is_wrong() {
    let lines = [typed("hi", 1), assistant_text("Hello there friend.", 2)];
    let twice_user = check(&[user("hi"), user("hi")], &lines);
    assert!(
        !twice_user.ok() && twice_user.duplicates == 1,
        "{}",
        twice_user.line()
    );
    let twice_answer = check(
        &[
            user("hi"),
            answer("Hello there friend."),
            answer("Hello there"),
        ],
        &lines,
    );
    assert!(
        !twice_answer.ok() && twice_answer.duplicates == 1,
        "{}",
        twice_answer.line()
    );
}

#[test]
fn duplicate_gaps_alone_pass() {
    let lines = [
        typed("go", 1),
        bash("t1", "ls", 2),
        tool_result("t1", 3),
        bash("t2", "ls", 2),
        tool_result("t2", 3),
    ];
    let gaps = [
        Entry::unclassified(0, 0, "Bash(ls)"),
        Entry::unclassified(0, 0, "Bash(ls)"),
        Entry::unclassified(0, 0, "Bash(ls)\n⎿  a"),
    ];
    let mut entries = vec![user("go")];
    entries.extend(gaps);
    let r = check(&entries, &lines);
    // Three gaps hold one call between them, the other call is drawn nowhere.
    assert_eq!((r.wrong, r.duplicates), (0, 0), "{}", r.line());
    assert!(r.line().contains("unclassified=3"));
}

#[test]
fn running_tool_with_result_is_wrong() {
    let with_result = [typed("go", 1), bash("t1", "ls", 2), tool_result("t1", 3)];
    let r = check(&[user("go"), tool("Bash(ls)").running()], &with_result);
    assert!(!r.ok());
    assert_eq!(r.stale_running, 1);
    let no_result = [typed("go", 1), bash("t1", "ls", 2)];
    assert!(check(&[user("go"), tool("Bash(ls)").running()], &no_result).ok());
}

#[test]
fn report_counts_duplicates_and_stale_running() {
    let lines = [typed("go", 1), bash("t1", "ls", 2), tool_result("t1", 3)];
    let r = check(
        &[user("go"), user("go"), tool("Bash(ls)").running()],
        &lines,
    );
    assert_eq!((r.duplicates, r.stale_running), (1, 1));
    assert!(r.line().contains("duplicates 1 stale-running 1"));
}

#[test]
fn mcp_row_pairs_by_server_and_args() {
    let resize = tool_use(
        "t1",
        "mcp__toolhubbed__browser_resize",
        json!({"width": 1440, "height": 900}),
        2,
    );
    let hubix = tool_use(
        "t2",
        "mcp__claude_ai_Hubix__hubix_search",
        json!({"query": "release notes"}),
        4,
    );
    let lines = [
        typed("go", 1),
        resize,
        tool_result("t1", 3),
        hubix,
        tool_result("t2", 5),
    ];
    let entries = [
        user("go"),
        tool("toolhubbed - Resize browser window (MCP)(width: 1440, height: 900)\n⎿  ok"),
        tool("Hubix - Search messages (MCP)(query: release notes)\n⎿  ok"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.tools, (2, 2));
    let wrong_args = check(
        &[user("go"), tool("toolhubbed - Resize (MCP)(width: 800)")],
        &lines,
    );
    assert!(!wrong_args.ok());
}

#[test]
fn group_row_pairs_with_run_counts() {
    let mut lines = vec![typed("go", 1)];
    for i in 0..6 {
        lines.push(tool_use(
            &format!("s{i}"),
            "mcp__claude_ai_Hubix__hubix_search",
            json!({"query": i}),
            2 + i,
        ));
    }
    lines.push(bash("b1", "make build", 10));
    lines.push(assistant_text("Done.", 11));
    let ok = check(
        &[
            user("go"),
            tool("Called Hubix 6 times, ran 1 shell command"),
            answer("Done."),
        ],
        &lines,
    );
    assert!(ok.ok(), "{}", ok.line());
    assert_eq!(ok.tools, (7, 7));
    let wrong = check(
        &[
            user("go"),
            tool("Called Hubix 7 times, ran 1 shell command"),
            answer("Done."),
        ],
        &lines,
    );
    assert!(!wrong.ok());
}

#[test]
fn problems_name_each_wrong_turn() {
    let lines = [typed("first", 1), typed("second", 2)];
    let r = check(
        &[user("second"), user("first"), user("never typed")],
        &lines,
    );
    assert_eq!(r.wrong, 2);
    // The misplaced "first" is in no turn, so it is missing as well.
    assert_eq!(r.problems.len(), 3);
    assert!(r.problems[0].contains("order") && r.problems[0].contains("first"));
    assert!(r.problems[1].contains("no match") && r.problems[1].contains("never typed"));
    assert!(r.problems[2].starts_with("missing:") && r.problems[2].contains("first"));
}

#[test]
fn a_message_typed_while_the_agent_worked_matches() {
    let lines = [
        typed("go", 1),
        queued("retry now", 2),
        assistant_text("done", 3),
    ];
    let r = check(&[user("go"), user("retry now"), answer("done")], &lines);
    assert!(r.ok(), "{}", r.line());
    assert_eq!(r.prompts, (2, 2));
}

#[test]
fn a_queued_message_that_was_never_typed_is_still_wrong() {
    let lines = [typed("go", 1), queued("retry now", 2)];
    let r = check(&[user("go"), user("something else")], &lines);
    assert_eq!(r.wrong, 1, "{}", r.line());
}

#[test]
fn a_queued_notification_is_not_a_typed_message() {
    let lines = [
        typed("go", 1),
        queued("<task-notification>x</task-notification>", 2),
    ];
    let r = check(&[user("go")], &lines);
    assert_eq!(r.prompts, (1, 1), "{}", r.line());
}

const TABLE_PART: &str =
    "Result:\n\n| Item | Note |\n|---|---|\n| one typed turn | a short remark here |\n\nThe end.";

#[test]
fn table_cells_wrapped_on_screen_still_match() {
    let screen = "Result:\n┌──────────┬───────────┐\n│ Item     │ Note      │\n├──────────┼───────────┤\n│ one      │ a short   │\n│ typed    │ remark    │\n│ turn     │ here      │\n└──────────┴───────────┘\nThe end.";
    let r = check(
        &[user("go"), answer(screen)],
        &[typed("go", 1), assistant_text(TABLE_PART, 2)],
    );
    assert!(r.ok(), "{}", r.line());
}

#[test]
fn a_made_up_table_word_is_still_wrong() {
    let screen = "Result:\n┌──────────┬───────────┐\n│ one      │ a short   │\n│ typed    │ invented  │\n└──────────┴───────────┘\nThe end.";
    let r = check(
        &[user("go"), answer(screen)],
        &[typed("go", 1), assistant_text(TABLE_PART, 2)],
    );
    assert_eq!(r.wrong, 1, "{}", r.line());
}

#[test]
fn table_words_before_the_text_that_precedes_them_are_wrong() {
    let screen = "The end.\n│ one typed turn │ a short remark here │";
    let r = check(
        &[user("go"), answer(screen)],
        &[typed("go", 1), assistant_text(TABLE_PART, 2)],
    );
    assert_eq!(r.wrong, 1, "{}", r.line());
}

#[test]
fn a_task_notification_row_matches_its_summary() {
    let lines = [
        typed("go", 1),
        notification("Background command \"Build it\" completed (exit code 0)", 2),
        notification("Agent \"Review it\" finished", 3),
    ];
    let entries = [
        user("go"),
        tool("Background command \"Build it\"\ncompleted (exit code 0)"),
        tool("Agent \"Review it\" finished · 3m 15s"),
    ];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(r.prompts, (1, 1), "a notification is not a prompt");
}

#[test]
fn a_notification_the_transcript_never_had_is_wrong() {
    let lines = [typed("go", 1)];
    let entries = [user("go"), tool("Agent \"Review it\" finished · 3m 15s")];
    assert_eq!(check(&entries, &lines).wrong, 1);
    let lines = [typed("go", 1), notification("Agent \"Other\" finished", 2)];
    assert_eq!(check(&entries, &lines).wrong, 1);
}

#[test]
fn a_tool_path_the_screen_abbreviates_matches_the_full_path() {
    let path = "/Users/me/.claude/projects/-Users-me-git-x/memory/note.md";
    let lines = [
        typed("go", 1),
        tool_use("w1", "Write", json!({"file_path": path, "content": "x"}), 2),
        tool_result("w1", 3),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("Write(~/.claude/projects/-Users-me…/memory/note.md)").ok());
    assert!(shown("Write(~/.claude/projects/-Users-me-git-x/memory/note.md)").ok());
    assert_eq!(
        shown("Write(~/.claude/projects/-Users-me…/memory/other.md)").wrong,
        1
    );
    assert_eq!(shown("Write(~/.claude/work/…/memory/note.md)").wrong, 1);
}

#[test]
fn a_task_notification_that_arrived_while_the_agent_worked_matches() {
    let note = "<task-notification>\n<summary>Agent \"Review it\" finished</summary>\n</task-notification>";
    let lines = [typed("go", 1), queued(note, 2)];
    let entries = [user("go"), tool("Agent \"Review it\" finished · 3m 15s")];
    let r = check(&entries, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(r.prompts, (1, 1));
}

#[test]
fn a_table_drawn_as_records_matches_the_markdown_table() {
    let part = "Intro text.\n\n| Months | Count |\n|---|---|\n| first | 150 |\n| second | 61 |\n\nEnd here.";
    let lines = [typed("go", 1), assistant_text(part, 2)];
    let rule = "────────────────────";
    let screen = format!(
        "Intro text.\n\nMonths: first\nCount: 150\n{rule}\nMonths: second\nCount: 61\n\nEnd here."
    );
    let r = check(&[user("go"), answer(&screen)], &lines);
    assert!(r.ok(), "{}", r.line());
    let made_up = screen.replace("second", "third");
    assert_eq!(check(&[user("go"), answer(&made_up)], &lines).wrong, 1);
    let prose = format!("Intro text.\n\nMonths first Count 150 invented\n{rule}\n\nEnd here.");
    assert_eq!(check(&[user("go"), answer(&prose)], &lines).wrong, 1);
}

#[test]
fn a_typed_message_with_a_result_row_shows_only_what_comes_before_it() {
    let typed_text = "pasted from my terminal\n\n  Counting resets\n  ⎿  $ grep it\nand more";
    let lines = [typed(typed_text, 1)];
    let shown = |text: &str| check(&[user(text)], &lines);
    assert!(shown("pasted from my terminal\n\n  Counting resets").ok());
    assert_eq!(shown("pasted from my terminal").wrong, 1);
    assert_eq!(
        shown("pasted from my terminal\n\n  Counting resets\nmore").wrong,
        1
    );
}

fn stop_lines() -> Vec<String> {
    vec![
        typed("go", 1),
        bash("b1", "cat > x.mjs <<'EOF' && node x.mjs", 2),
        background_result("b1", "bk1", 3),
        tool_use("s1", "TaskStop", json!({"task_id": "bk1"}), 4),
        tool_result("s1", 5),
    ]
}

#[test]
fn stop_task_shows_the_command_of_the_task_it_stops() {
    let shown = |body: &str| {
        let stop = tool(&format!("Stop Task\n⎿  {body} · stopped"));
        let start = tool("Bash(cat > x.mjs <<'EOF' && node x.mjs)\n⎿  Running in the background");
        check(&[user("go"), start, stop], &stop_lines())
    };
    let r = shown("cat > x.mjs <<'EOF' &&\n   node x.mjs");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("cat > x.mjs <<'EOF' &&…").wrong, 0);
    assert_eq!(shown("rm -rf something else").wrong, 1);
}

#[test]
fn a_made_up_message_sharing_the_shown_prefix_is_wrong() {
    let typed_text = "pasted from my terminal\n  ⎿  $ grep it\nand more";
    let lines = [typed(typed_text, 1)];
    let shown = |text: &str| check(&[user(text)], &lines);
    assert!(shown("pasted from my terminal").ok());
    assert_eq!(shown("pasted from my terminal and invented words").wrong, 1);
    assert_eq!(shown("pasted from my terminal\nsomething else").wrong, 1);
}

#[test]
fn a_record_table_cell_wrapped_over_a_blank_row_still_matches() {
    let part = "Intro.\n\n| Option | What it does |\n|---|---|\n| first | puts its hubs files there, where you see them |\n| second | other |\n\nEnd.";
    let rule = "────────────────────";
    let screen = format!("Intro.\n\nOption: first\nWhat it does: puts\n\n  its hubs files there, where you see them\n{rule}\nOption: second\nWhat it does: other\n\nEnd.");
    let r = check(
        &[user("go"), answer(&screen)],
        &[typed("go", 1), assistant_text(part, 2)],
    );
    assert!(r.ok(), "{}", r.line());
}

#[test]
fn a_tool_row_labelled_by_its_description_pairs_with_that_call() {
    let lines = [
        typed("go", 1),
        tool_use(
            "d1",
            "Bash",
            json!({"command": "cargo test --lib", "description": "Running full checks"}),
            2,
        ),
        tool_result("d1", 3),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("Running full checks · 6s\n⎿  $ cargo test --lib").ok());
    assert!(shown("Running full checks · 1m 56s\n⎿  $ cargo test…").ok());
    assert!(shown("Running full checks").ok());
    // The label of a row that shows its command is not the description, 351 of 365 rows on the
    // archive differ, so the command decides. A label alone has nothing else to be paired by.
    assert!(shown("Running other checks · 6s\n⎿  $ cargo test --lib").ok());
    assert_eq!(shown("Running other checks").wrong, 1);
    assert_eq!(shown("Running full checks · 6s\n⎿  $ rm -rf /").wrong, 1);
}

#[test]
fn one_bad_match_is_one_wrong_turn() {
    let lines = [
        typed("alpha one", 1),
        typed("beta two", 2),
        typed("gamma three", 3),
        typed("delta four", 4),
        typed("ok", 5),
    ];
    let entries = [
        user("alpha one"),
        user("ok"),
        user("beta two"),
        user("gamma three"),
        user("delta four"),
    ];
    let r = check(&entries, &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
    assert!(r.problems[0].contains("ok"), "{:?}", r.problems);
}

#[test]
fn an_agent_row_pairs_by_subagent_type_and_description() {
    let lines = [
        typed("go", 1),
        tool_use(
            "a1",
            "Agent",
            json!({"description": "Hubs pane layout refresh", "subagent_type": "architect", "prompt": "do it"}),
            2,
        ),
        tool_result("a1", 3),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("architect(Hubs pane layout refresh)\n⎿  Backgrounded agent (↓ to manage)").ok());
    assert_eq!(
        shown("architect(Something made up)\n⎿  Backgrounded agent").wrong,
        1
    );
    assert_eq!(
        shown("reviewer(Hubs pane layout refresh)\n⎿  Done").wrong,
        1
    );
}

#[test]
fn backticks_of_a_typed_message_are_drawn_as_code_not_as_characters() {
    let lines = [typed("Run `ls /tmp` and `ls /` now", 1)];
    assert!(check(&[user("Run ls /tmp and ls / now")], &lines).ok());
    assert_eq!(check(&[user("Run ls /var and ls / now")], &lines).wrong, 1);
}

#[test]
fn a_group_row_with_one_call_and_the_expand_hint_pairs_with_the_mcp_run() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__harness__echo", json!({"text": "hi"}), 2),
        tool_result("m1", 3),
    ];
    let r = check(
        &[user("go"), tool("Called harness (ctrl+o to expand)")],
        &lines,
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let other = check(
        &[user("go"), tool("Called other (ctrl+o to expand)")],
        &lines,
    );
    assert_eq!(other.wrong, 1);
}

#[test]
fn a_tool_call_written_twice_in_the_transcript_is_one_call() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__harness__echo", json!({"text": "hi"}), 2),
        tool_use("m1", "mcp__harness__echo", json!({"text": "hi"}), 2),
        tool_result("m1", 3),
    ];
    let r = check(
        &[user("go"), tool("Called harness (ctrl+o to expand)")],
        &lines,
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(r.tools, (1, 1), "the call is counted once");
}

#[test]
fn a_tool_search_before_the_calls_is_not_drawn_in_the_group() {
    let lines = [
        typed("go", 1),
        tool_use(
            "s1",
            "ToolSearch",
            json!({"query": "select:mcp__harness__echo"}),
            2,
        ),
        tool_result("s1", 3),
        tool_use("m1", "mcp__harness__echo", json!({"text": "hi"}), 4),
        tool_result("m1", 5),
    ];
    let r = check(
        &[user("go"), tool("Called harness (ctrl+o to expand)")],
        &lines,
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_read_group_row_pairs_with_the_calls_of_the_run_and_counts_must_match() {
    let lines = [
        typed("go", 1),
        bash("b1", "cat lines.txt", 2),
        tool_result("b1", 3),
        tool_use("r1", "Read", json!({"file_path": "/x/a.txt"}), 4),
        tool_result("r1", 5),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("Read 2 files (ctrl+o to expand)").ok());
    // The rows of a run must cover all its calls, one row for two calls leaves one out.
    assert_eq!(shown("Read 1 file (ctrl+o to expand)").wrong, 1);
    assert_eq!(shown("Read 3 files (ctrl+o to expand)").wrong, 1);
    let one = [
        typed("go", 1),
        bash("b1", "cat lines.txt", 2),
        tool_result("b1", 3),
    ];
    let r = check(&[user("go"), tool("Read 1 file (ctrl+o to expand)")], &one);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_teammate_finished_row_pairs_with_its_idle_notification() {
    let lines = [
        typed("go", 1),
        teammate_idle(
            "toolhub-red",
            "I've drafted the layout for the toolhub pane and pushed it.",
            2,
        ),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    let full = "Teammate @toolhub-red finished I've drafted the layout for the toolhub pane and pushed it.";
    assert!(shown(full).ok());
    assert!(
        shown("Teammate @toolhub-red finished I've drafted the layout for the\ntoolhub pane…").ok()
    );
    assert_eq!(
        shown("Teammate @toolhub-blu finished I've drafted the layout").wrong,
        1
    );
    assert_eq!(
        shown("Teammate @toolhub-red finished something else entirely").wrong,
        1
    );
    assert_eq!(
        check(&[user("go")], &lines).prompts,
        (1, 1),
        "a notification is no prompt"
    );
}

#[test]
fn fetch_answers_and_launched_agents_pair_with_their_calls() {
    let lines = [
        typed("go", 1),
        tool_use(
            "f1",
            "WebFetch",
            json!({"url": "https://example.org/a", "prompt": "x"}),
            2,
        ),
        tool_result("f1", 3),
        tool_use(
            "q1",
            "AskUserQuestion",
            json!({"questions": [{"question": "Add links?"}]}),
            4,
        ),
        tool_result_text(
            "q1",
            "Your questions have been answered: \"Add links?\"=\"yes\". Go on.",
            5,
        ),
        tool_use(
            "a1",
            "Agent",
            json!({"description": "One", "subagent_type": "writer"}),
            6,
        ),
        tool_use(
            "a2",
            "Agent",
            json!({"description": "Two", "subagent_type": "writer"}),
            6,
        ),
        tool_result("a1", 7),
        tool_result("a2", 7),
    ];
    // One row against a long transcript: the calls between are not the subject here.
    let shown = |text: &str| {
        let mut r = check(&[user("go"), tool(text)], &lines);
        r.missing = 0;
        r.problems.retain(|p| !p.starts_with("missing:"));
        r
    };
    assert!(shown("Fetch(https://example.org/a)\n⎿  Received 3KB (200 OK)").ok());
    assert_eq!(
        shown("Fetch(https://example.org/other)\n⎿  Received").wrong,
        1
    );
    let q = shown("User answered Claude's questions:\n⎿  · Add links? → yes");
    assert!(q.ok(), "{:?}", q.problems);
    assert!(shown("2 background agents launched (↓ to manage)\n├ writer One\n└ writer Two").ok());
    assert_eq!(shown("3 background agents launched (↓ to manage)").wrong, 1);
}

#[test]
fn a_shell_group_counts_only_the_shell_calls_of_its_run() {
    let lines = [
        typed("go", 1),
        bash("b1", "ls", 2),
        tool_use(
            "e1",
            "Edit",
            json!({"file_path": "/x/a.rs", "old_string": "a", "new_string": "b"}),
            3,
        ),
        bash("b2", "pwd", 4),
        tool_result("b1", 5),
        tool_result("e1", 5),
        tool_result("b2", 5),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    // An edit between two shell calls is drawn as its own row, it splits the group.
    assert_eq!(shown("Ran 2 shell commands").wrong, 1);
    assert_eq!(shown("Ran 3 shell commands").wrong, 1);
}

#[test]
fn a_teammate_row_is_drawn_without_the_markdown_marks_of_the_result() {
    let lines = [
        typed("go", 1),
        teammate_idle("ux", "**Build 43ba342 is not ready.** I ran `cargo test` and it showed three failures today.", 2),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("Teammate @ux finished Build 43ba342 is not ready. I ran cargo test and it showed three failures today.").ok());
    assert_eq!(shown("Teammate @ux finished Build 43ba342 is not ready. I ran cargo test and it showed no failures today.").wrong, 1);
}

#[test]
fn a_teammate_message_may_come_after_the_another_session_line() {
    let body = "{\"type\":\"idle_notification\",\"from\":\"ux\",\"result\":\"The build is ready for the next review round today.\"}";
    let text = format!("Another Claude session sent a message:\n<teammate-message teammate_id=\"ux\" color=\"green\">\n{body}\n</teammate-message>");
    let lines = [typed("go", 1), typed(&text, 2)];
    let r = check(
        &[
            user("go"),
            tool("Teammate @ux finished The build is ready for the next review round today."),
        ],
        &lines,
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn consecutive_group_rows_split_one_run_of_calls() {
    // No text between the calls, so the transcript has one run, the screen draws two groups.
    let lines = [
        typed("go", 1),
        bash("b1", "make a", 2),
        tool_result("b1", 3),
        bash("b2", "make b", 4),
        bash("b3", "make c", 4),
        tool_result("b2", 5),
        tool_result("b3", 5),
    ];
    let both = [
        user("go"),
        tool("Ran 1 shell command"),
        tool("Ran 2 shell commands"),
    ];
    let r = check(&both, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let too_many = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Ran 2 shell commands"),
    ];
    // Two rows of two cannot cover three calls without sharing one.
    assert!(!check(&too_many, &lines).ok());
    assert_eq!(
        check(&[user("go"), tool("Ran 4 shell commands")], &lines).wrong,
        1
    );
}

#[test]
fn three_group_rows_split_one_run_of_calls() {
    // The screen draws a group of one three times in a row, the calls have no text between.
    let lines = [
        typed("go", 1),
        bash("b1", "make a", 2),
        bash("b2", "make b", 3),
        bash("b3", "make c", 4),
        tool_result("b1", 5),
        tool_result("b2", 5),
        tool_result("b3", 5),
    ];
    let three = [
        user("go"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&three, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let four = [
        user("go"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    assert!(!check(&four, &lines).ok(), "a fourth row has no call left");
}

#[test]
fn a_redrawn_copy_of_a_matched_turn_is_not_a_duplicate() {
    // A second /resume draws the history again, its turns are matched before.
    // The history is older than the recording, a second /resume draws it twice.
    let lines = [typed("hi there", -20), assistant_text("Hello.", -19)];
    let twice = [
        user("hi there"),
        answer("Hello."),
        redrawn(TurnRole::User, "hi there"),
        redrawn(TurnRole::Assistant, "Hello."),
    ];
    let r = check(&twice, &lines);
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    let plain = [user("hi there"), answer("Hello."), user("hi there")];
    assert_eq!(check(&plain, &lines).duplicates, 1);
}

#[test]
fn a_group_row_must_cover_exactly_its_calls_and_all_calls_of_its_run() {
    let two_bash = [
        typed("go", 1),
        bash("b1", "make build", 2),
        bash("b2", "make test", 3),
        tool_result("b1", 4),
        tool_result("b2", 4),
    ];
    let one = check(&[user("go"), tool("Ran 1 shell command")], &two_bash);
    assert_eq!(one.wrong, 1, "{:?}", one.problems);
    assert!(check(&[user("go"), tool("Ran 2 shell commands")], &two_bash).ok());
    let two_ls = [
        typed("go", 1),
        tool_use("l1", "LS", json!({"path": "/a"}), 2),
        tool_use("l2", "LS", json!({"path": "/b"}), 3),
        tool_result("l1", 4),
        tool_result("l2", 4),
    ];
    let listed = check(&[user("go"), tool("Listed 1 directory")], &two_ls);
    assert_eq!(listed.wrong, 1, "{:?}", listed.problems);
    assert!(check(&[user("go"), tool("Listed 2 directories")], &two_ls).ok());
}

#[test]
fn bash_counts_as_a_read_only_with_a_read_command() {
    let calls = |a: &str, b: &str| {
        [
            typed("go", 1),
            bash("b1", a, 2),
            bash("b2", b, 3),
            tool_result("b1", 4),
            tool_result("b2", 4),
        ]
    };
    let tests = calls("npm test", "npm run lint");
    assert_eq!(check(&[user("go"), tool("Read 2 files")], &tests).wrong, 1);
    let reads = calls("cat a.txt", "head -n 5 b.txt");
    assert!(check(&[user("go"), tool("Read 2 files")], &reads).ok());
    assert_eq!(
        check(&[user("go"), tool("Ran 2 shell commands")], &reads).wrong,
        1
    );
    let search = calls("grep -rn foo src", "rg bar src");
    assert!(check(&[user("go"), tool("Searched for 2 patterns")], &search).ok());
}

#[test]
fn the_probe_table_sets_the_command_kinds() {
    // Measured with the live probe `kinds` (ADR 3.4): these are drawn as a row of their own,
    // `cd` and `echo` and every command not probed included.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    for cmd in [
        "cd . && ls",
        "echo hi",
        "sed -n 1,3p a",
        "git status",
        "which git",
        "du -sh .",
    ] {
        assert_eq!(one(cmd, "Listed 1 directory"), 1, "{cmd}");
        assert_eq!(one(cmd, "Read 1 file"), 1, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 0, "{cmd}");
    }
    for (cmd, row) in [
        ("sort a | head -n 2", "Read 1 file"),
        ("jq -n 1", "Read 1 file"),
        ("cat a | grep -c x", "Searched for 1 pattern"),
        ("find . -name a", "Searched for 1 pattern"),
        ("tree", "Listed 1 directory"),
    ] {
        assert_eq!(one(cmd, row), 0, "{cmd}");
    }
}

#[test]
fn a_chain_of_a_read_and_a_listing_is_a_listing_and_a_chain_with_cd_is_a_shell_row() {
    // Measured with the live probe `kinds` (ADR 3.4): `ls && cat` gives `Listed 1 directory`,
    // `cd . && ls && cat` and `cd . && grep` give a `Bash(...)` row of their own.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    for cmd in ["ls && cat a", "cat a && ls", "ls; cat a"] {
        assert_eq!(one(cmd, "Listed 1 directory"), 0, "{cmd}");
        assert_eq!(one(cmd, "Read 1 file"), 1, "{cmd}");
    }
    assert_eq!(one("grep x a | wc -l", "Searched for 1 pattern"), 0);
    for cmd in [
        "cd . && ls && cat a",
        "cd . && grep x a",
        "cd . && npm test && ls",
    ] {
        assert_eq!(one(cmd, "Listed 1 directory"), 1, "{cmd}");
        assert_eq!(one(cmd, "Searched for 1 pattern"), 1, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 0, "{cmd}");
    }
}

#[test]
fn a_newline_separates_commands_and_a_substitution_does_not() {
    // Measured with the live probe `kinds`, inline auto mode: `ls` and `date` on two lines are a
    // `Bash(...)` row of their own, `cat $(ls lines.txt)` and the backtick form are `Read 1 file`.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    assert_eq!(one("ls\ndate", "Listed 1 directory"), 1);
    assert_eq!(one("ls\ndate", "Ran 1 shell command"), 0);
    assert_eq!(one("cat a\ngrep x a", "Searched for 1 pattern"), 0);
    assert_eq!(one("grep \"a\nb\" lines.txt", "Searched for 1 pattern"), 0);
    for cmd in ["cat $(ls lines.txt)", "cat `ls lines.txt`"] {
        assert_eq!(one(cmd, "Read 1 file"), 0, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 1, "{cmd}");
    }
}

#[test]
fn group_rows_of_one_run_take_free_calls_in_order() {
    // A row of two, then two rows of one, over four calls. The plan knows first positions only,
    // the second row would start at the second call, which the first row holds.
    let lines = [
        typed("go", 1),
        bash("b1", "make a", 2),
        bash("b2", "make b", 3),
        bash("b3", "make c", 4),
        bash("b4", "make d", 5),
        tool_result("b1", 6),
        tool_result("b2", 6),
        tool_result("b3", 6),
        tool_result("b4", 6),
    ];
    let rows = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&rows, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // Negative: a fourth row has no call left, and a row of three over the same four is wrong.
    let extra = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
        tool("Ran 1 shell command"),
    ];
    assert!(!check(&extra, &lines).ok());
    let short = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Ran 1 shell command"),
    ];
    assert!(!check(&short, &lines).ok(), "two calls are in no row");
}

#[test]
fn a_group_row_does_not_take_a_call_that_an_own_row_pairs_with() {
    // Three calls: the group row of two and the own row of the last. The group row also fits
    // the last two calls, but the own row names the last call.
    let lines = [
        typed("go", 1),
        bash("b1", "make a", 2),
        bash("b2", "make b", 3),
        bash("b3", "make c", 4),
        tool_result("b1", 5),
        tool_result("b2", 5),
        tool_result("b3", 5),
    ];
    let both = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Bash(make c)"),
    ];
    let r = check(&both, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // Negative: a group of two and an own row of a call that is in no window left is wrong.
    let again = [
        user("go"),
        tool("Ran 2 shell commands"),
        tool("Bash(make c)"),
        tool("Bash(make b)"),
    ];
    assert!(!check(&again, &lines).ok());
}

#[test]
fn an_invented_group_row_over_the_total_of_the_calls_is_wrong() {
    // Two runs, two calls then one. The rows add up to four calls, there are three: the free call
    // of the other run does not rescue an extra row of the first.
    let lines = [
        typed("go", 1),
        assistant_text("First part.", 2),
        bash("b1", "make a", 3),
        bash("b2", "make b", 4),
        tool_result("b1", 5),
        tool_result("b2", 5),
        assistant_text("Second part.", 6),
        bash("b3", "make c", 7),
        tool_result("b3", 8),
    ];
    let right = [
        user("go"),
        answer("First part."),
        tool("Ran 2 shell commands"),
        answer("Second part."),
        tool("Ran 1 shell command"),
    ];
    assert!(check(&right, &lines).ok());
    let invented = [
        user("go"),
        answer("First part."),
        tool("Ran 2 shell commands"),
        tool("Ran 1 shell command"),
        answer("Second part."),
        tool("Ran 1 shell command"),
    ];
    let r = check(&invented, &lines);
    assert!(!r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(r.wrong + r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn a_single_row_and_a_group_row_for_one_call_are_one_wrong_row() {
    // One call, drawn as an own row and as a group row. One of the two is wrong, never both and
    // never none. The own row names the command and pairs with it, so the count-only group row
    // is the one reported, in either order.
    let lines = [
        typed("go", 1),
        bash("b1", "make a", 2),
        tool_result("b1", 3),
    ];
    let both = [
        user("go"),
        tool("Ran 1 shell command"),
        tool("Bash(make a)"),
    ];
    let r = check(&both, &lines);
    assert_eq!(r.wrong + r.duplicates, 1, "{:?}", r.problems);
    assert!(
        r.problems[0].contains("Ran 1 shell command"),
        "{:?}",
        r.problems
    );
    let single_first = [
        user("go"),
        tool("Bash(make a)"),
        tool("Ran 1 shell command"),
    ];
    let r = check(&single_first, &lines);
    assert_eq!(r.wrong + r.duplicates, 1, "{:?}", r.problems);
    assert!(
        r.problems[0].contains("Ran 1 shell command"),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_heredoc_body_is_no_command() {
    // Measured with the live probe `kinds`, auto mode, inline and full-screen: `cat <<EOF` with a
    // plain body and with an apostrophe in the body are `Read 1 file`.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    for cmd in [
        "cat <<EOF\nhello\nworld\nEOF",
        "cat <<EOF\ndon't panic\nEOF",
        "cat <<'EOF'\nrm x; echo $(date)\nEOF",
        "cat <<-EOF\n\thello\n\tEOF",
    ] {
        assert_eq!(one(cmd, "Read 1 file"), 0, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 1, "{cmd}");
    }
    // A command after the closing word is a command of its own, and a body line that only
    // starts with the word does not close it.
    assert_eq!(one("cat <<EOF\nhello\nEOF\ndate", "Read 1 file"), 1);
    assert_eq!(one("cat <<EOF\nhello\nEOF\ndate", "Ran 1 shell command"), 0);
    assert_eq!(one("cat <<EOF\nEOF2\ndate\nEOF", "Read 1 file"), 0);
    // A shift is no heredoc, the lines after it stay commands.
    assert_eq!(one("cat $((1<<2))\ndate", "Read 1 file"), 1);
}

/// Calls and rows of one run drawn in order: `calls` shell calls with a background notice after
/// the first `before` of them, rows of the given sizes around the notice.
fn run_with_notice(
    before: usize,
    after: usize,
    rows_before: &[usize],
    rows_after: &[usize],
) -> (Vec<String>, Vec<Entry>) {
    let row = |n: usize| {
        tool(&format!(
            "Ran {n} shell command{}",
            if n == 1 { "" } else { "s" }
        ))
    };
    let mut lines = vec![typed("go", 1), assistant_text("First part.", 2)];
    for i in 0..before {
        lines.push(bash(&format!("b{i}"), &format!("make {i}"), 3 + i as i64));
        lines.push(tool_result(&format!("b{i}"), 20));
    }
    lines.push(notification(
        "Background command \"Wait for it\" completed (exit code 0)",
        30,
    ));
    for i in before..before + after {
        lines.push(bash(&format!("b{i}"), &format!("make {i}"), 31 + i as i64));
        lines.push(tool_result(&format!("b{i}"), 60));
    }
    lines.push(assistant_text("Second part.", 70));
    let mut rows = vec![user("go"), answer("First part.")];
    rows.extend(rows_before.iter().map(|n| row(*n)));
    rows.push(tool(
        "Background command \"Wait for it\"\ncompleted (exit code 0)",
    ));
    rows.extend(rows_after.iter().map(|n| row(*n)));
    rows.push(answer("Second part."));
    (lines, rows)
}

#[test]
fn a_group_row_before_a_background_notice_takes_the_calls_before_it() {
    // Rebuilt from an archive slice with neutral names: one run of five shell calls, a background
    // task ends after the second. The screen draws a row of two, the notice, a row of two and a
    // row of one. The plan can put the first row on calls two and three, which leaves call one in
    // no row and the last row taking a call twice.
    let (lines, rows) = run_with_notice(2, 3, &[2], &[2, 1]);
    let r = check(&rows, &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn rows_that_do_not_add_up_to_the_calls_of_a_run_with_a_notice_are_wrong() {
    // The same run with one row too many, one too few, and one count too high: the earliest free
    // window must not let any of them pass.
    for (rows_before, rows_after) in [
        (vec![2], vec![2, 1, 1]),
        (vec![2], vec![2]),
        (vec![2], vec![3, 1]),
        (vec![3], vec![2, 1]),
        (vec![1], vec![2, 1]),
        (vec![], vec![2, 1]),
    ] {
        let (lines, rows) = run_with_notice(2, 3, &rows_before, &rows_after);
        let r = check(&rows, &lines);
        assert!(!r.ok(), "{rows_before:?} {rows_after:?} passed");
    }
}

#[test]
fn a_listing_in_a_chain_with_a_search_is_a_listing() {
    // Probe `kinds`, default and auto mode: `ls | grep line` and `ls && grep line lines.txt`
    // are drawn as `Listed 1 directory`.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    for cmd in ["ls | grep line", "ls && grep line lines.txt"] {
        assert_eq!(one(cmd, "Listed 1 directory"), 0, "{cmd}");
        assert_eq!(one(cmd, "Searched for 1 pattern"), 1, "{cmd}");
    }
    assert_eq!(one("cat a | grep x", "Searched for 1 pattern"), 0);
}

#[test]
fn quotes_and_redirections_do_not_split_a_command() {
    // Measured with the live probe `kinds`, default and auto mode (ADR 3.4): a bar or an
    // ampersand inside quotes or a redirection is no separator.
    let one = |cmd: &str, row: &str| {
        let lines = [typed("go", 1), bash("b1", cmd, 2), tool_result("b1", 3)];
        check(&[user("go"), tool(row)], &lines).wrong
    };
    for (cmd, row) in [
        (
            "grep -E \"line 1|line 2\" lines.txt",
            "Searched for 1 pattern",
        ),
        ("grep \"a; rm x\" lines.txt", "Searched for 1 pattern"),
        ("cat lines.txt 2>&1", "Read 1 file"),
        (
            "cat lines.txt | grep -c line 2>/dev/null",
            "Searched for 1 pattern",
        ),
        ("ls > out.txt", "Listed 1 directory"),
        ("cat lines.txt &> out.txt", "Read 1 file"),
    ] {
        assert_eq!(one(cmd, row), 0, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 1, "{cmd}");
    }
    // A real separator after a quote or a redirection still splits.
    for cmd in [
        "grep \"a|b\" lines.txt; rm x",
        "cat lines.txt 2>&1 && npm test",
        "grep 'a' lines.txt & rm x",
    ] {
        assert_eq!(one(cmd, "Searched for 1 pattern"), 1, "{cmd}");
        assert_eq!(one(cmd, "Read 1 file"), 1, "{cmd}");
        assert_eq!(one(cmd, "Ran 1 shell command"), 0, "{cmd}");
    }
}

#[test]
fn the_answers_of_a_question_row_are_compared_with_the_transcript() {
    let result =
        "Your questions have been answered: \"Add links?\"=\"Yes, add links\". You can continue.";
    let lines = [
        typed("go", 1),
        tool_use(
            "q1",
            "AskUserQuestion",
            json!({"questions": [{"question": "Add links?"}]}),
            2,
        ),
        tool_result_text("q1", result, 3),
    ];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    assert!(shown("User answered Claude's questions:\n⎿  · Add links? → Yes, add links").ok());
    assert_eq!(
        shown("User answered Claude's questions:\n⎿  · Add links? → no").wrong,
        1
    );
}

#[test]
fn a_redrawn_copy_of_a_turn_of_this_recording_is_a_duplicate() {
    let lines = [typed("hi there", 1)];
    let r = check(
        &[user("hi there"), redrawn(TurnRole::User, "hi there")],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn sed_is_a_shell_command_with_or_without_n() {
    // Measured on the archive: counting `sed -n` as a read raised the wrong turns, from 194 to 214
    // uncovered runs and from 112 to 189 order problems, so it stays a shell command.
    let calls = [
        typed("go", 1),
        bash("b1", "cd ../x && sed -n 80,140p src/a.rs", 2),
        bash("b2", "sed -i '' 's/a/b/' src/a.rs", 3),
        tool_result("b1", 4),
        tool_result("b2", 4),
    ];
    assert!(check(&[user("go"), tool("Ran 2 shell commands")], &calls).ok());
    assert_eq!(
        check(
            &[user("go"), tool("Read 1 file, ran 1 shell command")],
            &calls
        )
        .wrong,
        1
    );
}

fn gap(reason: PlainGap) -> Entry {
    Entry::gap(0, 0, reason)
}

#[test]
fn an_answer_part_between_two_matched_turns_that_is_not_drawn_is_missing() {
    let lines = [
        typed("go", 1),
        assistant_text("first part is here", 2),
        assistant_text("second part is here", 3),
        assistant_text("third part is here", 4),
    ];
    let r = check(
        &[
            user("go"),
            answer("first part is here"),
            answer("third part is here"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert!(!r.ok());
    assert!(r.problems.iter().any(|p| p.starts_with("missing:")));
}

#[test]
fn a_tool_call_and_a_prompt_between_two_matched_turns_that_are_not_drawn_are_missing() {
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
        typed("then this", 4),
        bash("b2", "echo two", 5),
        tool_result("b2", 6),
        bash("b3", "echo three", 7),
        tool_result("b3", 8),
    ];
    let r = check(
        &[
            user("go"),
            tool("Bash(echo one)\n⎿  one"),
            tool("Bash(echo three)\n⎿  three"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 2, "{:?}", r.problems);
}

#[test]
fn a_gap_between_the_matched_turns_does_not_excuse_the_items_between() {
    let lines = [
        typed("go", 1),
        assistant_text("first part is here", 2),
        assistant_text("second part is here", 3),
        assistant_text("third part is here", 4),
    ];
    let with_gap = check(
        &[
            user("go"),
            answer("first part is here"),
            gap(PlainGap::Unseen),
            answer("third part is here"),
        ],
        &lines,
    );
    // A gap is no turn: the screen drew the answer, nothing in the output holds it.
    assert_eq!(with_gap.missing, 1, "{:?}", with_gap.problems);
}

#[test]
fn items_before_the_first_and_after_the_last_matched_turn_are_missing_too() {
    let lines = [
        typed("early", 1),
        assistant_text("first part is here", 2),
        assistant_text("second part is here", 3),
        assistant_text("tail part is here", 4),
    ];
    let r = check(
        &[answer("first part is here"), answer("second part is here")],
        &lines,
    );
    // Decision 36 widened: every item of the recording span that no turn holds, anywhere.
    assert_eq!(r.missing, 2, "{:?}", r.problems);
}

#[test]
fn an_item_stamped_before_the_recording_started_is_not_missing() {
    // History of an older session in the chain that the recording never drew.
    let lines = [
        typed("old prompt from before", -100),
        typed("go", 1),
        assistant_text("first part is here", 2),
    ];
    let r = check(&[user("go"), answer("first part is here")], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn every_teammate_message_of_one_entry_pairs() {
    let block = |from: &str, result: &str| {
        let body = json!({"type": "idle_notification", "from": from, "result": result});
        format!(
            "<teammate-message teammate_id=\"{from}\" color=\"blue\">\n{body}\n</teammate-message>"
        )
    };
    let text = format!(
        "Another Claude session sent a message:\n{}\n\n{}",
        block(
            "builder5",
            "I sent the lead the cut proposal and wait for the go."
        ),
        block(
            "builder5",
            "I made the branch for the trim in a new worktree."
        )
    );
    let lines = [typed("go", 1), typed(&text, 2)];
    let shown = |rows: &[&str]| {
        let mut entries = vec![user("go")];
        entries.extend(rows.iter().map(|r| tool(r)));
        check(&entries, &lines)
    };
    let r = shown(&[
        "Teammate @builder5 finished I sent the lead the cut proposal and wait for the go.",
        "Teammate @builder5 finished I made the branch for the trim in a new worktree.",
    ]);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let r = shown(&["Teammate @builder5 finished I made the branch for a made up reason."]);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn stop_task_shows_the_description_of_the_agent_or_workflow_it_stops() {
    let lines = [
        typed("go", 1),
        tool_use("s1", "TaskStop", json!({"task_id": "a92491"}), 3),
        tool_result_text(
            "s1",
            "{\"message\":\"Successfully stopped task: a92491 (tb-ruby-spec-toolbox research)\",\"task_id\":\"a92491\",\"task_type\":\"local_agent\",\"command\":\"tb-ruby-spec-toolbox research\"}",
            4,
        ),
    ];
    let shown = |body: &str| {
        let stop = tool(&format!("Stop Task\n⎿  {body} · stopped"));
        check(&[user("go"), stop], &lines)
    };
    let r = shown("tb-ruby-spec-toolbox research");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("tb-ruby-spec-toolbox\n   research").wrong,
        0,
        "wrapped"
    );
    assert_eq!(shown("tb-ruby-spec-toolbox made up").wrong, 1);
    assert_eq!(shown("tb-metricbox stats calibrations").wrong, 1);
}

const LIMIT: &str = "You've hit your individual spend limit · run /usage-credits to ask your admin for a higher limit · your 5-hour limit resets 10:10pm (Europe/Berlin)";

#[test]
fn a_failed_teammate_row_pairs_with_its_failure_reason() {
    let lines = [typed("go", 1), teammate_failed("toolhub-one", LIMIT, 2)];
    let shown = |text: &str| check(&[user("go"), tool(text)], &lines);
    let r = shown("Teammate @toolhub-one failed: You've hit your individual spend limit · run /usage-credits to ask your admin for a higher limit · your 5-hour limit");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Teammate @toolhub-two failed: You've hit your individual spend limit · run /usage-credits to ask your admin").wrong, 1);
    assert_eq!(shown("Teammate @toolhub-one failed: The disk is full and nothing could be written to it any more").wrong, 1);
}

#[test]
fn a_teammate_row_cannot_quote_the_line_of_another_notice_under_it() {
    let lines = [
        typed("go", 1),
        teammate_idle(
            "toolhub-two",
            "Position B is written and I wait for the other architect to answer me.",
            2,
        ),
        teammate_failed("toolhub-one", LIMIT, 3),
    ];
    let shown = |under: &str| {
        let row = format!("Teammate @toolhub-two finished\nPosition B is written and I wait for the other architect to answer me.\n⎿  {under}");
        check(&[user("go"), tool(&row)], &lines)
    };
    // The failure line is toolhub-one's notice, not toolhub-two's.
    assert_eq!(
        shown("You've hit your individual spend limit · run /usage-credits to ask your admin")
            .wrong,
        1
    );
    assert_eq!(
        shown("The build is green and every test passed on the first run").wrong,
        1
    );
    // No line under it pairs as before.
    let row = "Teammate @toolhub-two finished Position B is written and I wait for the other architect to answer me.";
    // The other architect's notice is drawn nowhere here, so it counts as missing.
    let r = check(&[user("go"), tool(row)], &lines);
    assert_eq!(
        (r.wrong, r.duplicates, r.missing),
        (0, 0, 1),
        "{:?}",
        r.problems
    );
}

fn stop_result(text: &str) -> Vec<String> {
    vec![
        typed("go", 1),
        tool_use("s1", "TaskStop", json!({"task_id": "qx47kdzte"}), 2),
        tool_result_text("s1", text, 3),
    ]
}

#[test]
fn stop_task_row_cut_by_the_screen_is_the_start_of_the_command_of_the_result() {
    let message = "Successfully stopped task: qx47kdzte (cd ../tb-probe && cat > T.hubby <<'EOF'\nimport Probing\nEOF\ndocker run --rm hubby:6.0)";
    let lines = stop_result(&json!({"message": message, "task_id": "qx47kdzte"}).to_string());
    let shown = |body: &str| {
        check(
            &[user("go"), tool(&format!("Stop Task\n⎿  {body} · stopped"))],
            &lines,
        )
    };
    let r = shown("cd ../tb-probe && cat > T.hubby <<'EOF'    import Probing…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("cd ../tb-probe && cat > T.hubby <<'EOF' import Probing").wrong,
        1,
        "no cut mark, not the whole command"
    );
    assert_eq!(
        shown("cd ../other && cat > T.hubby <<'EOF'    import Probing…").wrong,
        1
    );
}

#[test]
fn an_interrupted_line_under_a_stop_task_row_is_chrome_and_other_lines_are_not() {
    let lines = stop_result("{\"message\":\"Successfully stopped task: qx47kdzte (cl research)\"}");
    let shown = |under: &str| {
        let row = format!("Stop Task\n⎿  cl research · stopped\n⎿  {under}");
        check(&[user("go"), tool(&row)], &lines)
    };
    let r = shown("Interrupted · What should Claude do instead?");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Everything went fine").wrong, 1);
}

#[test]
fn a_stop_task_error_row_pairs_with_the_error_result_of_the_call() {
    let lines = stop_result(
        "<tool_use_error>Task qx47kdzte is not running (status: completed)</tool_use_error>",
    );
    let shown = |body: &str| {
        check(
            &[user("go"), tool(&format!("Stop Task\n⎿  {body}"))],
            &lines,
        )
    };
    let r = shown("Error: Task qx47kdzte is not running (status: completed)");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Error: Task other1 is not running (status: completed)").wrong,
        1
    );
}

#[test]
fn a_bare_stop_task_row_needs_a_stop_call() {
    let lines = stop_result("ok");
    assert!(check(&[user("go"), tool("Stop Task")], &lines).ok());
    let none = [typed("go", 1), bash("b1", "ls", 2)];
    assert_eq!(check(&[user("go"), tool("Stop Task")], &none).wrong, 1);
}

#[test]
fn a_calling_row_is_a_group_row_in_the_running_state() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__toolhub__search", json!({"q": "a"}), 2),
        tool_result("m1", 3),
        tool_use("m2", "mcp__toolhub__fetch", json!({"q": "b"}), 4),
        tool_result("m2", 5),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Calling toolhub 2 times…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Calling toolhub 3 times…").wrong, 1, "count");
    assert_eq!(shown("Calling hubix 2 times…").wrong, 1, "server");
}

#[test]
fn a_calling_row_may_name_shell_commands_too() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__toolhub__search", json!({"q": "a"}), 2),
        tool_use("b1", "Bash", json!({"command": "curl -s x"}), 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Calling toolhub, running 1 shell command…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Calling toolhub, running 2 shell commands…").wrong, 1);
}

#[test]
fn the_command_under_a_calling_row_must_be_one_of_its_calls() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__toolhub__search", json!({"q": "a"}), 2),
        tool_use(
            "b1",
            "Bash",
            json!({"command": "curl -s https://x.org/a"}),
            3,
        ),
    ];
    let shown = |under: &str| {
        let row = format!("Calling toolhub, running 1 shell command…\n⎿  {under}");
        check(&[user("go"), tool(&row)], &lines)
    };
    let r = shown("$ curl -s https://x.org/a");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("$ rm -rf /").wrong, 1);
}

#[test]
fn a_finished_group_row_keeps_pairing_with_a_note_of_a_result_under_it() {
    let lines = [typed("go", 1), bash("b1", "git status", 2)];
    let row = "Ran 1 shell command\n⎿  Resuming agent c4d82ef";
    let r = check(&[user("go"), tool(row)], &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_web_search_row_pairs_with_the_query_of_a_web_search_call() {
    let lines = [
        typed("go", 1),
        tool_use(
            "w1",
            "WebSearch",
            json!({"query": "Toolhub MCP OAuth dynamic client registration", "allowed_domains": ["docs.gettoolhub.ai"]}),
            2,
        ),
        tool_result("w1", 3),
    ];
    let shown = |call: &str| {
        check(
            &[user("go"), tool(&format!("{call}\n⎿  Did 1 search in 13s"))],
            &lines,
        )
    };
    let r = shown("Web Search(\"Toolhub MCP OAuth dynamic          client registration\")");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Web Search(\"Something else entirely\")").wrong, 1);
}

#[test]
fn a_running_shell_row_is_a_group_row_and_its_command_must_be_a_call_of_the_run() {
    let lines = [
        typed("go", 1),
        bash_in(
            "b1",
            "cd /work/repo; cargo test --lib 2>&1 | tail -3",
            "/work/repo",
            2,
        ),
        tool_result("b1", 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Running 1 shell command…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let r = shown("Running 1 shell command…\n⎿  $ cargo test --lib 2>&1 | tail -3");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // Wrapped in the middle of a word, with the counter the screen adds.
    let r = shown("Running 1 shell command…\n⎿  $ cd /work/repo; cargo te\n   st --lib 2>&1 | tail -3 (6s · 3 lines)");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Running 1 shell command…\n⎿  $ rm -rf /").wrong,
        1,
        "made-up command"
    );
    assert_eq!(shown("Running 2 shell commands…").wrong, 1, "count");
}

#[test]
fn a_dynamic_workflow_row_pairs_with_the_description_of_a_workflow_call() {
    let script = "export const meta = {\n  name: 'toolkit-compare',\n  description: 'Compare invented toolkits and the simple lane that can load sheets',\n  phases: [],\n}\n";
    let lines = [
        typed("go", 1),
        tool_use("w1", "Workflow", json!({"script": script}), 2),
        tool_result("w1", 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown(
        "Dynamic workflow \"Compare invented toolkits and the simple\nlane that can load sheets\"",
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let r = shown("Dynamic workflow \"Compare invented toolkits and the simple lane…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Dynamic workflow \"Build three prototypes\"").wrong,
        1
    );
    assert_eq!(
        check(
            &[
                user("go"),
                tool("Dynamic workflow \"Compare invented toolkits\"")
            ],
            &[typed("go", 1), bash("b1", "ls", 2)]
        )
        .wrong,
        1,
        "no workflow call"
    );
}

#[test]
fn a_system_notice_row_pairs_with_the_informational_entry() {
    let lines = [
        typed("go", 1),
        system_notice(
            "Usage limit reached · continuing automatically at 6:20pm · esc to cancel",
            2,
        ),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Usage limit reached · continuing automatically at 6:20pm · esc to cancel");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Usage limit reached · continuing automatically at 9:30pm · esc to cancel").wrong,
        1
    );
}

#[test]
fn an_agent_row_may_end_in_the_model_it_runs_on() {
    let lines = [
        typed("go", 1),
        tool_use(
            "a1",
            "Agent",
            json!({"description": "Cold read of the MANUAL", "subagent_type": "reader", "model": "sonnet"}),
            2,
        ),
        tool_result("a1", 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("reader(Cold read of the MANUAL) Sonnet 5.5");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("reader(Cold read of the manual) Sonnet 5.5").wrong, 1);
    assert_eq!(
        shown("reader(Cold read of the MANUAL) and more words").wrong,
        1,
        "only a model name"
    );
}

#[test]
fn a_reading_row_with_the_same_path_under_it_pairs_with_a_read_call() {
    let lines = [
        typed("go", 1),
        tool_use(
            "r1",
            "Read",
            json!({"file_path": "/Users/me/.claude/memory/form.md"}),
            2,
        ),
        tool_result("r1", 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Reading ~/.claude/memory/form.md\n⎿  ~/.claude/memory/form.md");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Reading ~/.claude/memory/other.md\n⎿  ~/.claude/memory/other.md").wrong,
        1
    );
}

#[test]
fn a_labelled_bash_row_needs_a_bash_call_with_that_command() {
    let lines = [
        typed("go", 1),
        tool_use("r1", "Read", json!({"file_path": "/x/cargo test"}), 2),
        tool_result("r1", 3),
    ];
    let r = check(&[user("go"), tool("Checking\n⎿  $ cargo test")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn a_notification_row_with_its_error_text_under_it_pairs_and_made_up_text_does_not() {
    let note = "<task-notification>\n<task-id>a1</task-id>\n<status>failed</status>\n<summary>Agent \"Fix it\" failed: Agent terminated early due to an API error (error type rate_limit)</summary>\n<note>The limit resets at 6:20pm. Send the agent a message to let it continue.</note>\n</task-notification>";
    let lines = [typed("go", 1), typed(note, 2)];
    let shown = |under: &str| {
        let row = format!("Agent \"Fix it\" failed: Agent terminated early due to an API error (error type rate_limit)\n⎿  {under}");
        check(&[user("go"), tool(&row)], &lines)
    };
    let r = shown("The limit resets at 6:20pm. Send the agent a mes…");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Everything finished without trouble").wrong, 1);
}

#[test]
fn a_notification_row_with_a_duration_and_a_note_of_another_tool_under_it_keeps_pairing() {
    let lines = [
        typed("go", 1),
        notification("Agent \"Review it\" finished", 2),
    ];
    let row = "Agent \"Review it\" finished · 31m 32s\n⎿  Resuming agent e9f40a1\n⎿  Allowed by auto mode";
    let r = check(&[user("go"), tool(row)], &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_duplicate_connector_is_drawn_with_its_number_in_brackets() {
    let lines = [
        typed("go", 1),
        tool_use(
            "m1",
            "mcp__claude_ai_Hubdogs_2__search_logs",
            json!({"query": "a"}),
            2,
        ),
        tool_result("m1", 3),
    ];
    let shown = |row: &str| check(&[user("go"), tool(row)], &lines);
    let r = shown("Called Hubdogs (2)");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    let r = shown("Hubdogs (2) - Search logs (MCP)(query: a)");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown("Called Hubdogs (3)").wrong, 1);
    assert_eq!(
        shown("Called Hubdogs").wrong,
        1,
        "the number is part of the name"
    );
}

#[test]
fn a_stop_task_row_cut_to_one_word_pairs_with_nothing() {
    let lines = [
        typed("go", 1),
        tool_use("s1", "TaskStop", json!({"task_id": "t1"}), 2),
        tool_result_text(
            "s1",
            "{\"message\":\"Successfully stopped task: t1 (cargo test --lib)\"}",
            3,
        ),
        tool_use("s2", "TaskStop", json!({"task_id": "t2"}), 4),
        tool_result_text(
            "s2",
            "{\"message\":\"Successfully stopped task: t2 (cargo build)\"}",
            5,
        ),
    ];
    let shown = |body: &str| {
        check(
            &[user("go"), tool(&format!("Stop Task\n⎿  {body} · stopped"))],
            &lines,
        )
    };
    assert_eq!(shown("ca…").wrong, 1);
    assert_eq!(shown("cargo…").wrong, 1, "program only fits two calls");
    assert_eq!(
        shown("cargo te…").wrong,
        0,
        "program and a start of the argument, one call"
    );
}

fn running_stop_lines() -> Vec<String> {
    vec![
        typed("go", 1),
        bash("b1", "cargo test --lib", 2),
        tool_result("b1", 3),
    ]
}

fn running_tool() -> Entry {
    tool("Bash(cargo test --lib)").running()
}

#[test]
fn stale_running_skips_turn_followed_by_cut() {
    let entries = [
        user("go"),
        running_tool(),
        Entry::gap(0, 0, agr::transcript::PlainGap::Cut),
    ];
    let r = check(&entries, &running_stop_lines());
    assert_eq!(r.stale_running, 0, "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn running_tool_whose_finish_was_on_screen_is_still_stale() {
    let entries = [user("go"), running_tool()];
    let r = check(&entries, &running_stop_lines());
    assert_eq!(r.stale_running, 1, "{}\n{:?}", r.line(), r.problems);
}

#[test]
fn a_typed_slash_command_pairs_with_the_local_command_entry() {
    let lines = [
        typed("go", 1),
        local_command("rename", "Toolhub Release Notes", 2),
        local_command("login", "", 3),
    ];
    let r = check(
        &[
            user("go"),
            user("/rename Toolhub Release Notes"),
            user("/login"),
        ],
        &lines,
    );
    assert!(r.ok(), "{:?}", r.problems);
    // A command the transcript never ran is wrong.
    let made_up = check(&[user("go"), user("/not-a-command now")], &lines);
    assert_eq!(made_up.wrong, 1, "{:?}", made_up.problems);
    // The same entry pairs once.
    let twice = check(&[user("go"), user("/login"), user("/login")], &lines);
    assert_eq!(twice.duplicates + twice.wrong, 1, "{:?}", twice.problems);
}

#[test]
fn an_idle_message_without_a_result_is_drawn_as_the_raw_text_cut_by_the_screen() {
    // Measured on the archive: no `result` to draw as `Teammate @x finished …`, the screen shows the
    // start of the message and an ellipsis.
    let body = "Another Claude session sent a message:\n<teammate-message teammate_id=\"toolhub-bench\" color=\"blue\">\n{\"type\":\"idle_notification\",\"from\":\"toolhub-bench\",\"idleReason\":\"available\"}\n</teammate-message>";
    let lines = [typed("go", 1), typed(body, 2)];
    let drawn = "Another Claude session sent a message: <teammate-message teammate_id=\"toolhub-bench\" color=\"blue\"> {\"type\":\"idle_notification\",\"from\":\"toolhub-bench\"…";
    let r = check(&[user("go"), user(drawn)], &lines);
    assert!(r.ok(), "{:?}", r.problems);
    let other = drawn.replace("toolhub-bench", "toolhub-doc");
    let wrong = check(&[user("go"), user(&other)], &lines);
    assert_eq!(wrong.wrong, 1, "{:?}", wrong.problems);
}

/// A transcript of a prompt, an item and two answers, the screen draws the answers only.
fn between_two_answers(item: String) -> CheckReport {
    let lines = [
        typed("go", 1),
        assistant_text("first part is here", 2),
        item,
        assistant_text("third part is here", 4),
    ];
    check(
        &[
            user("go"),
            answer("first part is here"),
            answer("third part is here"),
        ],
        &lines,
    )
}

#[test]
fn the_interrupt_placeholder_prompts_are_never_drawn_so_they_are_not_missing() {
    // The screen draws `⎿ Interrupted · What should Claude do instead?` for them (ADR 8).
    for text in [
        "[Request interrupted by user]",
        "[Request interrupted by user for tool use]",
    ] {
        let r = between_two_answers(typed(text, 3));
        assert_eq!(r.missing, 0, "{text}: {:?}", r.problems);
    }
    // A real prompt that only quotes one is still missing.
    let r = between_two_answers(typed("[Request interrupted by user] please go on", 3));
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_no_response_answer_is_not_missing_but_the_spend_limit_text_is_checkable() {
    // `No response requested.` is in no recording (0 draws in 716 casts). The spend limit text is
    // drawn (1,233 times, as a result row under teammate-failed rows), so it stays checkable.
    let r = between_two_answers(assistant_text("No response requested.", 3));
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    let r = between_two_answers(assistant_text(
        "You've hit your individual spend limit · run /usage-credits to ask your admin",
        3,
    ));
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    // A real answer that starts alike is still missing.
    let r = between_two_answers(assistant_text(
        "No response requested from you, but here is the plan",
        3,
    ));
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn the_quoted_query_under_a_calling_row_is_an_argument_of_a_call() {
    let lines = [
        typed("go", 1),
        tool_use(
            "m1",
            "mcp__claude_ai_Hubdogs_2__search_logs",
            json!({"query": "kube_namespace:toolhub -\"request completed\""}),
            2,
        ),
        tool_result("m1", 3),
    ];
    let shown = |under: &str| {
        check(
            &[
                user("go"),
                tool(&format!("Calling Hubdogs (2)…\n⎿  {under}")),
            ],
            &lines,
        )
    };
    let r = shown("\"kube_namespace:toolhub -\"request completed\"\"");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("\"kube_namespace:other -\"request completed\"\"").wrong,
        1
    );
    assert_eq!(shown("\"something never asked\"").wrong, 1);
}

#[test]
fn an_item_stamped_after_the_recording_ended_is_not_missing() {
    // A foreign or later session in the chain: its messages lie after the end of the recording.
    let lines = [
        typed("go", 1),
        assistant_text("first part is here", 2),
        typed("typed an hour after the recording", 4000),
        assistant_text("third part is here", 5),
    ];
    let r = check(
        &[
            user("go"),
            answer("first part is here"),
            answer("third part is here"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

fn ask_lines() -> Vec<String> {
    vec![
        typed("go", 1),
        tool_use(
            "q1",
            "AskUserQuestion",
            json!({"questions": [
                {"question": "Toolhub backend: which do you pick?", "header": "Backend", "multiSelect": false,
                 "options": [{"label": "Own HUBBED layer (Recommended)", "description": "d"}, {"label": "Keep as is", "description": "e"}]},
                {"question": "Push when (markers, optimize)?", "header": "Push", "multiSelect": false,
                 "options": [{"label": "Next recording", "description": "d"}, {"label": "Only manual", "description": "e"}]}
            ]}),
            2,
        ),
        tool_result_text("q1", "User declined to answer questions", 3),
    ]
}

#[test]
fn a_declined_question_row_pairs_by_its_questions_and_option_labels() {
    let shown = |row: &str| check(&[user("go"), tool(row)], &ask_lines());
    let full = "User declined to answer questions\n⎿  · Toolhub backend: which do you pick? (Own HUBBED layer (Recommended) / Keep as is)\n   · Push when (markers, optimize)? (Next recording /\n   Only manual)";
    let r = shown(full);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // Another question, another option, a missing question, an extra one.
    assert_eq!(
        shown(&full.replace("Keep as is", "Keep it")).wrong,
        1,
        "option"
    );
    assert_eq!(
        shown(&full.replace("Toolhub backend", "Hash backend")).wrong,
        1,
        "question"
    );
    let one = "User declined to answer questions\n⎿  · Toolhub backend: which do you pick? (Own HUBBED layer (Recommended) / Keep as is)";
    assert_eq!(shown(one).wrong, 1, "fewer questions");
    let more = format!("{full}\n   · Invented? (A / B)");
    assert_eq!(shown(&more).wrong, 1, "more questions");
}

fn agent_lines() -> Vec<String> {
    let agent = |id: &str, desc: &str, ty: &str, secs: i64| {
        tool_use(
            id,
            "Agent",
            json!({"description": desc, "subagent_type": ty, "prompt": "x"}),
            secs,
        )
    };
    vec![
        typed("go", 1),
        agent("a1", "Stage 1 prism module", "implementer", 2),
        agent("a2", "Stage 2 gadget v4", "implementer", 3),
        agent("a3", "Pair review zhub batch", "reviewer-pair", 4),
        tool_result("a1", 5),
        tool_result("a2", 5),
        tool_result("a3", 5),
    ]
}

#[test]
fn an_agent_tree_row_pairs_with_the_agent_calls_it_lists() {
    // One row of the call list: the other agents are not the subject here.
    let shown = |row: &str| {
        let mut r = check(&[user("go"), tool(row)], &agent_lines());
        r.problems.retain(|p| !p.starts_with("missing:"));
        r.missing = 0;
        r
    };
    let running = "Running 2 implementer agents…\n ├ Stage 1 prism module · 0 tool uses\n │ ⎿  Initializing…\n └ Stage 2 gadget v4 · 0 tool uses\n   ⎿  Initializing…";
    let r = shown(running);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // Mixed types name each agent as `type (description)`.
    let mixed = "Running 2 agents…\n ├ implementer (Stage 2 gadget v4)\n └ reviewer-pair (Pair review zhub batch) · 0 tool uses\n   ⎿  Initializing…";
    let r = check(
        &[user("go"), tool(mixed)],
        &[
            agent_lines()[0].clone(),
            agent_lines()[2].clone(),
            agent_lines()[3].clone(),
            agent_lines()[4].clone(),
            agent_lines()[5].clone(),
            agent_lines()[6].clone(),
        ],
    );
    assert_eq!(r.wrong, 0, "{}\n{:?}", r.line(), r.problems);
    // The finished form.
    let done = "2 implementer agents finished\n ├ Stage 1 prism module · 0 tool uses\n │ ⎿  Done\n └ Stage 2 gadget v4 · 0 tool uses\n   ⎿  Done";
    assert!(shown(done).ok());
    // Wrong count, wrong description, wrong type.
    assert_eq!(
        shown(&running.replace("Running 2", "Running 3")).wrong,
        1,
        "count"
    );
    assert_eq!(
        shown(&running.replace("Stage 2 gadget v4", "Stage 9 invented")).wrong,
        1,
        "description"
    );
    assert_eq!(
        shown(&mixed.replace("reviewer-pair (", "writer (")).wrong,
        1,
        "type"
    );
}

#[test]
fn an_agent_tree_row_without_listed_agents_pairs_with_nothing() {
    let shown = |row: &str| check(&[user("go"), tool(row)], &agent_lines());
    assert_eq!(shown("0 agents finished").wrong, 1, "zero agents");
    assert_eq!(shown("Running 0 agents…").wrong, 1, "zero agents running");
    // The head says 2, the tree lists 1.
    let short =
        "Running 2 implementer agents…\n └ Stage 1 prism module · 0 tool uses\n   ⎿  Initializing…";
    assert_eq!(shown(short).wrong, 1, "listed differs from N");
}

#[test]
fn an_agent_tree_head_names_the_type_of_every_call() {
    // The calls are reviewer-pair, the head says implementer.
    let calls = [
        typed("go", 1),
        tool_use(
            "a1",
            "Agent",
            json!({"description": "Pair review one", "subagent_type": "reviewer-pair"}),
            2,
        ),
        tool_use(
            "a2",
            "Agent",
            json!({"description": "Pair review two", "subagent_type": "reviewer-pair"}),
            3,
        ),
    ];
    let row = |head: &str| {
        format!("{head}\n ├ Pair review one · 0 tool uses\n └ Pair review two · 0 tool uses\n   ⎿  Initializing…")
    };
    let shown = |head: &str| check(&[user("go"), tool(&row(head))], &calls);
    assert_eq!(shown("Running 2 implementer agents…").wrong, 1);
    assert!(shown("Running 2 reviewer-pair agents…").ok());
    assert!(shown("Running 2 agents…").ok());
}

#[test]
fn a_declined_question_compares_the_spacing_inside_an_option() {
    let shown = |opt: &str| {
        let row = format!("User declined to answer questions\n⎿  · Toolhub backend: which do you pick? ({opt} / Keep as is)");
        check(&[user("go"), tool(&row)], &ask_lines_one())
    };
    assert!(shown("Own HUBBED layer (Recommended)").ok());
    assert_eq!(
        shown("OwnSTREAM layer (Recommended)").wrong,
        1,
        "space removed"
    );
    assert_eq!(
        shown("Own STREAMlayer (Recommended)").wrong,
        1,
        "space removed"
    );
}

fn ask_lines_one() -> Vec<String> {
    vec![
        typed("go", 1),
        tool_use(
            "q1",
            "AskUserQuestion",
            json!({"questions": [{"question": "Toolhub backend: which do you pick?", "header": "C", "multiSelect": false,
                "options": [{"label": "Own HUBBED layer (Recommended)", "description": "d"}, {"label": "Keep as is", "description": "e"}]}]}),
            2,
        ),
    ]
}

fn gap_text(text: &str) -> Entry {
    Entry::unclassified(0, 0, text)
}

#[test]
fn a_gap_that_is_an_earlier_version_of_a_later_turn_is_no_duplicate() {
    // Decision 52: the gap holds the start of the answer, the turn the whole of it, one transcript item.
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green now.", 2),
    ];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("The deploy finished and all"), Some(7)),
            with_block(
                answer("The deploy finished and all checks are green now."),
                Some(7),
            ),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 1);
}

#[test]
fn gap_with_different_text_is_duplicate() {
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green.", 2),
    ];
    // Same words in a different order are no prefix, it is a copy of the turn.
    let r = check(
        &[
            user("go"),
            gap_text("deploy The finished and all checks"),
            answer("The deploy finished and all checks are green."),
        ],
        &lines,
    );
    assert_eq!(r.earlier_version_gaps, 0, "{:?}", r.problems);
}

#[test]
fn a_user_prefix_gap_right_before_its_prompt_is_no_earlier_version_and_no_duplicate() {
    let lines = [typed("please fix the failing test in the parser", 1)];
    let r = check(
        &[
            gap_text("please fix the failing"),
            user("please fix the failing test in the parser"),
        ],
        &lines,
    );
    // Position and a prefix prove nothing for a prompt either (decisions 48 and 52): the gap
    // holds nothing and stays an unclassified gap of the check line.
    assert_eq!((r.earlier_version_gaps, r.queued_preview_gaps), (0, 0));
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.gaps.get("unclassified"), Some(&1), "{}", r.line());
}

#[test]
fn prefix_gap_after_its_turn_is_duplicate() {
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green now.", 2),
    ];
    let r = check(
        &[
            user("go"),
            answer("The deploy finished and all checks are green now."),
            gap_text("The deploy finished and all"),
        ],
        &lines,
    );
    assert_eq!(r.earlier_version_gaps, 0);
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn prefix_gap_of_other_item_is_duplicate() {
    // The gap is the start of a different transcript item, it is no version of this turn.
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green now.", 2),
        assistant_text("The deploy finished and all tests ran twice.", 3),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("The deploy finished and all tests"),
            answer("The deploy finished and all checks are green now."),
        ],
        &lines,
    );
    assert_eq!(r.earlier_version_gaps, 0, "{:?}", r.problems);
}

#[test]
fn a_queue_preview_gap_equal_to_a_later_user_turn_is_no_duplicate() {
    // Decision 54.
    let lines = [typed("go", 1), typed("do the other thing too", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("do the other thing too").queue_preview(),
            user("do the other thing too"),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.queued_preview_gaps, 1);
    // The same gap without the converter's mark is a duplicate of the turn.
    let plain = check(
        &[
            user("go"),
            gap_text("do the other thing too"),
            user("do the other thing too"),
        ],
        &lines,
    );
    assert_eq!(plain.queued_preview_gaps, 0);
    assert_eq!(plain.duplicates, 1, "{:?}", plain.problems);
}

#[test]
fn a_preview_gap_with_other_text_or_after_its_turn_is_a_duplicate() {
    let lines = [typed("go", 1), typed("do the other thing too", 2)];
    let after = check(
        &[
            user("go"),
            user("do the other thing too"),
            gap_text("do the other thing too"),
        ],
        &lines,
    );
    assert_eq!(after.queued_preview_gaps, 0);
    assert_eq!(after.duplicates, 1, "{:?}", after.problems);
}

#[test]
fn an_own_bash_row_whose_command_spans_rows_is_compared_over_all_its_rows() {
    // A heredoc: the head of the row is the first rows of the command, cut with `…`.
    let lines = [
        typed("go", 1),
        bash(
            "b1",
            "python3 - <<'EOF'\np='a.py'; s=load(q).dump()\nprint(s)\nEOF",
            2,
        ),
        tool_result("b1", 3),
        bash(
            "b2",
            "python3 - <<'EOF'\np='b.py'; s=load(q).dump()\nprint(s)\nEOF",
            4,
        ),
        tool_result("b2", 5),
    ];
    let shown = |name: &str| {
        let row = format!("Bash(python3 - <<'EOF'\n    p='{name}'; s=load(q).dump()…)\n⎿  3 lines");
        check(&[user("go"), tool(&row)], &lines)
    };
    let r = shown("b.py");
    assert_eq!((r.wrong, r.duplicates), (0, 0), "{:?}", r.problems);
    // The second row of the head decides: a file no call names is wrong.
    assert_eq!(shown("c.py").wrong, 1);
    // And the first row alone no longer pairs the row with every heredoc call.
    let both = check(
        &[
            user("go"),
            tool("Bash(python3 - <<'EOF'\n    p='b.py'; s=load(q).dump()…)\n⎿  x"),
            tool("Bash(python3 - <<'EOF'\n    p='a.py'; s=load(q).dump()…)\n⎿  y"),
        ],
        &lines,
    );
    assert_eq!(
        both.wrong + both.duplicates,
        1,
        "{}\n{:?}",
        both.line(),
        both.problems
    );
}

#[test]
fn a_row_break_inside_a_long_token_of_a_head_is_a_space_or_nothing() {
    let lines = [
        typed("go", 1),
        bash("b1", "f=/tmp/wf_848e211c-3f9/agent-a8f.jsonl; cat $f", 2),
        tool_result("b1", 3),
    ];
    let shown = |head: &str| check(&[user("go"), tool(&format!("Bash({head})\n⎿  x"))], &lines);
    // Wrapped in the middle of the token, and at the space.
    assert!(shown("f=/tmp/wf_848e21\n     1c-3f9/agent-a8f.jsonl; cat $f").ok());
    assert!(shown("f=/tmp/wf_848e211c-3f9/agent-a8f.jsonl;\n     cat $f").ok());
    // A changed character is not a row break.
    assert_eq!(
        shown("f=/tmp/wf_848e21\n     2c-3f9/agent-a8f.jsonl; cat $f").wrong,
        1
    );
}

#[test]
fn each_row_break_of_a_head_is_a_space_or_nothing_on_its_own() {
    let lines = [
        typed("go", 1),
        bash("b1", "glab-cf projects/x/merge_requests/30 -X PUT -F description=@$HOME/prod-storm/mr-large-upload.md", 2),
        tool_result("b1", 3),
    ];
    // One break at a space, the next one inside a token.
    let head = "glab-cf projects/x/merge_requests/30 -X\n     PUT -F description=@$HOME/prod-storm/\n     mr-large-uplo…";
    let r = check(
        &[user("go"), tool(&format!("Bash({head})\n⎿  updated"))],
        &lines,
    );
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
}

fn xorshift(seed: &mut u64, m: u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed % m
}

/// Rows of 1 to 3 of the pending calls, as the screen folds them.
fn flush_rows(
    seed: &mut u64,
    pending: &mut usize,
    rows: &mut Vec<Entry>,
    group_rows: &mut Vec<usize>,
) {
    while *pending > 0 {
        let c = (1 + xorshift(seed, 3) as usize).min(*pending);
        group_rows.push(rows.len());
        rows.push(tool(&format!(
            "Ran {c} shell command{}",
            if c == 1 { "" } else { "s" }
        )));
        *pending -= c;
    }
}

/// A random story of answers, shell calls and background notices, and the screen that draws it in
/// order: rows of 1 to 3 calls, a notice row where the notice ends, an answer row per answer.
fn random_story(seed: &mut u64) -> (Vec<String>, Vec<Entry>, Vec<usize>) {
    let mut lines = vec![typed("go", 1)];
    let mut rows = vec![user("go")];
    let mut group_rows: Vec<usize> = Vec::new();
    let mut pending = 0usize;
    let (mut calls, mut texts, mut notes) = (0, 0, 0);
    let steps = 6 + xorshift(seed, 8) as usize;
    for i in 0..=steps {
        let kind = if i == 0 || i == steps {
            0
        } else {
            xorshift(seed, 10)
        };
        let t = 10 + i as i64;
        if kind < 2 {
            flush_rows(seed, &mut pending, &mut rows, &mut group_rows);
            texts += 1;
            lines.push(assistant_text(&format!("Part number {texts} here."), t));
            rows.push(answer(&format!("Part number {texts} here.")));
        } else if kind < 8 {
            calls += 1;
            lines.push(bash(&format!("b{calls}"), &format!("make {calls}"), t));
            lines.push(tool_result(&format!("b{calls}"), t));
            pending += 1;
        } else {
            flush_rows(seed, &mut pending, &mut rows, &mut group_rows);
            notes += 1;
            lines.push(notification(
                &format!("Background command \"Job {notes}\" completed (exit code 0)"),
                t,
            ));
            rows.push(tool(&format!(
                "Background command \"Job {notes}\"\ncompleted (exit code 0)"
            )));
        }
    }
    (lines, rows, group_rows)
}

#[test]
fn a_screen_that_draws_the_story_in_order_is_right_and_any_change_to_its_group_rows_is_wrong() {
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    for case in 0..600 {
        let (lines, rows, group_rows) = random_story(&mut seed);
        let r = check(&rows, &lines);
        assert!(
            r.ok(),
            "case {case}: {:?}\\n{:?}",
            r.problems,
            rows.iter()
                .map(|e| e
                    .text()
                    .unwrap_or_default()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string())
                .collect::<Vec<_>>()
        );
        // Every group row in turn: one row too many before it, the row gone, its count one too
        // high and, for a row of two or more, one too low. None may pass.
        for &at in &group_rows {
            let count = rows[at]
                .text()
                .unwrap_or_default()
                .split(' ')
                .nth(1)
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1);
            let ran = |c: usize| {
                tool(&format!(
                    "Ran {c} shell command{}",
                    if c == 1 { "" } else { "s" }
                ))
            };
            let mut more = rows.clone();
            more.insert(at, ran(1));
            assert!(
                !check(&more, &lines).ok(),
                "case {case}: an extra row before {at} passed"
            );
            let mut fewer = rows.clone();
            fewer.remove(at);
            assert!(
                !check(&fewer, &lines).ok(),
                "case {case}: row {at} gone passed"
            );
            let mut higher = rows.clone();
            higher[at] = ran(count + 1);
            assert!(
                !check(&higher, &lines).ok(),
                "case {case}: row {at} one too high passed"
            );
            if count > 1 {
                let mut lower = rows.clone();
                lower[at] = ran(count - 1);
                assert!(
                    !check(&lower, &lines).ok(),
                    "case {case}: row {at} one too low passed"
                );
            }
        }
    }
}

#[test]
fn a_message_with_an_image_block_is_a_typed_message() {
    // Measured on 0to19ot: the text block and the image block are one message, it was dropped.
    let lines = [
        typed_with_image(
            "which cable i dont see where i create a new one? [Image #2]",
            1,
        ),
        typed_with_image("[Image #3]", 2),
    ];
    let r = check(
        &[
            user("which cable i dont see where i create a new one? [Image #2]"),
            user("[Image #3]"),
        ],
        &lines,
    );
    assert!(r.ok(), "{:?}", r.problems);
}

#[test]
fn an_image_placeholder_row_pairs_with_the_message_that_holds_it_not_with_any() {
    let lines = [typed("first thing", 1), typed("last thing", 2)];
    let r = check(&[user("first thing"), user("[Image #2]")], &lines);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn the_space_around_an_image_placeholder_may_differ_on_screen() {
    let lines = [typed_with_image(
        "same goes for the sliders [Image #3] it a mess",
        1,
    )];
    let r = check(
        &[user("same goes for the sliders[Image #3] it a mess")],
        &lines,
    );
    assert!(r.ok(), "{:?}", r.problems);
}

#[test]
fn a_long_token_wrapped_at_the_screen_width_joins_with_or_without_the_space() {
    // Catalogue C11: the row break inside `client_id` is drawn as a break, the join added a space.
    let lines = [typed("open the page with client_id=5 and read it", 1)];
    let wrapped = check(
        &[user("open the page with client_\nid=5 and read it")],
        &lines,
    );
    assert!(wrapped.ok(), "{:?}", wrapped.problems);
    let spaced = check(
        &[user("open the page with\nclient_id=5 and read it")],
        &lines,
    );
    assert!(spaced.ok(), "{:?}", spaced.problems);
    // Only at a break: a space inside a row is a difference.
    let inside = check(
        &[user("open the page with client_ id=5 and read it")],
        &lines,
    );
    assert_eq!(inside.wrong, 1, "{:?}", inside.problems);
    // And only a join, other letters are a different text.
    let other = check(
        &[user("open the page with client_\nxd=5 and read it")],
        &lines,
    );
    assert_eq!(other.wrong, 1, "{:?}", other.problems);
}

#[test]
fn a_slash_command_entry_that_starts_with_the_message_tag_is_typed() {
    // Catalogue C14, measured on 0to8p4v: `<command-message>toolhub</command-message>` comes first.
    let content = "<command-message>toolhub</command-message>\n<command-name>/toolhub</command-name>\n<command-args>keep it toolhub</command-args>";
    let lines = [typed("go", 1), typed(content, 2)];
    let r = check(&[user("go"), user("/toolhub keep it toolhub")], &lines);
    assert!(r.ok(), "{:?}", r.problems);
}

#[test]
fn a_raw_teammate_message_with_rows_after_the_ellipsis_still_pairs_by_its_first_row() {
    let body = "Another Claude session sent a message:\n<teammate-message teammate_id=\"toolhub-doc\" color=\"purple\">\n{\"type\":\"idle_notification\",\"from\":\"toolhub-doc\",\"idleReason\":\"available\"}\n</teammate-message>\ntools. In both, each side had only added bits";
    let lines = [typed("go", 1), typed(body, 2)];
    let drawn = "Another Claude session sent a message: <teammate-message teammate_id=\"toolhub-doc\" color=\"purple\"> {\"type\":\"idle_notification\",\"from\":\"toolhub-doc\"…\ntools. In both, each side had only added bits";
    let r = check(&[user("go"), user(drawn)], &lines);
    assert!(r.ok(), "{:?}", r.problems);
}

#[test]
fn send_message_and_list_agents_calls_are_never_drawn_so_they_are_not_missing() {
    // No `SendMessage(` or `ListAgents` row in any of the 716 archive casts (ADR 8, L8).
    let lines = [
        typed("go", 1),
        tool_use(
            "s1",
            "SendMessage",
            json!({"to": "builder", "message": "hold"}),
            2,
        ),
        tool_result("s1", 3),
        tool_use("l1", "ListAgents", json!({}), 4),
        tool_result("l1", 5),
        assistant_text("Done with the agents.", 6),
    ];
    let r = check(&[user("go"), answer("Done with the agents.")], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    // A call of another name is still missing.
    let lines = [
        typed("go", 1),
        tool_use("s1", "SendMessageLater", json!({"to": "builder"}), 2),
        tool_result("s1", 3),
        assistant_text("Done with the agents.", 6),
    ];
    let r = check(&[user("go"), answer("Done with the agents.")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn an_image_placeholder_needs_as_many_image_blocks_as_it_names() {
    // Pair review of L5: the placeholder was stripped from both sides, so a text-only message
    // matched `[Image #1] fix it` and a made-up placeholder passed.
    let with_image = [typed_with_image("fix it", 1)];
    let ok = check(&[user("[Image #1] fix it")], &with_image);
    assert!(ok.ok(), "{:?}", ok.problems);
    let text_only = [typed("fix it", 1)];
    let wrong = check(&[user("[Image #1] fix it")], &text_only);
    assert_eq!(wrong.wrong, 1, "{:?}", wrong.problems);
    // Two placeholders on screen, one image block in the message.
    let two = check(&[user("[Image #1] [Image #2] fix it")], &with_image);
    assert_eq!(two.wrong, 1, "{:?}", two.problems);
    // Whitespace elsewhere in the text still counts.
    let spaced = [typed_with_image("fix  it now", 1)];
    let r = check(&[user("[Image #1] fixit now")], &spaced);
    assert_eq!(r.wrong, 1, "{:?}", r.problems);
}

#[test]
fn rows_after_the_teammate_ellipsis_must_be_in_the_transcript_message() {
    let body = "Another Claude session sent a message:\n<teammate-message teammate_id=\"toolhub-doc\" color=\"purple\">\n{\"type\":\"idle_notification\",\"from\":\"toolhub-doc\",\"idleReason\":\"available\"}\n</teammate-message>\nthe rows after hold the end of the message";
    let lines = [typed("go", 1), typed(body, 2)];
    let head = "Another Claude session sent a message: <teammate-message teammate_id=\"toolhub-doc\" color=\"purple\"> {\"type\":\"idle_notification\",\"from\":\"toolhub-doc\"…";
    let ok = check(
        &[
            user("go"),
            user(&format!(
                "{head}\nthe rows after hold the end of the message"
            )),
        ],
        &lines,
    );
    assert!(ok.ok(), "{:?}", ok.problems);
    let made_up = check(
        &[user("go"), user(&format!("{head}\nrows that nobody wrote"))],
        &lines,
    );
    assert_eq!(made_up.wrong, 1, "{:?}", made_up.problems);
}

#[test]
fn a_queue_preview_gap_pairs_with_the_next_equal_message_not_the_one_already_matched() {
    // impl-boundaries: the same text typed twice a few seconds apart, the preview of the second
    // stands between the two turns.
    let lines = [typed("go", 1), typed("idk", 2), typed("idk", 5)];
    let r = check(
        &[
            user("go"),
            user("idk"),
            gap_text("idk").queue_preview(),
            user("idk"),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.queued_preview_gaps, 1);
    // Without a later equal message the gap is a duplicate of the turn before it.
    let once = [typed("go", 1), typed("idk", 2)];
    let r = check(
        &[user("go"), user("idk"), gap_text("idk").queue_preview()],
        &once,
    );
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

fn check_screen(entries: &[Entry], lines: &[String], screen: &str) -> CheckReport {
    agr::transcript::claude::check_against_full(
        entries,
        &lines.concat(),
        START_MS,
        END_MS,
        &[],
        screen,
    )
    .unwrap()
}

#[test]
fn an_item_from_before_the_recording_counts_when_its_text_was_on_screen() {
    // A resumed recording redraws old history: an old prompt the screen showed and the output lost.
    let lines = [
        typed("an old prompt the resume drew again", -100),
        typed("go", 1),
        assistant_text("first part is here", 2),
    ];
    let entries = [user("go"), answer("first part is here")];
    let drawn = check_screen(&entries, &lines, "an old prompt the resume drew again");
    assert_eq!(drawn.missing, 1, "{:?}", drawn.problems);
    assert_eq!(drawn.pre_start_unproven, 0);
    // Never on screen: not proven lost, counted as pre-start unproven instead.
    let never = check_screen(&entries, &lines, "something else entirely");
    assert_eq!(never.missing, 0, "{:?}", never.problems);
    assert_eq!(never.pre_start_unproven, 1);
}

#[test]
fn a_lost_notice_is_missing_and_a_drawn_one_is_not() {
    let lines = [
        typed("go", 1),
        notification(
            "Background command \"cargo test\" completed (exit code 0)",
            2,
        ),
        assistant_text("first part is here", 3),
    ];
    let lost = check(&[user("go"), answer("first part is here")], &lines);
    assert_eq!(lost.missing, 1, "{:?}", lost.problems);
    let drawn = check(
        &[
            user("go"),
            tool("Background command \"cargo test\" completed (exit code 0)"),
            answer("first part is here"),
        ],
        &lines,
    );
    assert_eq!(drawn.missing, 0, "{:?}", drawn.problems);
}

#[test]
fn a_usage_limit_notice_is_checkable_because_casts_draw_it() {
    // Architect: `Usage limit reached · continuing automatically at …` is a tool turn in 0toakjc and
    // `Compacted while idle` rows are drawn in 9 casts, so they are no blanket exclusion.
    let lines = [
        typed("go", 1),
        system_notice(
            "Usage limit reached · continuing automatically at 6:20pm · esc to cancel",
            2,
        ),
        system_notice("Compacted while idle, before the prompt cache expired", 3),
        assistant_text("first part is here", 4),
    ];
    let lost = check(&[user("go"), answer("first part is here")], &lines);
    assert_eq!(lost.missing, 2, "{:?}", lost.problems);
    let drawn = check(
        &[
            user("go"),
            tool("Usage limit reached · continuing automatically at 6:20pm · esc to cancel"),
            answer("first part is here"),
        ],
        &lines,
    );
    assert_eq!(drawn.missing, 1, "{:?}", drawn.problems);
}

#[test]
fn a_user_gap_that_is_the_start_of_the_next_prompt_is_no_earlier_version() {
    // A prompt that grew leaves its old text as a gap right before it, nothing proves it.
    let lines = [typed("please fix the failing test in the parser", 1)];
    let r = check(
        &[
            gap_text("please fix the failing"),
            user("please fix the failing test in the parser"),
        ],
        &lines,
    );
    // Position and a text prefix are no proof (decisions 48 and 52): the old text is no earlier
    // version, it holds nothing and stays an unclassified gap of the check line.
    assert_eq!(r.earlier_version_gaps, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.gaps.get("unclassified"), Some(&1), "{}", r.line());
    // Another turn stands between, so the text alone proves nothing.
    let lines = [
        typed("please fix the failing test in the parser", 1),
        typed("and then run everything", 2),
    ];
    let apart = check(
        &[
            gap_text("please fix the failing"),
            user("and then run everything"),
            user("please fix the failing test in the parser"),
        ],
        &lines,
    );
    assert_eq!(apart.earlier_version_gaps, 0, "{:?}", apart.problems);
    // Not a prefix at a word boundary.
    let lines = [typed("please fix the failing test in the parser", 1)];
    let cut = check(
        &[
            gap_text("please fix the fail"),
            user("please fix the failing test in the parser"),
        ],
        &lines,
    );
    assert_eq!(cut.earlier_version_gaps, 0, "{:?}", cut.problems);
}

#[test]
fn a_queue_preview_without_a_delivered_turn_is_found_in_the_transcript() {
    // impl-toolrows: a grey-only preview, no equal user turn in the output, the transcript has the
    // message. Its own number, neither missing nor wrong.
    let lines = [
        typed("go", 1),
        typed("also run the whole suite once more", 2),
    ];
    let found = check(
        &[
            user("go"),
            gap_text("also run the whole suite once more").queue_preview(),
        ],
        &lines,
    );
    assert_eq!(found.queued_preview_found, 1, "{:?}", found.problems);
    assert_eq!(
        (found.missing, found.duplicates),
        (0, 0),
        "{:?}",
        found.problems
    );
    // A cut preview (`…`) is the start of the message.
    let cut = check(
        &[user("go"), gap_text("also run the whole…").queue_preview()],
        &lines,
    );
    assert_eq!(cut.queued_preview_found, 1, "{:?}", cut.problems);
    // R.10.1a: the cut preview draws a share of the message, so it holds nothing and the message
    // counts as missing too (cause group "cut queue preview"). The found count is unchanged,
    // decision 54 is not reopened here.
    assert_eq!(cut.missing, 1, "{:?}", cut.problems);
    // In neither: the gap stays a visible gap and the message stays missing.
    let nowhere = check(
        &[user("go"), gap_text("text nobody typed").queue_preview()],
        &lines,
    );
    assert_eq!(nowhere.queued_preview_found, 0);
    assert_eq!(nowhere.missing, 1, "{:?}", nowhere.problems);
    // Without the converter's mark it is no preview.
    let plain = check(
        &[user("go"), gap_text("also run the whole suite once more")],
        &lines,
    );
    assert_eq!(plain.queued_preview_found, 0);
}

#[test]
fn a_redrawn_prompt_takes_the_old_copy_of_its_text_not_the_one_typed_after_the_resume() {
    // 0toboq4: the pasted prompt is in the transcript twice, as history from before the recording
    // and typed again 7 s after it started. The resumed history draws the old one.
    let text = "Created fresh repository and checked out the branch";
    let lines = [typed(text, -20), typed(text, 7)];
    let r = check(&[redrawn(TurnRole::User, text)], &lines);
    assert_eq!((r.wrong_flags, r.missing_flags), (0, 0), "{:?}", r.problems);
    // A turn that is not redrawn is the new one.
    let new = check(&[user(text)], &lines);
    assert_eq!(
        (new.wrong_flags, new.missing_flags),
        (0, 0),
        "{:?}",
        new.problems
    );
}

#[test]
fn a_queued_copy_of_a_typed_prompt_is_not_a_second_screen_event() {
    // impl-diag, 0toboo3: the text is in the transcript as a queued message and again as the typed
    // one that absorbed it, the screen draws it once.
    let text = "Not verified at all: a replication of the scale finding is still open";
    let lines = [typed("go", 1), queued(text, 2), typed(text, 40)];
    let r = check(&[user("go"), user(text)], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert!(r.ok(), "{:?}", r.problems);
    // The same text typed twice by hand is two messages: the second one is missing when drawn once.
    let twice = [typed("go", 1), typed(text, 2), typed(text, 40)];
    let r = check(&[user("go"), user(text)], &twice);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_short_pre_start_head_is_on_screen_only_as_a_whole_row() {
    // Pair review: `continue` is a substring of any screen, only a whole drawn row proves it.
    let lines = [
        typed("continue", -100),
        typed("go", 1),
        assistant_text("first part is here", 2),
    ];
    let entries = [user("go"), answer("first part is here")];
    let row = check_screen(&entries, &lines, "some row\n❯ continue\nother row");
    assert_eq!(row.missing, 1, "{:?}", row.problems);
    assert_eq!(row.pre_start_unproven, 0);
    // Only inside another row: not proven, so not missing but pre-start unproven.
    let inside = check_screen(&entries, &lines, "I will continue with the plan later");
    assert_eq!(inside.missing, 0, "{:?}", inside.problems);
    assert_eq!(inside.pre_start_unproven, 1);
}

#[test]
fn a_short_redrawn_prompt_found_as_a_whole_drawn_row_counts_as_missing() {
    // Architect decision: every pre-start item needs on-screen proof, inside a redraw burst too.
    let lines = [
        typed("first old prompt of the history", -300),
        typed("yes", -200),
        typed("second old prompt of the history", -100),
        typed("go", 1),
    ];
    let entries = [
        redrawn(TurnRole::User, "first old prompt of the history"),
        redrawn(TurnRole::User, "second old prompt of the history"),
        user("go"),
    ];
    let r = check_screen(&entries, &lines, "first old prompt of the history\n❯ yes\n");
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert_eq!(r.pre_start_unproven, 0);
}

#[test]
fn a_short_earlier_prompt_with_no_drawn_row_is_pre_start_unproven() {
    // No whole row proves it, inside a redraw burst or not: unproven, never missing, never dropped.
    let lines = [
        typed("first old prompt of the history", -300),
        typed("yes", -200),
        typed("second old prompt of the history", -100),
        typed("go", 1),
    ];
    let entries = [
        redrawn(TurnRole::User, "first old prompt of the history"),
        redrawn(TurnRole::User, "second old prompt of the history"),
        user("go"),
    ];
    let burst = check_screen(&entries, &lines, "yes, and more on this row");
    assert_eq!(burst.missing, 0, "{:?}", burst.problems);
    assert_eq!(burst.pre_start_unproven, 1);
    let outside = check_screen(&[user("go")], &[typed("yes", -200), typed("go", 1)], "");
    assert_eq!(outside.missing, 0, "{:?}", outside.problems);
    assert_eq!(outside.pre_start_unproven, 1);
    assert!(
        outside.line().contains("pre-start-unproven 1"),
        "{}",
        outside.line()
    );
}

#[test]
fn coverage_says_missing_for_a_pre_start_item_on_screen_and_unproven_otherwise() {
    let lines = [
        typed("an old prompt the resume drew again", -100),
        typed("another old prompt the screen never drew", -90),
        typed("go", 1),
    ];
    let r = check_screen(&[user("go")], &lines, "an old prompt the resume drew again");
    let reason = |what: &str| -> String {
        let l = r.coverage.iter().find(|l| l.contains(what)).unwrap();
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        v["reason"].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(reason("resume drew again"), "missing");
    assert_eq!(reason("never drew"), "before_recording_unproven");
}

#[test]
fn a_never_drawn_kind_counts_again_in_a_recording_that_drew_it() {
    // Measured over the 716 casts: `[Request interrupted by user]` is drawn 41 times in 15 casts,
    // `ListAgents` in 1. The exclusion holds only for a recording whose screen shows no such row.
    let lines = [
        typed("go", 1),
        assistant_text("first part is here", 2),
        typed("[Request interrupted by user]", 3),
        tool_use("l1", "ListAgents", json!({}), 4),
        tool_result("l1", 5),
        assistant_text("third part is here", 6),
    ];
    let entries = [
        user("go"),
        answer("first part is here"),
        answer("third part is here"),
    ];
    let silent = check_screen(&entries, &lines, "some row");
    assert_eq!(silent.missing, 0, "{:?}", silent.problems);
    let drawn = check_screen(
        &entries,
        &lines,
        "⎿ [Request interrupted by user]\nListAgents(",
    );
    assert_eq!(drawn.missing, 2, "{:?}", drawn.problems);
}

#[test]
fn coverage_says_for_every_item_whether_a_turn_a_gap_or_nothing_holds_it() {
    let lines = [
        typed("go", 1),
        assistant_text("Told you.", 2),
        bash("b1", "make first", 3),
        bash("b2", "make second", 4),
        bash("b3", "make third", 5),
        tool_result("b1", 6),
        tool_result("b2", 6),
        tool_result("b3", 6),
    ];
    let rows = [
        user("go"),
        answer("Told you."),
        tool("Ran 1 shell command"),
        gap_text("Bash(make second)"),
    ];
    let r = check(&rows, &lines);
    let line = |what: &str| {
        r.coverage
            .iter()
            .find(|l| l.contains(what))
            .unwrap_or_else(|| panic!("no coverage line for {what}: {:?}", r.coverage))
            .clone()
    };
    let field = |l: &str, key: &str| {
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        v[key].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(field(&line("go"), "how"), "turn");
    assert_eq!(field(&line("told you"), "how"), "turn");
    assert_eq!(field(&line("make first"), "how"), "turn");
    assert_eq!(field(&line("make second"), "how"), "gap");
    assert_eq!(field(&line("make third"), "how"), "none");
    // The group row paired in this run, so the calls are folded.
    assert_eq!(field(&line("make third"), "kind"), "call");
    assert!(line("make third").contains("\"fold\":true"));
    // The report itself does not change with the dump.
    assert!(!r.ok());
}

#[test]
fn coverage_holds_items_the_missing_rule_leaves_out_with_the_reason() {
    // Every item of the transcript has a line. Those in no turn and no gap say why: the missing
    // rule leaves them out (never drawn, folded in a run, before or after the recording) or they
    // are simply missing.
    let lines = [
        typed("old prompt", -50),
        bash("b0", "make before", -40),
        tool_result("b0", -39),
        typed("go", 1),
        typed("[Request interrupted by user]", 2),
        bash("b1", "make first", 3),
        bash("b2", "make second", 4),
        tool_result("b1", 5),
        tool_result("b2", 5),
        assistant_text("Plain answer.", 6),
        assistant_text("Lost answer.", 7),
        bash("b9", "make after", 1_000_000),
        tool_result("b9", 1_000_001),
    ];
    let rows = [
        user("go"),
        tool("Ran 1 shell command"),
        answer("Plain answer."),
    ];
    let r = check(&rows, &lines);
    let reason = |what: &str| -> (String, String) {
        let l = r
            .coverage
            .iter()
            .find(|l| l.contains(what))
            .unwrap_or_else(|| panic!("no coverage line for {what}: {:?}", r.coverage));
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        (
            v["how"].as_str().unwrap_or_default().to_string(),
            v["reason"].as_str().unwrap_or_default().to_string(),
        )
    };
    assert_eq!(
        reason("old prompt"),
        ("none".into(), "before_recording_unproven".into())
    );
    assert_eq!(
        reason("make before"),
        ("none".into(), "before_recording_unproven".into())
    );
    assert_eq!(
        reason("Request interrupted"),
        ("none".into(), "never_drawn".into())
    );
    assert_eq!(reason("make first"), ("turn".into(), String::new()));
    assert_eq!(reason("make second"), ("none".into(), "folded".into()));
    assert_eq!(reason("lost answer"), ("none".into(), "missing".into()));
    assert_eq!(
        reason("make after"),
        ("none".into(), "after_recording".into())
    );
}

#[test]
fn coverage_files_every_pre_start_item_as_unproven_whatever_its_position() {
    // A pre-start stamp alone does not prove the item was never on screen: before the first
    // matched turn, after it, or with no turn matched at all, the gauge counts possible loss.
    let lines = [
        typed("old prompt", -50),
        typed("go", 1),
        assistant_text("Plain answer.", 2),
        assistant_text("Stamped early answer.", -3),
    ];
    let reason_in = |r: &CheckReport, what: &str| -> String {
        let l = r
            .coverage
            .iter()
            .find(|l| l.contains(what))
            .unwrap_or_else(|| panic!("no coverage line for {what}: {:?}", r.coverage));
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        v["reason"].as_str().unwrap_or_default().to_string()
    };
    let r = check(&[user("go"), answer("Plain answer.")], &lines);
    assert_eq!(reason_in(&r, "old prompt"), "before_recording_unproven");
    assert_eq!(reason_in(&r, "early answer"), "before_recording_unproven");
    // No turn matches at all.
    let none = check(&[user("something else")], &lines);
    assert_eq!(reason_in(&none, "old prompt"), "before_recording_unproven");
    assert_eq!(
        reason_in(&none, "early answer"),
        "before_recording_unproven"
    );
}

#[test]
fn a_running_row_gap_of_the_call_a_later_group_row_pairs_is_an_earlier_version() {
    // Decision 52 extended: a running label with its shown command is the earlier version of the
    // finished group row that folds the same call. The call is the key, not the text.
    let lines = [
        typed("go", 1),
        bash("b1", "make first", 2),
        tool_result("b1", 3),
    ];
    let running = "Building the first target · 5s\n⎿  $ make first";
    let r = check(
        &[
            user("go"),
            with_block(gap_text(running).running_version(), Some(7)),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 1, "{:?}", r.problems);
    // A running group label without a command is the same.
    let group = check(
        &[
            user("go"),
            with_block(
                gap_text("Running 1 shell command…\n⎿  $ make first").running_version(),
                Some(7),
            ),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &lines,
    );
    assert_eq!(group.duplicates, 0, "{:?}", group.problems);
    assert_eq!(group.earlier_version_gaps, 1, "{:?}", group.problems);
}

#[test]
fn a_gap_that_is_no_running_row_or_names_another_call_stays_counted() {
    let lines = [
        typed("go", 1),
        bash("b1", "make first", 2),
        bash("b2", "make second", 3),
        tool_result("b1", 4),
        tool_result("b2", 4),
    ];
    // The same call, but the gap is the text of a finished own row, not a running row.
    let finished = check(
        &[
            user("go"),
            gap_text("Bash(make first)"),
            tool("Ran 2 shell commands"),
        ],
        &lines,
    );
    assert_eq!(finished.earlier_version_gaps, 0, "{:?}", finished.problems);
    assert_eq!(finished.duplicates, 1, "{:?}", finished.problems);
    // A running gap of the second call, the group row folds only the first: no explanation.
    let other = check(
        &[
            user("go"),
            gap_text("Building the second target · 5s\n⎿  $ make second").running_version(),
            tool("Ran 1 shell command"),
        ],
        &lines,
    );
    assert_eq!(other.earlier_version_gaps, 0, "{:?}", other.problems);
}

#[test]
fn a_finished_gap_of_the_same_call_with_its_output_is_a_duplicate_not_an_earlier_version() {
    // The text shape `⎿ $ cmd` is also a finished row with its output. Only the mark the
    // converter sets on a replaced running row makes a gap an earlier version.
    let lines = [
        typed("go", 1),
        bash("b1", "make first", 2),
        tool_result("b1", 3),
    ];
    let finished = "Building the first target\n⎿  $ make first\n⎿  done";
    let r = check(
        &[user("go"), gap_text(finished), tool("Ran 1 shell command")],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
    assert_eq!(r.earlier_version_gaps, 0, "{:?}", r.problems);
}

#[test]
fn a_single_clause_label_with_calling_or_writing_is_no_group_row() {
    // `Writing the report…` has no count and `Calling it a day…` names no MCP server (a server
    // is one word or title-cased words like `Claude Docs`): they are labels of a shell command
    // like any other verb, paired by the command under them.
    let lines = [typed("go", 1), bash("b1", "ls", 2)];
    for label in [
        "Drafting the report…",
        "Writing the report…",
        "Calling it a day…",
        "Calling the API…",
        "Calling tests…",
    ] {
        let row = format!("{label}\n⎿  $ ls");
        let r = check(&[user("go"), tool(&row)], &lines);
        assert!(r.ok(), "{label}: {}\n{:?}", r.line(), r.problems);
    }
}

#[test]
fn a_one_word_calling_row_is_a_group_row_only_with_an_mcp_call_of_that_server() {
    let lines = [
        typed("go", 1),
        tool_use("m1", "mcp__toolhub__search", json!({"q": "a"}), 2),
        tool_result("m1", 3),
    ];
    let r = check(&[user("go"), tool("Calling toolhub…")], &lines);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    // `tests` is no server of the transcript, the row is a label and a made-up one.
    assert_eq!(
        check(&[user("go"), tool("Calling tests…")], &lines).wrong,
        1
    );
}

#[test]
fn a_group_gap_with_no_row_under_it_covers_no_item() {
    // fix/empty-gap RED 1: a gap whose whole text is a group head with no `⎿` row under it must
    // not cover the transcript item, at any distance. Today `under_fits` lets the gap take the
    // first free window of the same count, so the call below counts as covered and `missing` stays
    // 0. The old holder is the gap itself, there is no replacement holder, so the call must rise
    // to missing.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
        bash("b2", "echo two", 4),
        tool_result("b2", 5),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command"),
            tool("Bash(echo two)\n⎿  two"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert!(
        r.problems.iter().any(|p| p.starts_with("missing: call")),
        "{}",
        r.line()
    );
    assert!(!r.problems.iter().any(|p| p.starts_with("duplicate")));
}

#[test]
fn a_group_gap_with_no_row_under_it_covers_no_after_recording_item() {
    // fix/empty-gap RED 2: same shape, but the call lies after the recording end, so without the
    // hold it is left out as after-recording, never counted into missing.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
        bash("b2", "echo two", 9_000),
        tool_result("b2", 9_001),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command"),
            tool("Bash(echo one)\n⎿  one"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(
        *r.missing_excluded.get("after-recording").unwrap_or(&0),
        1,
        "{}",
        r.line()
    );
    assert!(
        !r.problems.iter().any(|p| p.starts_with("missing: call")),
        "{}",
        r.line()
    );
}

#[test]
fn a_group_gap_with_a_command_under_it_still_covers_its_run() {
    // Guard for the shape: a group gap whose `⎿` row holds a real command of the window keeps
    // covering it, the refusal is only for the empty under-text.
    let lines = [
        typed("go", 1),
        bash_in(
            "b1",
            "cd /work/repo; cargo test --lib 2>&1 | tail -3",
            "/work/repo",
            2,
        ),
        tool_result("b1", 3),
    ];
    let r = check(
        &[
            user("go"),
            gap_text(
                "Running 1 shell command…\n⎿  $ cd /work/repo; cargo test --lib 2>&1 | tail -3",
            ),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
}

#[test]
fn a_bare_tool_turn_of_the_group_shape_is_unchanged() {
    // Guard for the path: the refusal sits in the gap path only, a bare Tool turn of the same
    // empty group shape keeps its old behaviour.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
    ];
    let r = check(&[user("go"), tool("Ran 1 shell command")], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
}

#[test]
fn an_indented_corner_row_is_not_an_empty_group_gap() {
    // fix/empty-gap RED: a group gap whose command sits under an indented corner (`⎿` after
    // spaces) carries a real payload, it keeps its candidates and is not refused like a bare
    // head. On the parent the indented corner escapes the `\n⎿` split, so the refusal fires.
    let lines = [
        typed("go", 1),
        bash_in(
            "b1",
            "cd /work/repo; cargo test --lib 2>&1 | tail -3",
            "/work/repo",
            2,
        ),
        tool_result("b1", 3),
    ];
    let r = check(
        &[
            user("go"),
            gap_text(
                "Running 1 shell command…\n  ⎿  $ cd /work/repo; cargo test --lib 2>&1 | tail -3",
            ),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command\n  ⎿  $ cd /work/repo; cargo test --lib 2>&1 | tail -3"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
}

#[test]
fn a_group_gap_with_a_blank_corner_covers_no_item() {
    // fix/empty-gap RED: a corner whose payload is blank or only the ellipsis chrome is the
    // declared empty shape, refused like the bare head.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
        bash("b2", "echo two", 4),
        tool_result("b2", 5),
    ];
    for row in ["Ran 1 shell command\n⎿  ", "Ran 1 shell command\n⎿  …"] {
        let r = check(
            &[user("go"), gap_text(row), tool("Bash(echo two)\n⎿  two")],
            &lines,
        );
        assert_eq!(r.missing, 1, "{} {:?}", row, r.problems);
        assert!(
            !r.problems.iter().any(|p| p.starts_with("duplicate")),
            "{} {}",
            row,
            r.line()
        );
    }
}

#[test]
fn a_multiline_gap_with_only_side_chrome_after_the_head_is_refused() {
    // fix/empty-gap RED: extra rows that are grey side hints or notices draw no call, the gap is
    // the declared empty shape and covers nothing (measured shapes: the effort hint, the
    // clipboard notice).
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
        bash("b2", "echo two", 4),
        tool_result("b2", 5),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command\n                        ◐ medium · /effort"),
            tool("Bash(echo two)\n⎿  two"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert!(
        !r.problems.iter().any(|p| p.starts_with("duplicate")),
        "{}",
        r.line()
    );
}

#[test]
fn a_corner_behind_chrome_rows_still_counts_as_payload() {
    // fix/empty-gap RED: a real command under a corner that sits behind a chrome row (a blank
    // line, a side hint) is a payload, the gap is not the empty shape.
    let lines = [
        typed("go", 1),
        bash_in(
            "b1",
            "cd /work/repo; cargo test --lib 2>&1 | tail -3",
            "/work/repo",
            2,
        ),
        tool_result("b1", 3),
        bash("b2", "echo two", 4),
        tool_result("b2", 5),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command\n\n                        ◐ medium · /effort\n⎿  $ cd /work/repo; cargo test --lib 2>&1 | tail -3"),
            tool("Bash(echo two)\n⎿  two"),
        ],
        &lines,
    );
    // The gap keeps its tool candidates and covers b1, the turn covers b2.
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert!(
        !r.problems.iter().any(|p| p.starts_with("duplicate")),
        "{}",
        r.line()
    );
    // The chrome-skipping scan finds the corner, so the payload is real and the gap is not
    // refused: it keeps the tool candidates and pairs the call its command names.
    let r = check(
        &[
            user("go"),
            gap_text("Running 1 shell command…\n\n   ◐ medium · /effort\n  ⎿  $ cd /work/repo; cargo test --lib 2>&1 | tail -3"),
            tool("Bash(echo two)\n⎿  two"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
}

#[test]
fn a_bare_group_head_takes_no_answer_from_before_the_recording() {
    // fix/empty-gap RED: a bare tool head draws no answer. The answer fit is an in-order word
    // match, so `Read 1 file` fits an older answer that has the three words apart. The answer
    // lies before the recording and was never on screen: it stays pre-start unproven.
    let lines = [
        assistant_text("I read the notes, 1 config file was enough to start", -100),
        typed("go", 1),
    ];
    let entries = [user("go"), gap_text("Read 1 file")];
    let r = check_screen(&entries, &lines, "something else entirely");
    assert_eq!(r.pre_start_unproven, 1, "{}", r.line());
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_bare_group_head_still_takes_a_typed_message_of_its_words() {
    // fix/empty-gap guard, passes on parent: the refusal leaves user and queue candidates alone,
    // a typed message drawn as a gap still pairs.
    let lines = [typed("go", 1), typed("Read 1 file", 2)];
    let r = check(&[user("go"), gap_text("Read 1 file")], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_tool_turn_with_an_indented_corner_keeps_its_base_fit() {
    // fix/empty-gap guard, passes on parent: under_fits keeps its base form on normal Tool turns.
    // The base reads only a column-0 corner, so an indented command under a group row fits any
    // window and the row pairs its run.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
    ];
    let r = check(
        &[user("go"), tool("Ran 1 shell command\n  ⎿  $ echo other")],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.wrong, 0, "{}", r.line());
}

#[test]
fn a_corner_behind_the_jump_to_bottom_hint_still_counts_as_payload() {
    // fix/empty-gap RED: `Jump to bottom (click)` is chrome, the corner scan skips it.
    let lines = [
        typed("go", 1),
        bash("b1", "echo one", 2),
        tool_result("b1", 3),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("Ran 1 shell command\n      Jump to bottom (click)\n⎿  $ echo one"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

// R.10.1a gap-whole: a gap holds an item only when its text holds the whole item, word-whole and
// in order. A gap that draws only a share of the item's words holds nothing. Synthetic text, the
// shapes of the review-labels-o-f rows.

const LONG_ANSWER: &str =
    "Packing the two fixes now and then shipping the crate so the review can start on it today";

#[test]
fn a_description_label_takes_no_answer_it_draws_a_share_of() {
    // RED a: 5 of 18 answer words, in order, never the whole answer. Made-up words.
    let lines = [typed("go", 1), assistant_text(LONG_ANSWER, 2)];
    let r = check(
        &[user("go"), gap_text("Packing and shipping the crate")],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_writing_memory_row_takes_no_answer() {
    // RED b: the memory row draws three words the answer has apart.
    let lines = [
        typed("go", 1),
        assistant_text("Writing it down: 1 note per memory file, as agreed", 2),
    ];
    let r = check(&[user("go"), gap_text("Writing 1 memory…")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn an_agent_row_takes_no_answer() {
    // RED c: an agent row whose type and description words sit apart in the answer.
    let lines = [
        typed("go", 1),
        assistant_text(
            "The planner looked at the cache layer and its storage, a rework is not needed",
            2,
        ),
    ];
    let r = check(
        &[user("go"), gap_text("planner(Cache layer storage rework)")],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_resets_row_takes_no_spend_limit_answer() {
    // RED d: the limit row draws the tail of the answer only.
    let lines = [
        typed("go", 1),
        assistant_text(
            "You have reached the spend limit for this plan, it renews 7:45am (Asia/Tokyo)",
            2,
        ),
    ];
    let r = check(
        &[user("go"), gap_text("renews 7:45am (Asia/Tokyo)")],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_long_gap_with_the_words_of_a_short_answer_spread_over_it_holds_nothing() {
    // Guard e, passes on parent: today's fit already needs every drawn word in the answer, in the
    // prose and the table branch, so a long gap never fits a 2-word answer.
    let lines = [typed("go", 1), assistant_text("All done", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("All of the checks ran and the build is done"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_gap_that_copies_part_of_a_paired_answer_is_still_a_duplicate() {
    // Guard f, passes on parent: the duplicate count keeps today's fit.
    let lines = [typed("go", 1), assistant_text(LONG_ANSWER, 2)];
    let r = check(
        &[
            user("go"),
            answer(LONG_ANSWER),
            gap_text("shipping the crate so the review can start"),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{}", r.line());
    assert!(
        r.problems
            .iter()
            .any(|p| p.starts_with("gap duplicates a turn")),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_box_table_answer_drawn_whole_in_a_gap_still_holds() {
    // Guard g, passes on parent: the box rows read in the markdown order, the whole answer is there.
    let part = "| Name | Value |\n|---|---|\n| one | 1 |\n| two | 2 |";
    let lines = [typed("go", 1), assistant_text(part, 2)];
    let screen = "┌──────┬───────┐\n│ Name │ Value │\n├──────┼───────┤\n│ one  │ 1     │\n│ two  │ 2     │\n└──────┴───────┘";
    let r = check(&[user("go"), gap_text(screen)], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_gap_with_a_whole_short_answer_still_holds_it() {
    // Guard h, passes on parent.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(&[user("go"), gap_text("All checks pass.")], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_tail_copy_in_a_gap_before_its_turn_is_still_a_duplicate_of_a_gap() {
    // RED j as a guard of the kept `gap_texts` push: the tail copy holds nothing on the head, and
    // the turn that pairs the answer still counts the gap as `duplicate of a gap`.
    let lines = [typed("go", 1), assistant_text(LONG_ANSWER, 2)];
    let r = check(
        &[
            user("go"),
            gap_text("shipping the crate so the review can start on it today"),
            answer(LONG_ANSWER),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{}", r.line());
    assert!(
        r.problems
            .iter()
            .any(|p| p.starts_with("duplicate of a gap")),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_prefix_copy_in_a_gap_before_its_turn_stays_an_earlier_version() {
    // Guard, passes on parent: a prefix copy is an earlier version, unchanged by gap-whole.
    let lines = [typed("go", 1), assistant_text(LONG_ANSWER, 2)];
    let r = check(
        &[
            user("go"),
            with_block(
                gap_text("Packing the two fixes now and then shipping"),
                Some(7),
            ),
            with_block(answer(LONG_ANSWER), Some(7)),
        ],
        &lines,
    );
    assert_eq!(r.earlier_version_gaps, 1, "{}", r.line());
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
}

#[test]
fn a_gap_that_draws_one_row_of_a_table_answer_holds_nothing() {
    // R.10.1a, the table branch (`anywhere`): one row of the table is a share of the answer.
    let part = "| Name | Value |\n|---|---|\n| one | 1 |\n| two | 2 |";
    let lines = [typed("go", 1), assistant_text(part, 2)];
    let r = check(&[user("go"), gap_text("│ two  │ 2     │")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_pasted_text_placeholder_gap_holds_no_typed_message() {
    // R.10.1a, the user path: the placeholder draws none of the message's words.
    let long = "line one of the paste\nline two of the paste\nline three of the paste";
    let lines = [typed("go", 1), typed(long, 2)];
    let r = check(&[user("go"), gap_text("[Pasted text #1 +3 lines]")], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_whole_answer_with_a_word_broken_at_the_width_still_holds() {
    // Guard: the broken word is joined from its pieces, the run stays whole.
    let lines = [
        typed("go", 1),
        assistant_text("the configuration loader reads every file", 2),
    ];
    let gap = "the configuration lo\nader reads every file";
    let r = agr::transcript::claude::check_against_full(
        &[user("go"), gap_text(gap)],
        &lines.concat(),
        START_MS,
        END_MS,
        &[22],
        "",
    )
    .unwrap();
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_gap_that_draws_a_whole_answer_with_a_fenced_block_still_holds_it() {
    // R.10.1a fence fix RED: the screen draws the block without the fence and its info string,
    // so the language word is never drawn. The whole answer is in the gap, it holds.
    let part = "Run this first:\n```bash\nls -la build\n```\nthen check the size.";
    let lines = [typed("go", 1), assistant_text(part, 2)];
    let gap = "Run this first:\n\n  ls -la build\n\nthen check the size.";
    let r = check(&[user("go"), gap_text(gap)], &lines);
    assert_eq!(r.missing, 0, "{:?}", r.problems);
}

#[test]
fn a_user_queue_preview_gap_never_holds_an_answer() {
    // R.10.1a: a queue preview is the grey copy of a typed message, it never draws an answer, even
    // when its words are a whole answer. The hold is refused, the answer counts as missing.
    let lines = [typed("go", 1), assistant_text("done", 2)];
    let r = check(&[user("go"), gap_text("done").queue_preview()], &lines);
    assert_eq!(r.missing, 1, "{:?}", r.problems);
}

#[test]
fn a_bold_mark_the_screen_removes_does_not_make_a_prompt_unpaired() {
    // Step 3 C3(c) RED: the screen draws `**Open question**` as bold text without the marks.
    let lines = [
        typed("go", 1),
        typed(">**Open question**: is it `a` or b?", 2),
    ];
    let shown = |text: &str| check(&[user("go"), user(text)], &lines);
    let r = shown(">Open question: is it a or b?");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(shown(">Open answer: is it a or b?").wrong, 1);
    // A single star the user typed stays text, the screen keeps it.
    let lines = [typed("go", 1), typed("2*3 and 4*5", 2)];
    let r = check(&[user("go"), user("2*3 and 4*5")], &lines);
    assert!(r.ok(), "{:?}", r.problems);
    assert_eq!(check(&[user("go"), user("23 and 45")], &lines).wrong, 1);
}

#[test]
fn a_stopped_agent_sentence_is_a_prompt_row_of_the_queued_task_notification() {
    // Step 3 C4 RED: a plain task-notification sentence is drawn as a user row.
    let lines = [
        typed("go", 1),
        queued_notice(
            "Background agent \"Rewrite it short\" was stopped by the user.",
            2,
        ),
    ];
    let shown = |text: &str| check(&[user("go"), user(text)], &lines);
    let r = shown("Background agent \"Rewrite it short\" was stopped by the user.");
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("Background agent \"Rewrite it long\" was stopped by the user.").wrong,
        1
    );
}

#[test]
fn a_hook_timeout_note_under_a_background_command_row_is_chrome_of_the_row() {
    // Step 3 C4 RED: the note is drawn under the notification by the harness, no transcript text.
    let lines = [
        typed("go", 1),
        notification(
            "Background command \"Run the checks\" completed (exit code 0)",
            2,
        ),
    ];
    let shown = |under: &str| {
        let row =
            format!("Background command \"Run the checks\" completed (exit code 0)\n⎿  {under}");
        check(&[user("go"), tool(&row)], &lines)
    };
    let note = "UserPromptSubmit hook [Tracking mode...] timed out after 5s — output discarded. Raise the hook's \"timeout\" to allow more time.";
    let r = shown(note);
    assert!(r.ok(), "{}\n{:?}", r.line(), r.problems);
    assert_eq!(
        shown("The checks all passed and nothing was left over").wrong,
        1
    );
    assert_eq!(
        shown("UserPromptSubmit hook [Tracking mode...] timed out after 5s").wrong,
        1
    );
}

#[test]
fn a_spend_limit_line_under_a_teammate_row_needs_the_limit_text_in_the_transcript() {
    // Step 3 C4 RED: the limit text is a synthetic answer of the transcript, drawn as a result row.
    let result = "Position B is written and I wait for the other architect to answer me.";
    let row = format!("Teammate @architect-b finished\n{result}\n⎿  {LIMIT}");
    let with = [
        typed("go", 1),
        teammate_idle("architect-b", result, 2),
        assistant_text(LIMIT, 3),
    ];
    let r = check(&[user("go"), tool(&row)], &with);
    assert_eq!((r.wrong, r.duplicates), (0, 0), "{:?}", r.problems);
    let without = [typed("go", 1), teammate_idle("architect-b", result, 2)];
    assert_eq!(check(&[user("go"), tool(&row)], &without).wrong, 1);
    // Only the whole text of the answer, never its start (architect-5 limit 1).
    let cut = format!("Teammate @architect-b finished\n{result}\n⎿  You've hit your individual spend limit and more words");
    assert_eq!(check(&[user("go"), tool(&cut)], &with).wrong, 1);
}

#[test]
fn a_spend_limit_line_pairs_only_with_the_answer_that_follows_its_own_notice() {
    // Group N rule 4 identity RED (architect-5): the same limit text from an earlier event is
    // another event, the answer right after the notice is the one the row shows.
    let result = "Position B is written and I wait for the other architect to answer me.";
    let later = "The second note is written and I wait for the other architect to read it.";
    let row = |r: &str| format!("Teammate @architect-b finished\n{r}\n⎿  {LIMIT}");
    let own = [
        typed("go", 1),
        teammate_idle("architect-b", result, 2),
        assistant_text(LIMIT, 3),
        teammate_idle("architect-b", later, 100),
        assistant_text(LIMIT, 102),
    ];
    let r = check(&[user("go"), tool(&row(result))], &own);
    assert_eq!(r.wrong, 0, "{:?}", r.problems);
    // The earlier limit answer exists, the answer after this notice is another text.
    let other = [
        typed("go", 1),
        assistant_text(LIMIT, 3),
        teammate_idle("architect-b", later, 100),
        assistant_text("Done, the second note is read.", 102),
    ];
    assert_eq!(check(&[user("go"), tool(&row(later))], &other).wrong, 1);
}

#[test]
fn a_spend_limit_answer_behind_another_notice_or_a_typed_prompt_is_not_the_answer_of_the_row() {
    // Group N rule 4 RED (architect-5, review-check-r-2-f): the search for the answer stops at the
    // next notice and at the next typed prompt.
    let result = "Position B is written and I wait for the other architect to answer me.";
    let row = format!("Teammate @architect-b finished\n{result}\n⎿  {LIMIT}");
    let behind_notice = [
        typed("go", 1),
        teammate_idle("architect-b", result, 2),
        teammate_idle(
            "architect-c",
            "The third note is written and nothing else is open.",
            3,
        ),
        assistant_text(LIMIT, 4),
    ];
    assert_eq!(check(&[user("go"), tool(&row)], &behind_notice).wrong, 1);
    let behind_prompt = [
        typed("go", 1),
        teammate_idle("architect-b", result, 2),
        typed("and then", 3),
        assistant_text(LIMIT, 4),
    ];
    assert_eq!(check(&[user("go"), tool(&row)], &behind_prompt).wrong, 1);
    // A tool call in between does not stop it.
    let with_call = [
        typed("go", 1),
        teammate_idle("architect-b", result, 2),
        bash("c1", "ls", 3),
        tool_result("c1", 4),
        assistant_text(LIMIT, 5),
    ];
    assert_eq!(check(&[user("go"), tool(&row)], &with_call).wrong, 0);
}

// O1a: the gap duplicate count does not depend on the order of the gap and its turn. Every gap
// entry whose item a turn or an earlier gap holds counts 1.

#[test]
fn two_equal_gaps_after_their_turn_are_two_duplicates() {
    // Guard, passes on parent: each gap after its turn counts on its own.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(
        &[
            user("go"),
            answer("All checks pass."),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 2, "{:?}", r.problems);
}

#[test]
fn two_equal_gaps_before_their_turn_are_two_duplicates() {
    // RED: gaps_before counts once per turn, so two gap copies drawn before the turn were 1.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
            answer("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 2, "{:?}", r.problems);
}

#[test]
fn many_gap_copies_of_one_answer_before_its_turn_count_once_each() {
    // RED, the shape of 0toag5m: 23 gap copies of one answer, then the turn.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let mut entries = vec![user("go")];
    entries.extend((0..23).map(|_| gap_text("All checks pass.")));
    entries.push(answer("All checks pass."));
    let r = check(&entries, &lines);
    assert_eq!(r.duplicates, 23, "{:?}", r.problems);
}

#[test]
fn one_gap_before_its_turn_is_one_duplicate() {
    // Guard, passes on parent.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            answer("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn two_equal_gaps_and_no_turn_stay_uncounted() {
    // Guard, passes on parent (`duplicate_gaps_alone_pass`): gaps that no turn pairs are one
    // drawing repeated, the first holds the answer and the copy counts nowhere.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.missing, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
}

#[test]
fn an_equal_gap_for_each_of_two_equal_items_is_no_duplicate() {
    // Guard (decision 48): two items with the same text, one gap each, each pairs its own item.
    let lines = [
        typed("go", 1),
        assistant_text("All checks pass.", 2),
        typed("again", 3),
        assistant_text("All checks pass.", 4),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            user("again"),
            gap_text("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
}

#[test]
fn a_gap_that_is_an_earlier_version_counts_apart_from_an_equal_gap_before_the_same_turn() {
    // RED on 69d58a83: one earlier version and one equal copy of an answer, drawn before its
    // turn. The set was told as a whole and the earlier version fell into the duplicates.
    let lines = [typed("go", 1), assistant_text("All checks pass now.", 2)];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("All checks"), Some(7)),
            with_block(gap_text("All checks pass now."), Some(7)),
            with_block(answer("All checks pass now."), Some(7)),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (1, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_preview_marked_by_position_alone_is_no_queued_preview_gap() {
    // RED (decision 48): the converter took the gap for a queued message by its position only,
    // the text equal to the later turn is the only other link, so it counts as a duplicate.
    let lines = [typed("go", 1), typed("do the other thing too", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("do the other thing too")
                .queue_preview()
                .position_only(),
            user("do the other thing too"),
        ],
        &lines,
    );
    assert_eq!(r.queued_preview_gaps, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

#[test]
fn two_part_copy_gaps_and_no_turn_count_no_duplicate_and_the_answer_is_missing() {
    // Pin (R.10.1a): a gap that draws only the start of an answer holds nothing, so two of them
    // are no duplicate of each other and the answer that no turn draws stays missing.
    let lines = [
        typed("go", 1),
        assistant_text(
            "first part of the answer and then the last part of the answer",
            2,
        ),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("first part of the answer"),
            gap_text("first part of the answer"),
        ],
        &lines,
    );
    assert_eq!((r.duplicates, r.missing), (0, 1), "{:?}", r.problems);
}

#[test]
fn gap_copies_of_an_item_no_turn_takes_are_counted_beyond_the_first() {
    // RED: `duplicate_gaps_alone_pass` keeps the duplicates at 0, the copies show on their own
    // counter, so "0 duplicates" never hides them.
    let lines = [typed("go", 1), assistant_text("All checks pass.", 2)];
    let r = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(r.duplicates, 0, "{:?}", r.problems);
    assert_eq!(r.gap_copies_no_turn, 2, "{:?}", r.problems);
    assert!(r.line().contains("gap-copies-no-turn 2 "), "{}", r.line());
    let listed = r
        .listed
        .iter()
        .filter(|l| l.starts_with("listed: gap-copies-no-turn:"))
        .count();
    assert_eq!(listed, 2, "{:?}", r.listed);
    // A turn that takes the item leaves no copy without a turn.
    let with_turn = check(
        &[
            user("go"),
            gap_text("All checks pass."),
            gap_text("All checks pass."),
            answer("All checks pass."),
        ],
        &lines,
    );
    assert_eq!(with_turn.gap_copies_no_turn, 0, "{:?}", with_turn.problems);
}

#[test]
fn a_preview_gap_drawn_after_its_turn_was_delivered_is_no_queued_preview_gap() {
    // RED (the converter's mark plus the gap time before the turn): the gap stands before the turn
    // in the output but was drawn at 5 s, the turn at 2 s. A queue preview is drawn before the
    // message is delivered, so this one is a later redraw and counts as a duplicate.
    let lines = [typed("go", 1), typed("do the other thing too", 2)];
    let late = Entry::unclassified(1, 5000, "do the other thing too").queue_preview();
    let turn = Entry::turn(2, 2000, TurnRole::User, "do the other thing too");
    let r = check(&[user("go"), late, turn], &lines);
    assert_eq!(r.queued_preview_gaps, 0, "{:?}", r.problems);
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
    // Drawn before the delivery, the same gap is a queued preview.
    let early = Entry::unclassified(1, 1000, "do the other thing too").queue_preview();
    let turn = Entry::turn(2, 2000, TurnRole::User, "do the other thing too");
    let ok = check(&[user("go"), early, turn], &lines);
    assert_eq!(
        (ok.queued_preview_gaps, ok.duplicates),
        (1, 0),
        "{:?}",
        ok.problems
    );
}

#[test]
fn a_queued_preview_row_names_its_own_gap_and_its_turn() {
    // RED: the listing row of a queued preview gap carries the seq and time of the gap itself,
    // so the gate can see that the gap was drawn at or before its turn, no join by text.
    let lines = [typed("go", 1), typed("do the other thing too", 2)];
    let gap = Entry::unclassified(7, 1000, "do the other thing too").queue_preview();
    let turn = Entry::turn(9, 2000, TurnRole::User, "do the other thing too");
    let r = check(&[user("go"), gap, turn], &lines);
    let row = r
        .listed
        .iter()
        .find(|l| l.starts_with("listed: queued-preview-gaps:"))
        .unwrap_or_else(|| panic!("{:?}", r.listed));
    assert!(row.contains("gap seq 7 time 1.000"), "{row}");
    assert!(row.ends_with("[seq 9, time 2.000]"), "{row}");
}

#[test]
fn one_gap_that_holds_two_items_of_a_turn_counts_once_at_that_turn() {
    // RED, the shape of 0toag5m: a running group row draws both calls, the finished row of the
    // same two calls is the turn. The gap is one drawing and counts as one duplicate, not one
    // per item it holds.
    let lines = [
        typed("go", 1),
        bash("b1", "make build", 2),
        bash("b2", "make test", 3),
        tool_result("b1", 4),
        tool_result("b2", 4),
    ];
    let running = "Running 2 shell commands…\n⎿  $ make build";
    let r = check(
        &[user("go"), gap_text(running), tool("Ran 2 shell commands")],
        &lines,
    );
    assert_eq!(r.duplicates, 1, "{:?}", r.problems);
}

// Step 52 (decisions 48, 52, D1): an earlier version of a turn is proven by the window block id
// alone. Same block and a changed text is an earlier version, anything else is a duplicate.

fn with_block(mut e: Entry, block: Option<u64>) -> Entry {
    e.set_block(block);
    e
}

const RUN_LABEL: &str = "Building the first target · 5s\n⎿  $ make first";

fn run_lines() -> [String; 3] {
    [
        typed("go", 1),
        bash("b1", "make first", 2),
        tool_result("b1", 3),
    ]
}

#[test]
fn a_running_gap_of_the_same_block_as_its_turn_is_an_earlier_version() {
    // Guard, passes on parent: the id proves it.
    let r = check(
        &[
            user("go"),
            with_block(gap_text(RUN_LABEL).running_version(), Some(7)),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &run_lines(),
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (1, 0),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_running_gap_of_another_block_is_a_duplicate_not_an_earlier_version() {
    // RED: the mark alone credited it.
    let r = check(
        &[
            user("go"),
            with_block(gap_text(RUN_LABEL).running_version(), Some(6)),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &run_lines(),
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_running_gap_without_a_block_id_is_a_duplicate() {
    // RED: no id on the gap, a note shared by two blocks has none either.
    let r = check(
        &[
            user("go"),
            gap_text(RUN_LABEL).running_version(),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &run_lines(),
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_running_gap_with_an_id_on_neither_side_is_a_duplicate() {
    // RED: no id at all is no proof.
    let r = check(
        &[
            user("go"),
            gap_text(RUN_LABEL).running_version(),
            tool("Ran 1 shell command"),
        ],
        &run_lines(),
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_settled_version_of_the_same_block_with_changed_text_is_an_earlier_version() {
    // RED: the gap of the call is no running version (no mark) and no prefix, the id and the
    // changed text are the proof.
    let r = check(
        &[
            user("go"),
            with_block(gap_text(RUN_LABEL), Some(7)),
            with_block(tool("Ran 1 shell command"), Some(7)),
        ],
        &run_lines(),
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (1, 0),
        "{:?}",
        r.problems
    );
}

#[test]
fn equal_text_of_another_block_is_a_duplicate() {
    // Guard, passes on parent: equal text never proves.
    let lines = [typed("go", 1), assistant_text("All checks pass now.", 2)];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("All checks pass now."), Some(3)),
            with_block(answer("All checks pass now."), Some(4)),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn two_equal_gaps_of_the_same_block_are_one_earlier_version_and_one_duplicate() {
    // RED (the 52 amendment): one older state counts once, each further equal gap is a copy.
    let lines = [
        typed("go", 1),
        assistant_text("All checks pass now, ship it.", 2),
    ];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("All checks pass"), Some(5)),
            with_block(gap_text("All checks pass"), Some(5)),
            with_block(answer("All checks pass now, ship it."), Some(5)),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (1, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_user_prefix_gap_before_its_prompt_is_no_earlier_version() {
    // RED: position and a text prefix are no proof for a prompt either (arm 3 is gone). The gap
    // draws only a share of the prompt, so it holds nothing and stays an unclassified gap of the
    // check line, never an earlier version.
    let lines = [typed("please run the whole suite once more", 1)];
    let r = check(
        &[
            gap_text("please run the whole"),
            user("please run the whole suite once more"),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 0),
        "{:?}",
        r.problems
    );
    assert_eq!(r.gaps.get("unclassified"), Some(&1), "{}", r.line());
}

#[test]
fn a_same_block_gap_with_the_text_of_its_turn_is_a_duplicate_until_the_redraw_step() {
    // Guard, passes on parent (ruling B): equal text of the same block is no earlier version.
    // A running mark on an answer turn credits nothing on the parent, so no RED shape exists here.
    let lines = [typed("go", 1), assistant_text("All checks pass now.", 2)];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("All checks pass now."), Some(4)),
            with_block(answer("All checks pass now."), Some(4)),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_turn_with_one_proven_and_one_unproven_gap_counts_one_of_each() {
    // RED: the unproven gap was credited by its prefix.
    let lines = [
        typed("go", 1),
        assistant_text("All checks pass now, ship it.", 2),
    ];
    let r = check(
        &[
            user("go"),
            with_block(gap_text("All checks pass"), Some(5)),
            gap_text("All checks pass now,"),
            with_block(answer("All checks pass now, ship it."), Some(5)),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (1, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_word_prefix_gap_of_an_answer_without_a_block_id_is_a_duplicate() {
    // RED (ruling A): the prefix test is gone, no id is no proof.
    let lines = [
        typed("go", 1),
        assistant_text("The deploy finished and all checks are green now.", 2),
    ];
    let r = check(
        &[
            user("go"),
            gap_text("The deploy finished and all"),
            answer("The deploy finished and all checks are green now."),
        ],
        &lines,
    );
    assert_eq!(
        (r.earlier_version_gaps, r.duplicates),
        (0, 1),
        "{:?}",
        r.problems
    );
}

#[test]
fn a_prefix_gap_before_its_prompt_takes_no_item_by_equal_text() {
    // RED (decision 48): the gap is the old text of the prompt right after it. Another prompt of
    // the transcript has the same words as the whole gap, that is equal text and no proof, so
    // that item stays missing.
    let lines = [
        typed("please run the whole", 1),
        typed("please run the whole suite once more", 2),
    ];
    let r = check(
        &[
            gap_text("please run the whole"),
            user("please run the whole suite once more"),
        ],
        &lines,
    );
    assert_eq!(r.missing, 1, "{:?}", r.problems);
    assert_eq!(r.gaps.get("unclassified"), Some(&1), "{}", r.line());
}
