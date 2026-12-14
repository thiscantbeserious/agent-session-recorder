//! Nothing a page showed may vanish without a gap or a turn (ADR 6.4.1, decisions 40 and 48):
//! a block takes a new version only when the text is equal or grew, a gapped turn comes back only
//! inside a redraw burst, the burst closes only after a page that was read.

use crate::helpers::ledger_blocks::*;
use agr::transcript::Ledger;

fn anchored(tail: &[agr::transcript::Block]) -> Vec<agr::transcript::Block> {
    let mut page = vec![user("one"), answer("two"), user("three")];
    page.extend(tail.iter().cloned());
    page
}

fn texts(l: Ledger) -> Vec<String> {
    shape(&l.finish_with(&|_| None, &|_| Vec::new()).entries)
}

#[test]
fn a_different_prompt_at_the_position_of_an_old_one_keeps_the_old_one_as_a_gap() {
    let l = aligned(&[
        anchored(&[user("first typed prompt"), answer("x")]),
        anchored(&[user("a different prompt")]),
    ]);
    let s = texts(l);
    assert!(
        s.contains(&"gap:Unclassified:first typed prompt".to_string()),
        "{s:?}"
    );
    assert!(s.contains(&"User:a different prompt".to_string()), "{s:?}");
}

#[test]
fn a_different_answer_at_the_position_of_an_old_one_keeps_the_old_one() {
    let l = aligned(&[
        anchored(&[answer("the first answer text"), user("next")]),
        anchored(&[answer("an unrelated answer"), user("next")]),
    ]);
    let s = texts(l);
    assert!(
        s.iter().any(|x| x.contains("the first answer text")),
        "{s:?}"
    );
    assert!(s.iter().any(|x| x.contains("an unrelated answer")), "{s:?}");
}

#[test]
fn an_answer_that_grew_is_still_one_block() {
    let l = aligned(&[
        anchored(&[answer("Sure, I"), user("next")]),
        anchored(&[answer("Sure, I will do it"), user("next")]),
    ]);
    let s = texts(l);
    assert_eq!(
        s.iter().filter(|x| x.starts_with("Assistant:Sure")).count(),
        1,
        "{s:?}"
    );
    assert!(!s.iter().any(|x| x.starts_with("gap")), "{s:?}");
}

fn hidden_and_back() -> Vec<Vec<agr::transcript::Block>> {
    let base = anchored(&[user("yes"), answer("done")]);
    let hidden = anchored(&[unknown("/menu entry")]);
    vec![base.clone(), hidden, base]
}

#[test]
fn outside_a_redraw_burst_a_turn_the_page_shows_again_stays_a_gap_and_a_turn() {
    let s = texts(aligned(&hidden_and_back()));
    assert_eq!(s.iter().filter(|x| x.contains("yes")).count(), 2, "{s:?}");
}

#[test]
fn inside_a_redraw_burst_it_comes_back_as_one_block() {
    let mut l = Ledger::new();
    l.trigger_redraw();
    for (i, page) in hidden_and_back().iter().enumerate() {
        l.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    let s = texts(l);
    assert_eq!(s.iter().filter(|x| x.contains("yes")).count(), 1, "{s:?}");
}

#[test]
fn a_prompt_that_starts_with_the_old_prompt_keeps_both_texts() {
    let l = aligned(&[
        anchored(&[user("fix"), answer("x")]),
        anchored(&[user("fix the test")]),
    ]);
    let s = texts(l);
    let both = |t: &str| s.iter().any(|x| x.ends_with(&format!(":{t}")));
    assert!(both("fix") && both("fix the test"), "{s:?}");
}

#[test]
fn a_shorter_view_of_a_prompt_never_replaces_the_turn_text() {
    let full = "great however it shows as unverified how do I fix that ?";
    let short = "great however it shows as unverified how do";
    let view = |t: &str| anchored(&[user(t), answer("reply")]);
    let l = aligned(&[view(full), view(short), view(full), view(short)]);
    let s = texts(l);
    assert!(s.contains(&format!("User:{full}")), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.starts_with("User:great")).count(),
        1,
        "{s:?}"
    );
    // The short text is no provable cut (no ellipsis): it may be a real second prompt, it stays.
    assert!(s.contains(&format!("gap:Unclassified:{short}")), "{s:?}");
}

