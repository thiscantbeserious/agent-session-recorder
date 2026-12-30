//! The chrome table (ADR 3.4, decision 66): a whole UI row of an exact text, one measured
//! style and one place leaves as chrome. Every form has near misses that must stay.

use crate::helpers::claude_rows::*;
use agr::terminal::Color;
use agr::transcript::claude::{parse_accounted, Claude};
use agr::transcript::{Agent, Row, RowAccount};

const GREY: Color = Color::Rgb(153, 153, 153);
const TOAST: Color = Color::Rgb(177, 185, 249);
const SELECTED: Color = Color::Rgb(38, 79, 120);

struct Form {
    rule: &'static str,
    text: &'static str,
    fg: Color,
    /// Leading spaces of the whole row.
    indent: usize,
    /// The colour of the last visible cell when it is not the first one's.
    last: Option<Color>,
}

const FORMS: &[Form] = &[
    Form {
        rule: "clipboard-toast",
        text: "copied 28 chars to clipboard",
        fg: TOAST,
        indent: 60,
        last: None,
    },
    Form {
        rule: "clipboard-toast-config",
        text: "copied 28 chars to clipboard · disable auto-copy in /config",
        fg: TOAST,
        indent: 60,
        last: None,
    },
    Form {
        rule: "effort-hint",
        text: "◐ medium · /effort",
        fg: GREY,
        indent: 60,
        last: None,
    },
    Form {
        rule: "image-paste-hint",
        text: "Image in clipboard · ctrl+v to paste",
        fg: GREY,
        indent: 60,
        last: None,
    },
    Form {
        rule: "waiting-agents",
        text: "✻ Waiting for 2 background agents to finish",
        fg: GREY,
        indent: 0,
        last: None,
    },
    Form {
        rule: "waiting-agents",
        text: "✻ Waiting for 1 background agent to finish",
        fg: GREY,
        indent: 0,
        last: None,
    },
    Form {
        rule: "waiting-workflows",
        text: "✻ Waiting for 1 dynamic workflow to finish",
        fg: GREY,
        indent: 0,
        last: None,
    },
    Form {
        rule: "tip-row",
        text: "⎿  Tip: Want Claude to teach as it works? · /config outputStyle=explanatory",
        fg: GREY,
        indent: 2,
        last: Some(TOAST),
    },
];

fn row(form: &Form) -> Row {
    let mut row = dot(
        &format!("{}{}", " ".repeat(form.indent), form.text),
        form.fg,
    );
    if let Some(last) = form.last {
        row.last = style(last, Color::Default);
    }
    row
}

fn rule_of(rows: &[Row], at: usize) -> Option<&'static str> {
    Claude.drawn_forms(rows).get(at).copied().flatten()
}

fn is_chrome(rows: &[Row], at: usize, rule: &str) -> bool {
    rule_of(rows, at) == Some(rule)
}

fn not_chrome(rows: &[Row], at: usize) -> bool {
    rule_of(rows, at).is_none()
}

#[test]
fn a_whole_row_of_every_form_is_chrome_alone_and_after_an_answer() {
    for form in FORMS {
        assert!(is_chrome(&[row(form)], 0, form.rule), "{}", form.text);
        let after = [white("⏺ x"), row(form)];
        assert!(is_chrome(&after, 1, form.rule), "{}", form.text);
        // The parser keeps the row where it was before the table: the ledger aligns on it.
        let parsed = parse_accounted(&after).unwrap();
        assert!(
            !matches!(parsed.rows[1], RowAccount::Chrome(_)),
            "{}",
            form.text
        );
    }
}

