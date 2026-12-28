//! Tests for the pure parts of `cargo xtask live-check`: scratch setup text, turn detection
//! and the check of which cases a session really exercised (ADR 8.1).

#[allow(dead_code)]
#[path = "../../xtask/src/live_check/pure.rs"]
mod pure;

use crate::helpers::transcript_lines::*;
use pure::{end_turns, exercised, mangle_dir, Case};
use serde_json::json;

#[test]
fn mangle_dir_replaces_every_non_alphanumeric_character() {
    assert_eq!(
        mangle_dir("/private/tmp/agr-live-1.x/work"),
        "-private-tmp-agr-live-1-x-work"
    );
}

#[test]
fn the_shim_restores_the_real_home_and_loads_the_arguments() {
    let shim = pure::shim_script("/Users/me", "/Users/me/.local/bin/claude");
    assert!(shim.starts_with("#!/bin/sh\n"));
    assert!(shim.contains("HOME='/Users/me'"));
    assert!(shim.contains("exec '/Users/me/.local/bin/claude' \"$@\""));
    assert!(shim.contains("$AGR_LIVE_ARGS_SH"));
}

#[test]
fn arguments_are_quoted_for_the_shell() {
    let sh = pure::args_sh(&["--settings".into(), "{\"a\": \"it's\"}".into()]);
    assert_eq!(sh, "set -- '--settings' '{\"a\": \"it'\\''s\"}' \"$@\"\n");
}

#[test]
fn the_config_points_storage_at_the_scratch_dir() {
    let toml = pure::config_toml("/tmp/agr-live-1/rec");
    assert!(toml.contains("[storage]") && toml.contains("directory = \"/tmp/agr-live-1/rec\""));
    assert!(toml.contains("auto_analyze = false"));
}

#[test]
fn settings_allow_only_the_scripted_tools() {
    let settings: serde_json::Value = serde_json::from_str(&pure::settings_json()).unwrap();
    let allow: Vec<&str> = settings["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        allow,
        vec!["Bash(ls:*)", "Bash(cat:*)", "Read", "mcp__harness"]
    );
}

#[test]
fn the_mcp_config_names_one_server() {
    let config: serde_json::Value =
        serde_json::from_str(&pure::mcp_config_json("/tmp/x/server.py")).unwrap();
    assert_eq!(
        config["mcpServers"]["harness"]["args"][0],
        "/tmp/x/server.py"
    );
    assert_eq!(config["mcpServers"].as_object().unwrap().len(), 1);
}

#[test]
fn a_turn_is_done_when_an_assistant_entry_ends_it() {
    let one = [typed("hi", 1), assistant_text("Hello.", 2)].concat();
    assert_eq!(end_turns(&one), 1);
    let tool = [typed("go", 1), bash("t1", "ls", 2)].concat();
    assert_eq!(end_turns(&tool), 0);
}

fn run_of(n: usize, name: &str) -> String {
    (0..n)
        .map(|i| {
            tool_use(
                &format!("t{i}"),
                name,
                json!({"command": "ls /tmp"}),
                2 + i as i64,
            )
        })
        .collect()
}

#[test]
fn parallel_needs_two_calls_without_text_between() {
    let two = [typed("go", 1), run_of(2, "Bash")].concat();
    assert!(exercised(Case::Parallel, &two, "").is_ok());
    let sequential = [
        typed("go", 1),
        bash("a", "ls", 2),
        assistant_text("one", 3),
        bash("b", "ls /", 4),
    ]
    .concat();
    assert!(exercised(Case::Parallel, &sequential, "").is_err());
}