#[test]
fn a_real_shorter_prompt_at_the_row_of_a_longer_one_stays_a_gap_and_the_longer_turn_stays() {
    let l = aligned(&[
        anchored(&[user("fix the test"), answer("x")]),
        anchored(&[user("fix the test"), answer("x")]),
        anchored(&[user("fix"), answer("x")]),
    ]);
    let s = texts(l);
    assert!(s.contains(&"User:fix the test".to_string()), "{s:?}");
    assert!(s.contains(&"gap:Unclassified:fix".to_string()), "{s:?}");
}

#[test]
fn the_view_that_stood_longest_is_the_turn_and_the_other_view_stays_a_gap() {
    // A longer view that carries rows of the answer under it stood one frame, the prompt stood
    // three: the prompt is the turn, the glued view is a gap.
    let prompt = "are you sure about that ?";
    let glued = "are you sure about that ? - Toolhub registers one app per client";
    let view = |t: &str| anchored(&[user(t), answer("reply")]);
    let l = aligned(&[view(prompt), view(glued), view(prompt), view(prompt)]);
    let s = texts(l);
    assert!(s.contains(&format!("User:{prompt}")), "{s:?}");
    assert!(s.contains(&format!("gap:Unclassified:{glued}")), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.starts_with("User:are")).count(),
        1,
        "{s:?}"
    );
}

#[test]
fn a_prompt_that_grows_in_steps_is_one_turn_and_every_earlier_text_is_a_gap() {
    let view = |t: &str| anchored(&[user(t), answer("reply")]);
    let l = aligned(&[view("a"), view("a b"), view("a b c"), view("a b c d")]);
    let s = texts(l);
    assert!(s.contains(&"User:a b c d".to_string()), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.starts_with("User:a")).count(),
        1,
        "{s:?}"
    );
    let gaps: Vec<&String> = s.iter().filter(|x| x.starts_with("gap:")).collect();
    assert_eq!(
        gaps,
        vec![
            "gap:Unclassified:a",
            "gap:Unclassified:a b",
            "gap:Unclassified:a b c"
        ],
        "{s:?}"
    );
}

