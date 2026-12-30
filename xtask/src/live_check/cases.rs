//! The scripted sessions of ADR 8.1: what is typed, in which working dir.

use super::pure::{Case, COLLAPSED_PROMPT, KIND_PROMPTS, MIXED_PROMPTS};

pub enum Step {
    /// Type the text, wait until the turn ends.
    Prompt(&'static str),
    /// Type the text, press Esc after this many seconds.
    Interrupt(&'static str, u64),
    /// `/resume`, filter the list with the text, take the first entry.
    Resume(&'static str),
}

pub const ALL: [Case; 8] = [
    Case::Qa,
    Case::Parallel,
    Case::Long,
    Case::Collapsed,
    Case::Interrupt,
    Case::ResumeInSession,
    Case::ResumeStart,
    Case::Mcp,
];

pub fn name(case: Case) -> &'static str {
    match case {
        Case::Qa => "qa",
        Case::Parallel => "parallel",
        Case::Long => "long",
        Case::Collapsed => "collapsed",
        Case::Interrupt => "interrupt",
        Case::ResumeInSession => "resume-in-session",
        Case::ResumeStart => "resume-start",
        Case::Mcp => "mcp",
        Case::Kinds => "kinds",
        Case::KindsAuto => "kinds-auto",
    }
}

/// Cases 1, 6 and 7 share a working dir, the resume lists sessions of the dir.
pub fn workdir(case: Case) -> &'static str {
    match case {
        Case::Qa | Case::ResumeInSession | Case::ResumeStart => "main",
        other => name(other),
    }
}

/// The text that filters the resume list down to case 1's session.
pub const QA_FIRST_PROMPT: &str = "What is 2+2? Answer in one short sentence.";

pub fn steps(case: Case) -> Vec<Step> {
    match case {
        Case::Qa => vec![
            Step::Prompt(QA_FIRST_PROMPT),
            Step::Prompt("Name three primary colors, one per line."),
            Step::Prompt("Say hello in French."),
            Step::Prompt("Write a haiku about rain."),
            Step::Prompt("Summarize our conversation in two sentences."),
        ],
        Case::Parallel => vec![
            Step::Prompt("Run `ls /tmp` and `ls /` as two parallel Bash calls in one message, then say done."),
            Step::Prompt("Run `ls /tmp` twice at once, as two parallel Bash calls in one message, then say done."),
        ],
        Case::Long => vec![Step::Prompt("Write a numbered list of 80 short facts about the ocean, one per line, no other text.")],
        Case::Collapsed => vec![Step::Prompt(COLLAPSED_PROMPT)],
        Case::Interrupt => vec![
            Step::Interrupt("Write 60 numbered sentences about trees, one per line.", 4),
            Step::Prompt("Say hi."),
        ],
        Case::ResumeInSession => vec![Step::Resume("2+2"), Step::Prompt("What was my first question? Answer in one sentence.")],
        Case::ResumeStart => vec![Step::Prompt("Say ok.")],
        Case::Kinds => KIND_PROMPTS.iter().map(|p| Step::Prompt(p)).collect(),
        Case::KindsAuto => KIND_PROMPTS
            .iter()
            .chain(MIXED_PROMPTS.iter())
            .map(|p| Step::Prompt(p))
            .collect(),
        Case::Mcp => vec![
            Step::Prompt("Call the echo tool of the harness MCP server once with the text alpha."),
            Step::Prompt("Call the echo tool of the harness MCP server twice at once, with beta and gamma, in one message."),
            Step::Prompt("Call the lines tool of the harness MCP server and tell me how many lines came back."),
        ],
    }
}
