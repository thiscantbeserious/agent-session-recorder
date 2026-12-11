//! How a command shown on screen under a row (`⎿  $ cmd`) is compared with the `command` of a
//! `Bash` call (ADR 8, decision 39). Exactly five normalisations, nothing else:
//!
//! 1. Whitespace runs collapse to one space and are never removed.
//! 2. At a screen line break the rows join with or without a space.
//! 3. A trailing `…` makes the shown part a prefix of the command, it must hold the program and
//!    one more word, else the row is `unverified`.
//! 4. Only the measured suffix `(<dur>[ · N lines])` is stripped.
//! 5. A leading `cd <cwd> && ` (or `; `) may be missing, only when `<cwd>` is the entry's `cwd`.

use super::transcript::collapse;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Verdict {
    Match,
    /// Cut to less than the program and one word: neither matched nor wrong.
    Unverified,
    No,
}

/// `6s`, `1m 42s`, `2h`.
fn is_duration(text: &str) -> bool {
    let mut any = false;
    for part in text.split(' ') {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        let unit = &part[digits.len()..];
        if digits.is_empty() || unit.len() != 1 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        any = true;
    }
    any
}

/// The text without a trailing `(<dur>[ · N lines])`, `None` when it has none.
fn without_suffix(text: &str) -> Option<&str> {
    let inner = text.strip_suffix(')')?;
    let (head, inner) = inner.rsplit_once(" (")?;
    let (dur, lines) = match inner.split_once(" · ") {
        Some((d, l)) => (d, Some(l)),
        None => (inner, None),
    };
    let lines_ok = lines.is_none_or(|l| {
        l.split_once(' ').is_some_and(|(n, word)| {
            !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && matches!(word, "line" | "lines")
        })
    });
    (is_duration(dur) && lines_ok).then_some(head)
}

/// The rows of the shown command: `$` and the indent gone, whitespace collapsed, the suffix cut
/// off (it may have wrapped onto the last row) and the `…` noted.
fn shown_rows(under: &str) -> (Vec<String>, bool) {
    let mut rows: Vec<String> = under
        .lines()
        .map(collapse)
        .filter(|r| !r.is_empty())
        .collect();
    if let Some(first) = rows.first_mut() {
        if let Some(rest) = first.strip_prefix('$') {
            *first = rest.trim_start().to_string();
        }
    }
    // The suffix is on the last row, or wrapped from the one before.
    for take in [1, 2] {
        if rows.len() < take {
            break;
        }
        let at = rows.len() - take;
        let joined = rows[at..].join(" ");
        let Some(head) = without_suffix(&joined) else {
            continue;
        };
        let first_len = rows[at].len();
        let head = head.to_string();
        rows.truncate(at);
        match head.get(first_len + 1..) {
            Some(second) if take == 2 && !second.is_empty() => {
                rows.push(head[..first_len].to_string());
                rows.push(second.to_string());
            }
            _ if take == 2 => rows.push(head.chars().take(first_len).collect()),
            _ => rows.push(head),
        }
        break;
    }
    let cut = rows.last().is_some_and(|r| r.ends_with('…'));
    if cut {
        if let Some(last) = rows.last_mut() {
            *last = last.trim_end_matches('…').trim_end().to_string();
        }
    }
    (rows, cut)
}

/// The rows follow the command from `at`, a break between two rows is a space or nothing.
fn follows(rows: &[String], command: &str, cut: bool) -> bool {
    let mut at = 0;
    for (i, row) in rows.iter().enumerate() {
        if !command[at..].starts_with(row.as_str()) {
            return false;
        }
        at += row.len();
        if i + 1 < rows.len() && command[at..].starts_with(' ') {
            at += 1;
        }
    }
    cut || at == command.len()
}

/// The command with a leading `cd <cwd> && ` or `cd <cwd>; ` taken off, when `<cwd>` is `cwd`.
fn without_cd<'a>(command: &'a str, cwd: &str) -> Option<&'a str> {
    let rest = command.strip_prefix("cd ")?.strip_prefix(cwd)?;
    rest.strip_prefix(" && ")
        .or_else(|| rest.strip_prefix("; "))
        .or_else(|| rest.strip_prefix(';'))
}

/// Compares the text under a row with one `Bash` command of an entry that ran in `cwd`.
pub(super) fn compare(under: &str, command: &str, cwd: &str) -> Verdict {
    let (rows, cut) = shown_rows(under);
    if rows.is_empty() {
        return Verdict::No;
    }
    let command = collapse(command);
    let mut candidates = vec![command.as_str()];
    candidates.extend(without_cd(&command, cwd).filter(|_| !cwd.is_empty()));
    if !candidates.iter().any(|c| follows(&rows, c, cut)) {
        return Verdict::No;
    }
    let words: usize = rows.iter().map(|r| r.split(' ').count()).sum();
    if cut && words < 2 {
        Verdict::Unverified
    } else {
        Verdict::Match
    }
}