#[test]
fn a_restored_block_that_is_committed_later_leaves_nothing_silent() {
    // A gapped turn comes back in a burst: its id is in the window again, so the audit watches it.
    let base = anchored(&[user("yes"), answer("done")]);
    let hidden = anchored(&[unknown("/menu entry")]);
    let mut l = Ledger::new();
    l.trigger_redraw();
    for (i, page) in [base.clone(), hidden, base, anchored(&[user("next")])]
        .iter()
        .enumerate()
    {
        l.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    assert!(l.silent_exits().is_empty(), "{:?}", l.silent_exits());
}

#[test]
fn no_block_leaves_the_window_without_a_commit_a_gap_or_a_replaced_rule() {
    // A long answer stands in the window, the next page shows another answer at its place, then
    // the page is cut to the anchors. Every text is in the output and the audit lists nothing.
    let long = (1..=21)
        .map(|i| format!("row {i} of the long answer"))
        .collect::<Vec<_>>()
        .join("\n");
    let pages = [
        anchored(&[answer(&long), user("next")]),
        anchored(&[answer("a different answer"), user("next")]),
        anchored(&[user("next")]),
    ];
    let l = aligned(&pages);
    assert!(l.silent_exits().is_empty(), "{:?}", l.silent_exits());
    let s = texts(l);
    assert!(
        s.iter().any(|x| x.contains("row 21 of the long answer")),
        "{s:?}"
    );
}

#[test]
fn a_view_cut_with_an_ellipsis_never_wins_and_adds_no_gap() {
    // Claude Code cuts a long prompt with a trailing ellipsis. The cut view stood on more frames
    // than the full one, the full text is the turn.
    let full = "great however it shows as unverified how do I fix that please tell me";
    let cut = "great however it shows as unverified how do …";
    let view = |t: &str| anchored(&[user(t), answer("reply")]);
    let l = aligned(&[view(full), view(cut), view(cut), view(cut)]);
    let s = texts(l);
    assert!(s.contains(&format!("User:{full}")), "{s:?}");
    assert!(!s.iter().any(|x| x.starts_with("gap:")), "{s:?}");
    assert_eq!(
        s.iter().filter(|x| x.starts_with("User:great")).count(),
        1,
        "{s:?}"
    );
}

#[test]
fn a_short_prompt_that_stood_one_frame_before_the_longer_one_stays_a_gap() {
    let l = aligned(&[
        anchored(&[user("fix"), answer("x")]),
        anchored(&[user("fix the test"), answer("x")]),
        anchored(&[user("fix the test"), answer("x")]),
        anchored(&[user("fix the test"), answer("x")]),
    ]);
    let s = texts(l);
    assert!(s.contains(&"User:fix the test".to_string()), "{s:?}");
    assert!(s.contains(&"gap:Unclassified:fix".to_string()), "{s:?}");
}

#[test]
fn two_shorter_views_where_one_starts_the_other_are_both_gaps() {
    let page = |t: &str| anchored(&[user(t), answer("x")]);
    let l = aligned(&[
        page("fix"),
        page("fix the tes"),
        page("fix the test"),
        page("fix the test"),
        page("fix the test"),
    ]);
    let s = texts(l);
    assert!(s.contains(&"User:fix the test".to_string()), "{s:?}");
    assert!(s.contains(&"gap:Unclassified:fix".to_string()), "{s:?}");
    assert!(
        s.contains(&"gap:Unclassified:fix the tes".to_string()),
        "{s:?}"
    );
}

#[test]
fn a_result_row_at_the_page_top_that_is_the_tail_of_the_block_that_just_scrolled_off_adds_no_gap() {
    // The head of a tool block scrolled off the top, its result row stands alone at the top of
    // the next pages. The block that left was committed with that row, the next pages repeat it.
    let tool_text =
        "Agent \"x\" finished\n⎿  Message queued for delivery to a1b2 at its next round";
    let rest = [
        answer("the answer under the tool"),
        unknown("✻ Waiting for 5 agents"),
    ];
    let first = {
        let mut p = anchored(&[done(tool_text)]);
        p.extend(rest.iter().cloned());
        p
    };
    let orphan = unknown("⎿  Message queued for delivery to a1b2 at its next round");
    let second = vec![orphan.clone(), rest[0].clone(), rest[1].clone()];
    let third = vec![
        orphan,
        rest[0].clone(),
        rest[1].clone(),
        unknown("✶ Hatching… (1s)"),
    ];
    let l = aligned(&[first, second, third]);
    let s = texts(l);
    assert!(s.iter().any(|x| x.starts_with("Tool:Agent")), "{s:?}");
    assert!(
        !s.iter()
            .any(|x| x.starts_with("gap:Unclassified:⎿  Message queued")),
        "{s:?}"
    );
}

#[test]
fn a_row_at_the_page_top_that_the_scrolled_off_block_does_not_hold_stays_a_gap() {
    let tool_text =
        "Agent \"x\" finished\n⎿  Message queued for delivery to a1b2 at its next round";
    let rest = [
        answer("the answer under the tool"),
        unknown("✻ Waiting for 5 agents"),
    ];
    let first = {
        let mut p = anchored(&[done(tool_text)]);
        p.extend(rest.iter().cloned());
        p
    };
    let other = unknown("⎿  A different result row nobody held");
    let second = vec![other.clone(), rest[0].clone(), rest[1].clone()];
    let third = vec![
        other,
        rest[0].clone(),
        rest[1].clone(),
        unknown("✶ Hatching… (1s)"),
    ];
    let s = texts(aligned(&[first, second, third]));
    assert!(
        s.iter()
            .any(|x| x.starts_with("gap:Unclassified:⎿  A different result row")),
        "{s:?}"
    );
}

#[test]
fn a_short_unknown_row_inside_a_scrolled_off_block_but_not_its_last_rows_stays_a_gap() {
    let long = done("Agent \"x\" finished\n⎿  the result was ok and more words after it");
    let rest = [
        answer("the answer under the tool"),
        unknown("✻ Waiting for 5 agents"),
    ];
    let first = {
        let mut p = anchored(&[long]);
        p.extend(rest.iter().cloned());
        p
    };
    let ok = unknown("ok");
    let second = vec![ok.clone(), rest[0].clone(), rest[1].clone()];
    let third = vec![
        ok,
        rest[0].clone(),
        rest[1].clone(),
        unknown("✶ Hatching… (1s)"),
    ];
    let s = texts(aligned(&[first, second, third]));
    assert!(s.contains(&"gap:Unclassified:ok".to_string()), "{s:?}");
}

#[test]
fn a_new_unknown_row_equal_to_the_last_row_of_an_earlier_block_is_a_gap_below_the_run() {
    // New rows only appear below the known blocks. The tail rule looks at the rows above the run
    // only, so an identical new row at the bottom is a gap of its own.
    let tool = done("Agent \"x\" finished\n⎿  the result was ok");
    let first = anchored(&[tool.clone(), answer("the answer under the tool")]);
    let mut second = first.clone();
    second.push(unknown("⎿  the result was ok"));
    let s = texts(aligned(&[first, second]));
    assert!(
        s.contains(&"gap:Unclassified:⎿  the result was ok".to_string()),
        "{s:?}"
    );
}