#[test]
fn a_form_row_gives_the_same_blocks_as_before_the_table() {
    // The same rows in a colour no form has: blocks and their kinds are equal.
    for form in FORMS {
        let rows = [white("⏺ first line"), row(form), white("  second line")];
        let mut plain_rows = rows.clone();
        plain_rows[1].first = style(Color::Rgb(250, 250, 250), Color::Default);
        plain_rows[1].last = plain_rows[1].first;
        let a = parse_accounted(&rows).unwrap();
        let b = parse_accounted(&plain_rows).unwrap();
        assert_eq!(a.rows.len(), b.rows.len());
        assert_eq!(
            a.blocks.iter().map(|x| x.kind).collect::<Vec<_>>(),
            b.blocks.iter().map(|x| x.kind).collect::<Vec<_>>(),
            "{}",
            form.text
        );
    }
}

#[test]
fn the_tip_text_in_a_tool_result_or_an_answer_stays() {
    let tip = FORMS.iter().find(|f| f.rule == "tip-row").unwrap();
    // A result row: the grey `⎿` first, the output text in the default colour.
    for last in [
        Color::Default,
        GREY,
        Color::Rgb(255, 255, 255),
        Color::Rgb(215, 119, 87),
    ] {
        let mut r = row(tip);
        r.last = style(last, Color::Default);
        assert!(not_chrome(&[r], 0), "{last:?}");
    }
    let mut selected = row(tip);
    selected.last = style(TOAST, SELECTED);
    assert!(not_chrome(&[selected], 0));
    for indent in [1, 3, 4, 5] {
        let text = format!("{}{}", " ".repeat(indent), tip.text);
        let mut r = dot(&text, GREY);
        r.last = style(TOAST, Color::Default);
        assert!(not_chrome(&[r], 0), "indent {indent}");
    }
    // A shell result that prints the tip, under a running call.
    let mut result = dot(&format!("  {}", tip.text), GREY);
    result.last = style(Color::Default, Color::Default);
    let rows = [dot("⏺ Running it", GREY), plain("  ⎿  $ run"), result];
    assert!(not_chrome(&rows, 2));
}

#[test]
fn the_same_words_inside_an_answer_or_a_longer_row_stay() {
    for form in FORMS {
        let words = form.text.trim_start_matches(['⎿', ' ']);
        for text in [
            format!("⏺ {words}"),
            format!("{}{} and more", " ".repeat(form.indent), form.text),
            format!("{}so {}", " ".repeat(form.indent), form.text),
        ] {
            assert!(not_chrome(&[dot(&text, form.fg)], 0), "{text}");
        }
    }
}

#[test]
fn a_cut_row_stays() {
    for form in FORMS {
        let cut = &form.text[..form.text.len() - 4];
        let rows = [dot(&format!("{}{}", " ".repeat(form.indent), cut), form.fg)];
        assert!(not_chrome(&rows, 0), "{cut}");
    }
}

#[test]
fn another_colour_stays() {
    for form in FORMS {
        for fg in [Color::Rgb(255, 255, 255), Color::Default] {
            let mut r = row(form);
            r.first = style(fg, Color::Default);
            assert!(not_chrome(&[r], 0), "{} {fg:?}", form.text);
        }
    }
}

#[test]
fn another_place_stays() {
    for form in FORMS {
        // Column 0 forms never move right, right-aligned ones are no near-left text, the
        // result rows are never at column 0.
        let others: &[usize] = match form.indent {
            0 => &[8],
            2 => &[0, 1, 3, 4],
            _ => &[0, 10, 48],
        };
        for n in others {
            let text = format!("{}{}", " ".repeat(*n), form.text);
            assert!(not_chrome(&[dot(&text, form.fg)], 0), "{text}");
        }
    }
}

#[test]
fn a_toast_on_the_selection_background_stays() {
    for text in [
        "copied 28 chars to clipboard",
        "copied 28 chars to clipboard · disable auto-copy in /config",
    ] {
        let rows = [Row::new(
            &format!("{}{text}", " ".repeat(60)),
            style(TOAST, SELECTED),
        )];
        assert!(not_chrome(&rows, 0), "{text}");
    }
}

#[test]
fn a_toast_with_no_digits_or_a_wrong_noun_stays() {
    for text in [
        "copied chars to clipboard",
        "copied 28 chars to the clipboard",
        "copied 2x chars to clipboard",
    ] {
        assert!(
            not_chrome(&[dot(&format!("{}{text}", " ".repeat(60)), TOAST)], 0),
            "{text}"
        );
    }
}

