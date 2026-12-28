//! Near misses of the measured chrome rules (ADR 3.4): look-alike rows are never swallowed.

use crate::helpers::claude_rows::*;
use agr::terminal::Color;
use agr::transcript::claude::{parse_accounted, parse_page_accounted};
use agr::transcript::{Row, RowAccount};

const ORANGE: Color = Color::Rgb(215, 119, 87);
const GREY: Color = Color::Rgb(153, 153, 153);
const YELLOW: Color = Color::Rgb(255, 193, 7);
const RULE_GREY: Color = Color::Rgb(136, 136, 136);

fn assistant() -> Row {
    white("⏺ x")
}

fn assert_not_chrome(row: Row) {
    let parsed = parse_accounted(&[row.clone(), plain("")]).unwrap();
    assert!(!parsed.blocks.is_empty(), "{row:?} was dropped");
    assert!(!matches!(parsed.rows[0], RowAccount::Chrome(_)), "{row:?}");
}

fn banner() -> [Row; 3] {
    [
        dot("▗ ▗   ▖ ▖  Claude Code v2.1.322", ORANGE),
        dot(
            &format!(
                "{}z-ai/glm-5.3 with high effort · Claude Team",
                " ".repeat(11)
            ),
            GREY,
        ),
        dot(" ▘▘   ▝▝   ~/git/demo", ORANGE),
    ]
}

#[test]
fn usage_warning_look_alikes_stay_text() {
    for (fg, text) in [
        (Color::Rgb(255, 255, 255), "  ⚠ Usage limit reached"),
        (
            Color::Rgb(255, 255, 255),
            "  ⚠ Usage limit reached · limit resets ",
        ),
        (GREY, "  ⚠ Usage limit reached · limit resets 3:00am"),
        (
            Color::Rgb(255, 255, 255),
            "⚠ Usage limit reached · limit resets 3:00am",
        ),
    ] {
        assert_not_chrome(dot(text, fg));
    }
}

#[test]
fn warning_continuation_look_alikes_are_not_swallowed() {
    let notice = dot("⚠ Model x isn't recognized", YELLOW);
    for near in [
        dot("   three space indent", GREY),
        dot("  a row in the answer colour", Color::Rgb(255, 255, 255)),
        dot("      six space indent", GREY),
    ] {
        let rows = [notice.clone(), near.clone()];
        let parsed = parse_accounted(&rows).unwrap();
        assert!(
            !matches!(parsed.rows[1], RowAccount::Chrome("warning-notice")),
            "{near:?}"
        );
        assert!(!parsed.blocks.is_empty());
    }
}

#[test]
fn banner_row_look_alikes_do_not_make_a_banner() {
    let [one, two, three] = banner();
    let variants = [
        [
            one.clone(),
            dot(&format!("{}Opus · Claude Team", " ".repeat(10)), GREY),
            three.clone(),
        ],
        [one.clone(), two.clone(), dot(" ▘▘   ▝▝   ", ORANGE)],
        [
            dot("▗ ▗   ▖ ▖  Claude Code v2.1", ORANGE),
            two.clone(),
            three.clone(),
        ],
        [one.clone(), dot(&two.text, ORANGE), three.clone()],
        [
            one,
            two,
            dot(" ▘▘   ▝▝   ~/x extra", Color::Rgb(255, 255, 255)),
        ],
    ];
    for rows in variants {
        let parsed = parse_accounted(&rows).unwrap();
        assert!(
            parsed
                .rows
                .iter()
                .all(|a| !matches!(a, RowAccount::Chrome("banner"))),
            "{rows:?}"
        );
    }
}

#[test]
fn titled_rule_look_alikes_are_no_footer_rule() {
    let rule = plain(&"─".repeat(40));
    for title in [
        "──────title──────",
        "────── title─",
        "──────  ─",
        "────── a title ",
        "────── ─ ─ ─",
    ] {
        let rows = [
            white("⏺ x"),
            dot(title, RULE_GREY),
            plain("❯ d"),
            rule.clone(),
        ];
        assert!(parse_page_accounted(&rows).unwrap().is_none(), "{title}");
    }
}

#[test]
fn status_hint_and_thought_look_alikes_with_the_wrong_indent_stay_text() {
    assert_not_chrome(dot("   ⏵⏵ auto mode on (shift+tab to cycle)", YELLOW));
    assert_not_chrome(dot(
        "  ctrl+x ctrl+s to send now",
        Color::Rgb(255, 255, 255),
    ));
    for text in ["Thought for 2s", "    Thought for 2s"] {
        let rows = [assistant(), plain(""), dot(text, GREY)];
        let parsed = parse_accounted(&rows).unwrap();
        assert_ne!(parsed.rows[2], RowAccount::Chrome("thought"), "{text}");
    }
}
