//! The row-accounting invariant: every input row is in a block, in a gap or named chrome.

use agr::asciicast::EventType;
use agr::terminal::{Cell, CellStyle, Color, TerminalBuffer};
use agr::transcript::claude::{
    check_accounting, parse_accounted, parse_page_accounted, CHROME_RULES,
};
use agr::transcript::{convert_report, Block, BlockKind, Parsed, Row, RowAccount};
use agr::AsciicastFile;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

fn style(fg: Color, bg: Color) -> CellStyle {
    CellStyle {
        fg,
        bg,
        ..CellStyle::default()
    }
}

fn plain(text: &str) -> Row {
    Row::new(text, CellStyle::default())
}

fn dot(text: &str, fg: Color) -> Row {
    Row::new(text, style(fg, Color::Default))
}

#[test]
fn every_row_has_an_account_with_a_named_rule() {
    use RowAccount::{Chrome, InBlock, InGap};
    let rows = [
        plain("  tail"),
        dot("⏺ answer", Color::Rgb(255, 255, 255)),
        plain(""),
        plain("✻ Cogitating"),
        Row::new("❯ later", style(Color::Rgb(255, 255, 255), Color::Default)),
        plain("odd"),
        dot("⏺ notice", Color::Rgb(255, 193, 7)),
        Row::new(
            "❯ /model",
            style(Color::Rgb(80, 80, 80), Color::Rgb(55, 55, 55)),
        ),
        plain("  ⎿  Kept model"),
        plain("Thought for 3s"),
    ];
    let parsed = parse_accounted(&rows).unwrap();
    check_accounting(&rows, &parsed).unwrap();
    assert_eq!(
        parsed.rows,
        vec![
            InBlock(0),
            InBlock(1),
            Chrome("blank-row"),
            InGap(2),
            Chrome("queued-message"),
            InGap(3),
            Chrome("system-notice"),
            InBlock(4),
            Chrome("local-command-output"),
            InGap(5),
        ]
    );
}

#[test]
fn footer_rows_are_chrome_named_footer() {
    let rule = plain(&"─".repeat(20));
    let rows = [
        dot("⏺ hi", Color::Rgb(255, 255, 255)),
        rule.clone(),
        plain("❯ draft"),
        rule,
        plain("  status"),
    ];
    let parsed = parse_page_accounted(&rows).unwrap().unwrap();
    check_accounting(&rows, &parsed).unwrap();
    let footer = RowAccount::Chrome("footer");
    assert_eq!(
        parsed.rows,
        vec![RowAccount::InBlock(0), footer, footer, footer, footer]
    );
}

#[test]
fn the_check_catches_unaccounted_rows() {
    let rows = [plain("x")];
    let block = |text: &str| Block {
        kind: BlockKind::User,
        text: text.into(),
        collapsed: false,
        repeat: None,
    };
    let cases = [
        (
            "a row without an account",
            Parsed {
                blocks: vec![],
                rows: vec![],
            },
        ),
        (
            "an invented rule",
            Parsed {
                blocks: vec![],
                rows: vec![RowAccount::Chrome("made-up")],
            },
        ),
        (
            "a block index out of range",
            Parsed {
                blocks: vec![],
                rows: vec![RowAccount::InBlock(0)],
            },
        ),
        (
            "a block text that lost a row",
            Parsed {
                blocks: vec![block("a\nb")],
                rows: vec![RowAccount::InBlock(0)],
            },
        ),
        (
            "a block without rows",
            Parsed {
                blocks: vec![block("a")],
                rows: vec![RowAccount::Chrome("blank-row")],
            },
        ),
    ];
    for (name, parsed) in cases {
        assert!(check_accounting(&rows, &parsed).is_err(), "{name}");
    }
}

#[test]
fn chrome_rule_names_are_the_known_ones() {
    assert!(CHROME_RULES.contains(&"footer") && CHROME_RULES.contains(&"blank-row"));
}

// Replay a recording the simple way: scrolled rows plus screens, no transcript logic.

fn rows_of(cells: &[Cell]) -> Row {
    Row::from_cells(cells)
}

fn replay(file: &AsciicastFile) -> (Vec<Row>, Vec<Vec<Row>>) {
    let (cols, rows) = file.terminal_size();
    let mut buf = TerminalBuffer::new(cols as usize, rows as usize);
    let mut scrolled = Vec::new();
    let mut screens = Vec::new();
    let step = (file.events.len() / 25).max(1);
    for (i, ev) in file.events.iter().enumerate() {
        match ev.event_type {
            EventType::Output => buf.process(&ev.data, Some(&mut |r| scrolled.push(rows_of(&r)))),
            EventType::Resize => {
                if let Some((c, r)) = ev.parse_resize() {
                    buf.resize(c as usize, r as usize);
                }
            }
            _ => {}
        }
        if i % step == 0 {
            screens.push(
                (0..buf.height())
                    .filter_map(|r| buf.row(r))
                    .map(rows_of)
                    .collect(),
            );
        }
    }
    screens.push(
        (0..buf.height())
            .filter_map(|r| buf.row(r))
            .map(rows_of)
            .collect(),
    );
    (scrolled, screens)
}