#[test]
fn a_hint_with_another_number_word_stays() {
    for text in [
        "✻ Waiting for background agents to finish",
        "✻ Waiting for x background agents to finish",
        "✻ Waiting for 2 foreground agents to finish",
        "✻ Waiting for 2 dynamic workflows to finish soon",
    ] {
        assert!(not_chrome(&[dot(text, GREY)], 0), "{text}");
    }
}

#[test]
fn the_forms_the_transcript_holds_stay_rows() {
    for text in [
        "✻ API error · Retrying in 4s · attempt 2/10",
        "  ⎿  Interrupted · What should Claude do instead?",
        // The head row of a two row notice, its next row is no chrome, so alone it would orphan it.
        "  ⎿  SessionStart:startup hook error",
    ] {
        for fg in [GREY, Color::Rgb(255, 107, 128)] {
            assert!(not_chrome(&[dot(text, fg)], 0), "{text}");
        }
    }
}

// One test per form: the same text in another style, and the same text at another indent, stays.

fn form_of(rule: &str, text: &str) -> &'static Form {
    FORMS
        .iter()
        .find(|f| f.rule == rule && f.text == text)
        .expect("a form")
}

fn style_near_miss(form: &Form) {
    assert!(
        is_chrome(&[row(form)], 0, form.rule),
        "control {}",
        form.text
    );
    let mut other = row(form);
    other.first = style(Color::Rgb(255, 255, 255), Color::Default);
    if form.last.is_some() {
        other.last = other.first;
    }
    assert!(not_chrome(&[other], 0), "style {}", form.text);
    if let Some(last) = form.last {
        // The first cell is right, the last cell is not the form's colour.
        let mut r = row(form);
        r.last = style(if last == GREY { TOAST } else { GREY }, Color::Default);
        assert!(not_chrome(&[r], 0), "last cell {}", form.text);
    }
}

fn indent_near_miss(form: &Form) {
    // A right-aligned row sits wherever its width puts it, from the measured edge 49 on: its near
    // misses start left of it. The others have one indent only.
    let others: Vec<usize> = match form.indent {
        60 => vec![0, 10, 48],
        n => vec![n + 1, n.saturating_sub(1)],
    };
    for n in others {
        if n == form.indent {
            continue;
        }
        let mut r = row(form);
        r.text = format!("{}{}", " ".repeat(n), form.text);
        assert!(not_chrome(&[r], 0), "indent {n} {}", form.text);
    }
}

fn near_miss(rule: &str, text: &str) {
    let form = form_of(rule, text);
    style_near_miss(form);
    indent_near_miss(form);
}

#[test]
fn near_miss_clipboard_toast() {
    near_miss("clipboard-toast", "copied 28 chars to clipboard");
}

#[test]
fn near_miss_clipboard_toast_config() {
    near_miss(
        "clipboard-toast-config",
        "copied 28 chars to clipboard · disable auto-copy in /config",
    );
}

#[test]
fn near_miss_effort_hint() {
    near_miss("effort-hint", "◐ medium · /effort");
}

#[test]
fn near_miss_image_paste_hint() {
    near_miss("image-paste-hint", "Image in clipboard · ctrl+v to paste");
}

#[test]
fn near_miss_waiting_agents() {
    near_miss(
        "waiting-agents",
        "✻ Waiting for 2 background agents to finish",
    );
    near_miss(
        "waiting-agents",
        "✻ Waiting for 1 background agent to finish",
    );
}

#[test]
fn near_miss_waiting_workflows() {
    near_miss(
        "waiting-workflows",
        "✻ Waiting for 1 dynamic workflow to finish",
    );
}

#[test]
fn near_miss_tip_row() {
    near_miss(
        "tip-row",
        "⎿  Tip: Want Claude to teach as it works? · /config outputStyle=explanatory",
    );
}

