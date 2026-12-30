//! The core of `agr transcript` does not know one agent: what is specific to Claude Code lives in
//! `src/transcript/claude/` (RESEARCH-agnostic item 8).

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_claude_glyph_or_colour_literal_sits_in_the_core() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/transcript");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let marks = ['⏺', '❯', '⎿', '✻', '✢', '✽', '✶', '✳'];
    let mut found = Vec::new();
    for file in files.iter().filter(|f| !f.starts_with(root.join("claude"))) {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let comment = line.trim_start().starts_with("//");
            if !comment
                && (line.contains(marks) || line.contains("Rgb(") || line.contains("Indexed("))
            {
                found.push(format!("{}:{}", file.display(), n + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "Claude-specific literals in the core: {found:?}"
    );
}

#[test]
fn the_command_does_not_reach_into_the_claude_module() {
    let command = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands/transcript.rs");
    let text = std::fs::read_to_string(command).unwrap();
    assert!(
        !text.contains("claude::"),
        "route --check through the agent"
    );
}

#[test]
fn the_agent_names_itself_for_the_messages_of_the_core() {
    use agr::transcript::claude::Claude;
    use agr::transcript::Agent;
    assert_eq!(Claude.name(), "Claude Code");
    assert_eq!(Claude.program(), "claude");
}