#[test]
fn a_long_answer_must_be_taller_than_the_pane() {
    let long = (1..=60)
        .map(|i| format!("{i}. fact"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(exercised(Case::Long, &assistant_text(&long, 2), "").is_ok());
    assert!(exercised(Case::Long, &assistant_text("short", 2), "").is_err());
}

#[test]
fn a_collapsed_output_needs_the_cat_and_a_collapsed_gap() {
    let cat = [typed("go", 1), bash("t1", "cat /tmp/lines.txt", 2)].concat();
    let gap = "{\"seq\":3,\"time\":9.4,\"role\":\"gap\",\"reason\":\"collapsed\"}\n";
    assert!(exercised(Case::Collapsed, &cat, gap).is_ok());
    assert!(exercised(Case::Collapsed, &cat, "").is_err());
}

#[test]
fn an_interrupt_leaves_its_marker_in_the_transcript() {
    let marker = typed("[Request interrupted by user]", 3);
    assert!(exercised(Case::Interrupt, &marker, "").is_ok());
    assert!(exercised(Case::Interrupt, &typed("hi", 1), "").is_err());
}

#[test]
fn a_resume_must_have_redrawn_turns() {
    let jsonl = "{\"seq\":0,\"time\":1.0,\"role\":\"user\",\"text\":\"a\",\"redrawn\":true}\n";
    assert!(exercised(Case::ResumeInSession, "", jsonl).is_ok());
    assert!(exercised(Case::ResumeStart, "", "{\"seq\":0}\n").is_err());
}

#[test]
fn the_mcp_case_needs_a_call_a_parallel_pair_and_a_collapsed_result() {
    let transcript = [typed("go", 1), run_of(2, "mcp__harness__echo")].concat();
    let gap = "{\"seq\":1,\"time\":1.0,\"role\":\"gap\",\"reason\":\"collapsed\"}\n";
    assert!(exercised(Case::Mcp, &transcript, gap).is_ok());
    assert!(exercised(Case::Mcp, &transcript, "").is_err());
    assert!(exercised(Case::Mcp, &typed("go", 1), gap).is_err());
}

#[test]
fn the_pane_command_carries_the_shim_path() {
    let cmd = pure::pane_command("/x/agr", "/s/shim:/usr/bin", "qa-inline", &[]);
    assert_eq!(
        cmd,
        "env PATH='/s/shim:/usr/bin' '/x/agr' record claude --name 'qa-inline'"
    );
    let quoted = pure::pane_command("/x/agr", "/it's/shim", "l", &[]);
    assert!(quoted.starts_with("env PATH='/it'\\''s/shim' "), "{quoted}");
}

#[test]
fn the_trust_dialog_is_answered_yes_never_no() {
    use pure::ReadyStep::*;
    let no = "Do you trust the files in this folder?\n ❯ No, exit\n   Yes, I trust this folder";
    let yes = "Do you trust the files in this folder?\n   No, exit\n ❯ Yes, I trust this folder";
    assert_eq!(pure::ready_step(no), PressDown);
    assert_eq!(pure::ready_step(yes), PressEnter);
    assert_eq!(pure::ready_step("welcome\n❯ \n──────"), Ready);
    assert_eq!(pure::ready_step("starting"), Wait);
}

#[test]
fn a_resume_argument_goes_on_the_recorded_command_line() {
    let cmd = pure::pane_command("/x/agr", "/p", "r", &["--resume".into(), "abc".into()]);
    assert_eq!(
        cmd,
        "env PATH='/p' '/x/agr' record claude --name 'r' -- '--resume' 'abc'"
    );
}

#[test]
fn the_collapsed_prompt_forces_bash_not_read() {
    // Haiku answered with its Read tool and nothing collapsed on screen.
    let p = pure::COLLAPSED_PROMPT;
    assert!(
        p.contains("Bash tool") && p.contains("not the Read tool"),
        "{p}"
    );
    assert!(p.contains("cat lines.txt"), "{p}");
}

#[test]
fn upstream_errors_are_told_from_other_failures_by_the_screen() {
    for screen in [
        "✻ API Error · Retrying in 4s · attempt 9/10",
        "StreamNoEventsError: no events",
        "API Error: 529 overloaded",
        "<html><title>Cloudflare</title></html> attempt 3/10",
    ] {
        assert!(pure::is_upstream(screen), "{screen}");
    }
    for screen in [
        "Do you want to proceed?",
        "the api error handling section of the doc",
        "attempt 3 of 10 files",
        "❯ ",
    ] {
        assert!(!pure::is_upstream(screen), "{screen}");
    }
}

#[test]
fn the_kinds_table_pairs_each_command_with_the_group_row_drawn_for_it() {
    let transcript = [
        typed("Run cat", 1),
        bash("b1", "cat lines.txt", 2),
        tool_result("b1", 3),
        assistant_text("ok", 4),
        typed("Run npm", 5),
        bash("b2", "cd . && npm --version", 6),
        tool_result("b2", 7),
        assistant_text("ok", 8),
    ]
    .concat();
    let jsonl = [
        r#"{"seq":0,"time":1.0,"role":"user","text":"Run cat"}"#,
        r#"{"seq":1,"time":2.0,"role":"tool","text":"Read 1 file (ctrl+o to expand)"}"#,
        r#"{"seq":2,"time":3.0,"role":"assistant","text":"ok"}"#,
        r#"{"seq":3,"time":4.0,"role":"user","text":"Run npm"}"#,
        r#"{"seq":4,"time":5.0,"role":"tool","text":"Ran 1 shell command"}"#,
        r#"{"seq":5,"time":6.0,"role":"assistant","text":"ok"}"#,
    ]
    .join("\n");
    assert_eq!(
        pure::kinds_table(&transcript, &jsonl),
        vec![
            "cat lines.txt | Read 1 file (ctrl+o to expand)".to_string(),
            "cd . && npm --version | Ran 1 shell command".to_string(),
        ]
    );
    let none = r#"{"seq":0,"time":1.0,"role":"user","text":"Run cat"}"#;
    assert_eq!(
        pure::kinds_table(&transcript, none)[0],
        "cat lines.txt | (no row)"
    );
}

#[test]
fn every_kind_prompt_names_one_command_and_a_one_word_answer() {
    for prompt in pure::KIND_PROMPTS {
        assert!(
            prompt.contains("Bash tool") && prompt.contains("one word"),
            "{prompt}"
        );
        assert!(prompt.matches('`').count() == 2, "{prompt}");
    }
    assert!(pure::KIND_PROMPTS.len() >= 24);
}

#[test]
fn the_kinds_table_pairs_by_the_prompt_text_not_by_the_order() {
    let transcript = [
        typed("Use the Bash tool to run `ls` once", 1),
        bash("b1", "ls", 2),
        tool_result("b1", 3),
        assistant_text("ok", 4),
        typed("Use the Bash tool to run `tree` once", 5),
        bash("b2", "tree", 6),
        tool_result("b2", 7),
        assistant_text("ok", 8),
    ]
    .concat();
    let jsonl = [
        r#"{"seq":0,"time":1.0,"role":"user","text":"stray typed text"}"#,
        r#"{"seq":1,"time":1.5,"role":"tool","text":"Bash(stray)"}"#,
        r#"{"seq":2,"time":2.0,"role":"user","text":"Use the Bash tool to run `ls` once, then answer with one word: ok."}"#,
        r#"{"seq":3,"time":3.0,"role":"tool","text":"Listed 1 directory (ctrl+o to expand)"}"#,
        r#"{"seq":4,"time":4.0,"role":"assistant","text":"ok"}"#,
        r#"{"seq":5,"time":5.0,"role":"user","text":"Use the Bash tool to run `tree` once, then answer with one word: ok."}"#,
        r#"{"seq":6,"time":6.0,"role":"tool","text":"Bash(tree)\n  ⎿  .\n     lines.txt"}"#,
        r#"{"seq":7,"time":6.5,"role":"tool","text":"Ran 1 shell command"}"#,
    ]
    .join("\n");
    assert_eq!(
        pure::kinds_table(&transcript, &jsonl),
        vec![
            "ls | Listed 1 directory (ctrl+o to expand)".to_string(),
            "tree | Bash(tree) // Ran 1 shell command".to_string(),
        ]
    );
}

#[test]
fn the_kinds_table_ignores_backticks_the_screen_does_not_draw() {
    let transcript = [
        typed(
            "Use the Bash tool to run `echo hi` once, then answer with one word: ok.",
            1,
        ),
        bash("b1", "echo hi", 2),
        tool_result("b1", 3),
    ]
    .concat();
    let jsonl = [
        r#"{"seq":0,"time":1.0,"role":"user","text":"Use the Bash tool to run echo hi once, then answer with one word: ok."}"#,
        r#"{"seq":1,"time":2.0,"role":"tool","text":"Bash(echo hi)\n  ⎿  hi"}"#,
    ]
    .join("\n");
    assert_eq!(
        pure::kinds_table(&transcript, &jsonl),
        vec!["echo hi | Bash(echo hi)".to_string()]
    );
}

#[test]
fn the_compound_prompts_come_after_the_single_commands() {
    let joined = pure::KIND_PROMPTS.join("\n");
    for cmd in [
        "cd . && ls && cat lines.txt",
        "ls && cat lines.txt",
        "cat lines.txt && ls",
        "grep line lines.txt | wc -l",
        "cd . && grep line lines.txt",
        "ls; cat lines.txt",
        "cd . && npm test && ls",
    ] {
        assert!(joined.contains(&format!("`{cmd}`")), "{cmd}");
    }
}

#[test]
fn the_auto_probe_needs_every_kind_and_mixed_command_and_the_mixed_prompts_name_their_tools() {
    let calls = pure::KIND_PROMPTS.len() + pure::MIXED_PROMPTS.len();
    let all: String = std::iter::once(typed("go", 0))
        .chain((0..calls).flat_map(|i| {
            [
                bash(&format!("b{i}"), "ls", 1),
                tool_result(&format!("b{i}"), 2),
            ]
        }))
        .collect();
    assert!(exercised(Case::KindsAuto, &all, "").is_ok());
    let short: String = std::iter::once(typed("go", 0))
        .chain((0..calls - 1).flat_map(|i| {
            [
                bash(&format!("b{i}"), "ls", 1),
                tool_result(&format!("b{i}"), 2),
            ]
        }))
        .collect();
    assert!(exercised(Case::KindsAuto, &short, "").is_err());
    assert!(pure::MIXED_PROMPTS.iter().any(|p| p.contains("Write tool")));
    assert!(pure::MIXED_PROMPTS.iter().any(|p| p.contains("touch")));
    for chain in [
        "ls | grep line",
        "ls && grep line lines.txt",
        "grep -E \"line 1|line 2\" lines.txt",
        "cat lines.txt 2>&1",
        "cat lines.txt | grep -c line 2>/dev/null",
        "ls > out.txt",
    ] {
        assert!(
            pure::KIND_PROMPTS.iter().any(|p| p.contains(chain)),
            "{chain}"
        );
    }
}