#[test]
fn near_miss_ctrl_b_hint() {
    let running = || {
        vec![
            dot("⏺ Checking the build", GREY),
            plain("  ⎿  $ cargo test --lib (3s)"),
        ]
    };
    let chrome = |hint: Row| {
        let mut rows = running();
        rows.push(hint);
        matches!(
            parse_accounted(&rows).unwrap().rows[2],
            RowAccount::Chrome(_)
        )
    };
    let text = "(ctrl+b to run in background)";
    assert!(chrome(dot(&format!("     {text}"), GREY)), "control");
    // Another style.
    assert!(!chrome(dot(
        &format!("     {text}"),
        Color::Rgb(255, 255, 255)
    )));
    // Another indent.
    for n in [0, 4, 6] {
        assert!(
            !chrome(dot(&format!("{}{text}", " ".repeat(n)), GREY)),
            "{n}"
        );
    }
}

// One positive test per form: the row drawn at its exact style and indent is hidden with a fate
// that names its form, the window block and the row position. The text is invented.

fn hidden_with_fate(form: &Form) {
    use crate::helpers::ledger_blocks as lb;
    let rule = Claude.drawn_forms(&[row(form)])[0].expect("drawn as a form");
    assert_eq!(rule, form.rule, "{}", form.text);
    let mut l = agr::transcript::Ledger::new();
    let page = vec![
        lb::user("go"),
        lb::answer("working"),
        lb::unknown(form.text),
    ];
    l.align_drawn(&page, &[None, None, Some(rule)], 1000, &|_| Vec::new())
        .unwrap();
    let done = l.finish_with(&|_| None, &|_| Vec::new());
    let shape = lb::shape(&done.entries);
    assert!(shape.iter().all(|s| !s.contains(form.text)), "{shape:?}");
    assert_eq!(done.dropped.get(&format!("chrome:{rule}")), Some(&1));
    assert_eq!(done.fated[0].0, format!("chrome:{rule}"));
    // The block field is the window block of the row: the third block of the page, ids from 1.
    assert_eq!(
        done.fate_places[0].as_ref(),
        Some(&(String::from("3"), 0)),
        "{}",
        form.text
    );
}

#[test]
fn hidden_clipboard_toast() {
    hidden_with_fate(form_of("clipboard-toast", "copied 28 chars to clipboard"));
}

#[test]
fn hidden_clipboard_toast_config() {
    hidden_with_fate(form_of(
        "clipboard-toast-config",
        "copied 28 chars to clipboard · disable auto-copy in /config",
    ));
}

#[test]
fn hidden_effort_hint() {
    hidden_with_fate(form_of("effort-hint", "◐ medium · /effort"));
}

#[test]
fn hidden_image_paste_hint() {
    hidden_with_fate(form_of(
        "image-paste-hint",
        "Image in clipboard · ctrl+v to paste",
    ));
}

#[test]
fn hidden_waiting_agents() {
    hidden_with_fate(form_of(
        "waiting-agents",
        "✻ Waiting for 2 background agents to finish",
    ));
}

#[test]
fn hidden_waiting_workflows() {
    hidden_with_fate(form_of(
        "waiting-workflows",
        "✻ Waiting for 1 dynamic workflow to finish",
    ));
}

#[test]
fn hidden_tip_row() {
    hidden_with_fate(form_of(
        "tip-row",
        "⎿  Tip: Want Claude to teach as it works? · /config outputStyle=explanatory",
    ));
}

#[test]
fn hidden_ctrl_b_hint() {
    // A parser rule: the row is accounted as chrome and the running block keeps its own rows.
    let rows = vec![
        dot("⏺ Checking the build", GREY),
        plain("  ⎿  $ cargo test --lib (3s)"),
        dot("     (ctrl+b to run in background)", GREY),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    assert_eq!(parsed.rows[2], RowAccount::Chrome("ctrl-b-hint"));
    assert!(!parsed.blocks[0].text.contains("ctrl+b"));
}
