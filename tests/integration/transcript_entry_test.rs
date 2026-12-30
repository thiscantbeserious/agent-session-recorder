//! Integration tests for transcript entries and their JSONL form.

use agr::transcript::{ms_from_secs, write_jsonl, Entry, GapReason, PlainGap, Role, TurnRole};

fn line(entry: &Entry) -> String {
    let mut out = Vec::new();
    write_jsonl(std::slice::from_ref(entry), &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn turn_line_has_fixed_field_order() {
    let e = Entry::turn(0, 5565, TurnRole::User, "test");
    assert_eq!(
        line(&e),
        "{\"seq\":0,\"time\":5.565,\"role\":\"user\",\"text\":\"test\"}\n"
    );
}

#[test]
fn gap_line_has_reason_and_no_text() {
    let e = Entry::gap(3, 9410, PlainGap::Collapsed);
    assert_eq!(
        line(&e),
        "{\"seq\":3,\"time\":9.41,\"role\":\"gap\",\"reason\":\"collapsed\"}\n"
    );
}

#[test]
fn unclassified_gap_keeps_text() {
    let e = Entry::unclassified(1, 1000, "odd row");
    assert_eq!(
        line(&e),
        "{\"seq\":1,\"time\":1.0,\"role\":\"gap\",\"text\":\"odd row\",\"reason\":\"unclassified\"}\n"
    );
}

#[test]
fn redrawn_turn_has_flag_last() {
    let e = Entry::redrawn_turn(4, 812, TurnRole::User, "fix the test");
    assert_eq!(
        line(&e),
        "{\"seq\":4,\"time\":0.812,\"role\":\"user\",\"text\":\"fix the test\",\"redrawn\":true}\n"
    );
    assert!(!line(&Entry::turn(5, 812, TurnRole::Tool, "x")).contains("redrawn"));
}

#[test]
fn unseen_gap_line() {
    assert_eq!(
        line(&Entry::gap(2, 500, PlainGap::Unseen)),
        "{\"seq\":2,\"time\":0.5,\"role\":\"gap\",\"reason\":\"unseen\"}\n"
    );
}

#[test]
fn redrawn_gap_line_has_no_redrawn_flag() {
    assert_eq!(
        line(&Entry::gap(2, 500, PlainGap::Redrawn)),
        "{\"seq\":2,\"time\":0.5,\"role\":\"gap\",\"reason\":\"redrawn\"}\n"
    );
}

#[test]
fn time_from_whole_milliseconds() {
    let ms = ms_from_secs(0.1) + ms_from_secs(0.2);
    assert_eq!(ms, 300);
    assert!(line(&Entry::turn(0, ms, TurnRole::Assistant, "a")).contains("\"time\":0.3,"));
}

#[test]
fn accessors_read_back_what_was_built() {
    let t = Entry::redrawn_turn(7, 1500, TurnRole::Tool, "x");
    assert_eq!(
        (t.seq(), t.time_ms(), t.role(), t.text()),
        (7, 1500, Role::Tool, Some("x"))
    );
    assert!(t.is_redrawn() && t.reason().is_none());
    let g = Entry::gap(8, 0, PlainGap::Cut);
    assert_eq!(
        (g.role(), g.text(), g.reason()),
        (Role::Gap, None, Some(GapReason::Cut))
    );
    assert!(!g.is_redrawn());
    let u = Entry::unclassified(9, 0, "t");
    assert_eq!(
        (u.text(), u.reason()),
        (Some("t"), Some(GapReason::Unclassified))
    );
}

#[test]
fn golden_bytes() {
    let entries = vec![
        Entry::turn(0, 5565, TurnRole::User, "test"),
        Entry::turn(1, 7102, TurnRole::Assistant, "Session works."),
        Entry::turn(2, 9410, TurnRole::Tool, "Read 3 files (ctrl+o to expand)"),
        Entry::gap(3, 9410, PlainGap::Collapsed),
        Entry::redrawn_turn(4, 812, TurnRole::User, "fix the test"),
        Entry::unclassified(5, 123456, "odd"),
        Entry::turn(6, 130000, TurnRole::Thinking, "Stage 57 next."),
    ];
    let mut out = Vec::new();
    write_jsonl(&entries, &mut out).unwrap();
    let expected = concat!(
        "{\"seq\":0,\"time\":5.565,\"role\":\"user\",\"text\":\"test\"}\n",
        "{\"seq\":1,\"time\":7.102,\"role\":\"assistant\",\"text\":\"Session works.\"}\n",
        "{\"seq\":2,\"time\":9.41,\"role\":\"tool\",\"text\":\"Read 3 files (ctrl+o to expand)\"}\n",
        "{\"seq\":3,\"time\":9.41,\"role\":\"gap\",\"reason\":\"collapsed\"}\n",
        "{\"seq\":4,\"time\":0.812,\"role\":\"user\",\"text\":\"fix the test\",\"redrawn\":true}\n",
        "{\"seq\":5,\"time\":123.456,\"role\":\"gap\",\"text\":\"odd\",\"reason\":\"unclassified\"}\n",
        "{\"seq\":6,\"time\":130.0,\"role\":\"thinking\",\"text\":\"Stage 57 next.\"}\n",
    );
    assert_eq!(String::from_utf8(out).unwrap(), expected);
}
