//! Integration tests for the spinner grammar (ADR 3.4): the shapes measured in the decision 40
//! sample of rows shown nowhere are chrome, near misses stay unknown rows.

use crate::helpers::claude_rows::{kinds, parse, plain, white};
use agr::transcript::BlockKind;

fn is_chrome(text: &str) -> bool {
    parse(&[white("⏺ x"), plain(""), plain(text)]).len() == 1
}

#[test]
fn spinner_rows_with_a_hyphen_or_apostrophe_in_the_verb_are_chrome() {
    for text in [
        "✢ Dilly-dallying… (1m 42s · ↓ 1.1k tokens)",
        "· Topsy-turvying… (18s · ↓ 1.2k tokens · thought for 3s)",
        "✶ Beboppin'… (9s · ↓ 197 tokens)",
    ] {
        assert!(is_chrome(text), "{text}");
    }
}

#[test]
fn a_single_running_hook_is_chrome() {
    for text in [
        "✢ Wrangling… (running PostToolUse hook · 59s · ↓ 2.1k tokens)",
        "✶ Discombobulating… (running PreToolUse hook · 5s · ↓ 312 tokens · thought for 1s)",
        "✻ Transfiguring… (running Stop hook · 2s · ↓ 138 tokens · thinking)",
    ] {
        assert!(is_chrome(text), "{text}");
    }
}

#[test]
fn a_hook_status_message_with_its_count_is_chrome() {
    for text in [
        "✢ Whirlpooling… (Tracking ponytail mode...… 1/2 · 0s)",
        "✽ Inferring… (Tracking ponytail mode...… 1/2 · 1m 14s · ↓ 5.2k tokens)",
        "✶ Churning… (Loading ponytail mode...… 1/2 · 7s · ↓ 621 tokens)",
    ] {
        assert!(is_chrome(text), "{text}");
    }
}

#[test]
fn a_spinner_row_cut_at_the_width_is_chrome() {
    for text in [
        "✶ Kneading… (running PreToolUse hooks… 1/2 · 17s · ↓ 1.1k tokens ·",
        "· Crystallizing… (running PreToolUse hooks… 1/2 · 20s · ↓ 1.4k tokens ·",
    ] {
        assert!(is_chrome(text), "{text}");
    }
}

#[test]
fn the_wrapped_tail_of_a_spinner_row_is_chrome() {
    assert!(is_chrome("thought for 6s)"));
}

#[test]
fn retry_notices_are_chrome() {
    for text in [
        "✻ 503 no healthy upstream · Retrying in 13s · attempt 8/10",
        "✻ Waiting for API response · will retry in 4m 11s · check your network",
    ] {
        assert!(is_chrome(text), "{text}");
    }
}

#[test]
fn near_misses_stay_unknown_rows() {
    for text in [
        // an unknown phase word
        "✢ Dilly-dallying… (1m 42s · wobbling)",
        // a hook without its name
        "✢ Wrangling… (running hook · 59s)",
        // a status message without its count
        "✢ Whirlpooling… (Tracking ponytail mode...… · 0s)",
        // a row that goes on after the bracket
        "✢ Dilly-dallying… (1m 42s · ↓ 1.1k tokens) and more",
        // a verb with a digit
        "✢ Top5-turvying… (1m 42s · ↓ 1.1k tokens)",
        // a hook message that was never measured
        "✢ Whirlpooling… (Checking something else…… 1/2 · 0s)",
        "✢ Whirlpooling… (see the notes… 1/2 · 0s)",
        // retry notices of another wording
        "✻ some other trouble · Retrying in 13s · attempt 8/10",
        "✻ Waiting for something else · will retry in 4m 11s · check your network",
        "✻ Waiting for API response · will retry in 4m 11s · be patient",
        // no attempt count
        "✻ 503 no healthy upstream · Retrying in 13s",
        // not the whole row
        "thought for 6s) and then",
        "thought for soon)",
        // a cut row needs a complete part before the cut
        "✶ Kneading… (running PreToolUse hooks… 1/2 · 17s · ↓",
    ] {
        let blocks = parse(&[white("⏺ x"), plain(""), plain(text)]);
        assert_eq!(
            kinds(&blocks).last().map(|(k, _)| *k),
            Some(BlockKind::Unknown),
            "{text}"
        );
    }
}

#[test]
fn an_answer_line_without_the_spinner_glyph_stays_an_answer() {
    for text in [
        "· well-known… thing",
        "well-known… text",
        "Waiting for API response · will retry in 4s · check your network",
    ] {
        let blocks = parse(&[white("⏺ x"), plain(""), plain(text)]);
        assert_eq!(
            kinds(&blocks).last().map(|(k, _)| *k),
            Some(BlockKind::Unknown),
            "{text}"
        );
    }
    // Inside an answer block an indented line of the same shape is a paragraph of it.
    let blocks = parse(&[white("⏺ x"), plain(""), plain("  well-known… text")]);
    assert_eq!(
        kinds(&blocks),
        vec![(BlockKind::Assistant, "x\n\nwell-known… text")]
    );
}