fn assert_accounted(rows: &[Row], what: &str) {
    let parsed = parse_accounted(rows).unwrap_or_else(|e| panic!("{what}: {e}"));
    check_accounting(rows, &parsed).unwrap_or_else(|e| panic!("{what}: {e}"));
    if let Some(page) = parse_page_accounted(rows).unwrap_or_else(|e| panic!("{what} (page): {e}"))
    {
        check_accounting(rows, &page).unwrap_or_else(|e| panic!("{what} (page): {e}"));
    }
}

fn assert_recording_accounted(path: &Path) {
    let file = AsciicastFile::parse(path).unwrap();
    let (scrolled, screens) = replay(&file);
    let name = path.display().to_string();
    assert_accounted(&scrolled, &format!("{name} scrolled rows"));
    for (i, screen) in screens.iter().enumerate() {
        assert_accounted(screen, &format!("{name} screen {i}"));
    }
}

#[test]
fn fixture_recordings_are_accounted() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "cast") {
            assert_recording_accounted(&path);
        }
    }
}

/// The recordings folder, `Err` with the reason when the check has to be skipped.
fn recordings_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("AGR_RECORDINGS_DIR") {
        let dir = PathBuf::from(dir);
        assert!(
            dir.is_dir(),
            "AGR_RECORDINGS_DIR is not a folder: {}",
            dir.display()
        );
        return Ok(dir);
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let dir = Path::new(&home).join("recorded_agent_sessions/claude");
    if dir.is_dir() {
        return Ok(dir);
    }
    Err(format!("{} does not exist", dir.display()))
}

fn start_month(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    if path.extension().is_some_and(|e| e == "gz") {
        BufReader::new(flate2::read::GzDecoder::new(file))
            .read_line(&mut line)
            .ok()?;
    } else {
        BufReader::new(file).read_line(&mut line).ok()?;
    }
    let ts = serde_json::from_str::<serde_json::Value>(&line).ok()?["timestamp"].as_i64()?;
    Some(
        chrono::DateTime::from_timestamp(ts, 0)?
            .format("%Y-%m")
            .to_string(),
    )
}

/// Finished recordings with their size and start month, empty sessions (under 1 KB) left out.
fn finished_recordings(dir: &Path) -> Vec<(u64, String, PathBuf)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let is_cast = name.ends_with(".cast") || name.ends_with(".cast.gz");
        let locked = dir.join(format!(".{name}.lock")).exists();
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if !is_cast || locked || size < 1024 {
            continue;
        }
        if let Some(month) = start_month(&entry.path()) {
            found.push((size, month, entry.path()));
        }
    }
    found.sort();
    found
}

/// The median recording of every month Feb to Dec, plus the 3 largest from Sep on (full-screen).
fn sample(dir: &Path) -> Vec<(String, PathBuf)> {
    let all = finished_recordings(dir);
    let mut picks = Vec::new();
    for month in 2..=12 {
        let key = format!("2026-{month:02}");
        let of_month: Vec<_> = all.iter().filter(|(_, m, _)| *m == key).collect();
        if let Some((_, m, p)) = of_month.get(of_month.len() / 2) {
            picks.push((format!("{m} median"), p.clone()));
        }
    }
    let late = all.iter().filter(|(_, m, _)| m.as_str() >= "2026-09");
    for (size, m, p) in late.rev().take(3) {
        picks.push((format!("{m} large, {} MB", size / 1_000_000), p.clone()));
    }
    picks
}

#[test]
fn real_recordings_are_accounted() {
    let dir = match recordings_dir() {
        Ok(dir) => dir,
        Err(why) => {
            eprintln!("SKIPPED real_recordings_are_accounted: {why}, set AGR_RECORDINGS_DIR to a folder of recordings to run it");
            return;
        }
    };
    let picks = sample(&dir);
    assert!(
        !picks.is_empty(),
        "no finished recordings in {}",
        dir.display()
    );
    eprintln!("accounting check on {} recordings", picks.len());
    for (what, path) in picks {
        eprintln!("{what}: {}", path.display());
        assert_recording_accounted(&path);
    }
}

#[test]
fn slash_menu_row_is_chrome_named_slash_menu() {
    let menu = Row::new(
        "  ❯ /model",
        style(Color::Rgb(177, 185, 249), Color::Default),
    );
    let parsed = parse_accounted(&[menu]).unwrap();
    assert_eq!(parsed.rows, vec![RowAccount::Chrome("slash-menu")]);
}

#[test]
fn real_recordings_convert_with_closed_counts() {
    let dir = match recordings_dir() {
        Ok(dir) => dir,
        Err(why) => {
            eprintln!("SKIPPED real_recordings_convert_with_closed_counts: {why}, set AGR_RECORDINGS_DIR to a folder of recordings to run it");
            return;
        }
    };
    // The large recordings are timed in a release build (PLAN stage 8), too slow here.
    for (what, path) in sample(&dir)
        .into_iter()
        .filter(|(w, _)| !w.contains("large"))
    {
        match convert_report(&path) {
            Ok(c) => {
                c.report.check().unwrap_or_else(|e| panic!("{what}: {e}"));
                eprintln!(
                    "{what}: {} entries, {} pages, {} skipped",
                    c.entries.len(),
                    c.report.pages,
                    c.report.pages_skipped.values().sum::<u64>()
                );
            }
            Err(e) => {
                eprintln!("{what}: {e}");
                let text = e.to_string();
                assert!(
                    text.starts_with("no Claude Code turns found"),
                    "{what}: {text}"
                );
            }
        }
    }
}
