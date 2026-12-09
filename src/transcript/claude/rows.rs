//! Anchored row grammars of the measured chrome and group rows (ADR 3.4, stage 5b).
//!
//! Every function matches the whole row, never a prefix: a row that only looks similar is not
//! chrome and stays unknown. Each cites the measured shape in a comment.

use crate::terminal::{CellStyle, Color};
use crate::transcript::Row;

const GREY: Color = Color::Rgb(153, 153, 153);
const ORANGE: Color = Color::Rgb(215, 119, 87);
const RULE_GREY: Color = Color::Rgb(136, 136, 136);
const YELLOW: Color = Color::Rgb(255, 193, 7);
const PURPLE: Color = Color::Rgb(175, 135, 255);
const WHITE: Color = Color::Rgb(255, 255, 255);

/// A cursor over the rest of a row.
struct P<'a>(&'a str);

impl<'a> P<'a> {
    fn eat(&mut self, s: &str) -> bool {
        let Some(rest) = self.0.strip_prefix(s) else {
            return false;
        };
        self.0 = rest;
        true
    }

    /// Eats `s` when it is there, always succeeds.
    fn opt(&mut self, s: &str) -> bool {
        self.eat(s);
        true
    }

    fn eat_any(&mut self, chars: &str) -> bool {
        let Some(c) = self.0.chars().next().filter(|c| chars.contains(*c)) else {
            return false;
        };
        self.0 = &self.0[c.len_utf8()..];
        true
    }

    fn take_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let n = self
            .0
            .chars()
            .take_while(|c| f(*c))
            .map(char::len_utf8)
            .sum();
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        head
    }

    fn digits(&mut self) -> bool {
        !self.take_while(|c| c.is_ascii_digit()).is_empty()
    }

    fn word(&mut self) -> &'a str {
        self.take_while(char::is_alphabetic)
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }

    /// `12`, `1.2k`, `3.4`
    fn number(&mut self) -> bool {
        if !self.digits() {
            return false;
        }
        if self.eat(".") && !self.digits() {
            return false;
        }
        self.eat("k");
        true
    }

    /// `12s`, `1m 20s`, `1h 2m 3s`
    fn duration(&mut self) -> bool {
        let mut units = 0;
        while self.digits() && self.eat_any("hms") {
            units += 1;
            let before = self.0;
            if !(self.eat(" ") && self.0.starts_with(|c: char| c.is_ascii_digit())) {
                self.0 = before;
                break;
            }
        }
        units > 0
    }
}

/// The first cell's colour on the default background. The 256-colour palette of the same look
/// (live recordings of Claude Code 2.1.322 in tmux) is read as the RGB colour it stands for.
fn first_fg(style: &CellStyle) -> Option<Color> {
    let fg = match style.fg {
        Color::Indexed(246) => GREY,
        Color::Indexed(244) => RULE_GREY,
        Color::Indexed(220) => YELLOW,
        other => other,
    };
    (style.bg == Color::Default).then_some(fg)
}

/// Leading spaces of a row, not counting non-breaking spaces.
pub fn indent(text: &str) -> usize {
    text.chars().take_while(|c| *c == ' ').count()
}

/// `↓ 3.2k tokens`
fn tokens(p: &mut P) -> bool {
    p.eat_any("↓↑") && p.eat(" ") && p.number() && p.eat(" tokens")
}

/// `thinking`, `still thinking`, `deep in thought with high effort`, `thought for 2s`
fn phase(p: &mut P) -> bool {
    if p.eat("thought for ") {
        return p.duration();
    }
    let known = [
        "thinking some more",
        "thinking more",
        "thinking",
        "still thinking",
        "deep in thought",
    ];
    if !known.iter().any(|k| p.eat(k)) {
        return false;
    }
    let before = p.0;
    if p.eat(" with ") && !p.word().is_empty() && p.eat(" effort") {
        return true;
    }
    p.0 = before;
    true
}

/// `running Stop hooks… 1/2`
fn running(p: &mut P) -> bool {
    p.eat("running ")
        && !p.take_while(char::is_alphanumeric).is_empty()
        && (p.eat(" hooks… ") || p.eat(" hook… "))
        && p.digits()
        && p.eat("/")
        && p.digits()
}

/// The part in brackets: first an elapsed time or the running hooks, then `· tokens`, `· phase`
/// or `· elapsed` in any order.
fn spinner_suffix(p: &mut P) -> bool {
    if !(p.duration() || running(p)) {
        return false;
    }
    loop {
        let before = p.0;
        if !p.eat(" · ") {
            return true;
        }
        if !(tokens(p) || phase(p) || p.duration()) {
            p.0 = before;
            return false;
        }
    }
}

/// Column 0, a spinner glyph, a verb and `…`, optional bracket. Any colour, it animates (3.4).
pub fn is_spinner(text: &str) -> bool {
    let mut p = P(text);
    if !(p.eat_any("✻✶✳✢✽·") && p.eat(" ")) {
        return false;
    }
    if !(p.eat("Compacting conversation") || !p.word().is_empty()) || !p.eat("…") {
        return false;
    }
    p.done() || (p.eat(" (") && spinner_suffix(&mut p) && p.eat(")") && p.done())
}

/// `[Monday ]11:20 PM`
fn clock(p: &mut P) -> bool {
    let days = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    if days.iter().any(|d| p.eat(d)) && !p.eat(" ") {
        return false;
    }
    p.digits() && p.eat(":") && p.digits() && p.eat(" ") && (p.eat("AM") || p.eat("PM"))
}

/// `✻ Cogitated for 12s · done 2:31 PM[ · 2 shells still running]`, grey (3.4).
pub fn is_timing(row: &Row) -> bool {
    let mut p = P(&row.text);
    if first_fg(&row.first) != Some(GREY) || !p.eat("✻ ") || !p.word().ends_with("ed") {
        return false;
    }
    if !(p.eat(" for ") && p.duration() && p.eat(" · done ") && clock(&mut p)) {
        return false;
    }
    p.done()
        || (p.eat(" · ")
            && p.digits()
            && p.eat(" shell")
            && p.opt("s")
            && p.eat(" still running")
            && p.done())
}

/// `· esc to interrupt`, `· ← for agents`, `· 2 shells`, `· ← 1 agent`
fn status_segment(p: &mut P) -> bool {
    if p.eat("esc to interrupt") || p.eat("← for agents") {
        return true;
    }
    if p.eat("← ") {
        return p.digits() && p.eat(" agent") && p.opt("s");
    }
    p.digits() && p.eat(" shell") && p.opt("s")
}

/// Indent 2, `⏵⏵ <mode> on[ (shift+tab to cycle)]` and segments, yellow or purple (3.4).
pub fn is_status(row: &Row) -> bool {
    let colour = matches!(first_fg(&row.first), Some(YELLOW | PURPLE));
    let Some(body) = row.text.strip_prefix("  ⏵⏵ ") else {
        return false;
    };
    let Some((mode, rest)) = body.split_once(" on") else {
        return false;
    };
    let mode_ok = !mode.is_empty() && mode.chars().all(|c| c.is_ascii_lowercase() || c == ' ');
    let mut p = P(rest);
    p.eat(" (shift+tab to cycle)");
    while p.eat(" · ") {
        if !status_segment(&mut p) {
            return false;
        }
    }
    colour && mode_ok && p.done()
}

/// Indent 96 to 131, `● high · /effort`, `◐ medium · /effort` or
/// `0% until auto-compact · /model <name>`, grey (3.4).
pub fn is_side_hint(row: &Row) -> bool {
    if first_fg(&row.first) == Some(GREY) && TMUX_HINTS.contains(&row.text.trim_start()) {
        return true;
    }
    let n = indent(&row.text);
    let mut p = P(row.text.trim_start());
    let effort =
        p.eat_any("●◐") && p.eat(" ") && !p.word().is_empty() && p.eat(" · /effort") && p.done();
    let mut q = P(row.text.trim_start());
    let compact = q.digits() && q.eat("% until auto-compact · /model ") && !q.done();
    (96..=131).contains(&n) && first_fg(&row.first) == Some(GREY) && (effort || compact)
}

/// What Claude Code says in the side hint slot inside tmux (measured on live casts of 2.1.322).
const TMUX_HINTS: [&str; 2] = [
    "tmux detected · scroll with PgUp/PgDn · or add 'set -g mouse on' to ~/.tmux.conf for wheel scroll",
    "tmux focus-events off · add 'set -g focus-events on' to ~/.tmux.conf and reattach for focus tracking",
];

/// The three rows of the startup banner, only chrome as a whole run (3.4).
pub fn is_banner(rows: &[Row]) -> bool {
    let [one, two, three] = rows else {
        return false;
    };
    let logo = |t: &str| t.chars().all(|c| "▗▖▘▝ ".contains(c));
    let first = one
        .text
        .split_once("  Claude Code v")
        .is_some_and(|(logo_part, version)| {
            let mut p = P(version);
            logo(logo_part)
                && logo_part.starts_with('▗')
                && p.digits()
                && p.eat(".")
                && p.digits()
                && p.eat(".")
                && p.digits()
                && p.done()
        });
    let second = indent(&two.text) == 11
        && two.text.ends_with(" · Claude Team")
        && two.text.trim().len() > " · Claude Team".len();
    let third = three.text.starts_with(" ▘▘   ▝▝   ")
        && three.text.len() > " ▘▘   ▝▝   ".len()
        && indent(&three.text) == 1;
    first
        && second
        && third
        && first_fg(&one.first) == Some(ORANGE)
        && first_fg(&two.first) == Some(GREY)
        && first_fg(&three.first) == Some(ORANGE)
}

/// Column 0, yellow, `⚠ <text>` (3.4).
pub fn is_warning(row: &Row) -> bool {
    first_fg(&row.first) == Some(YELLOW)
        && row.text.strip_prefix("⚠ ").is_some_and(|t| !t.is_empty())
}

/// Indent 2, white, `⚠ Usage limit reached · limit resets <time>` (3.4).
pub fn is_usage_warning(row: &Row) -> bool {
    first_fg(&row.first) == Some(WHITE)
        && row
            .text
            .strip_prefix("  ⚠ Usage limit reached · limit resets ")
            .is_some_and(|t| !t.is_empty())
}

/// Grey rows at indent 2 or 5 after a warning, up to a blank row (3.4).
pub fn is_warning_continuation(row: &Row) -> bool {
    let n = indent(&row.text);
    first_fg(&row.first) == Some(GREY) && (n == 2 || n == 5) && !row.text.trim().is_empty()
}

/// Indent 2, grey, exactly `ctrl+x ctrl+s to send now` (3.4).
pub fn is_send_hint(row: &Row) -> bool {
    // Drawn on the prompt background too when it sits in the box of a queued prompt.
    let on_prompt_bg = super::markers::is_prompt_bg(&row.first) && row.first.fg == GREY;
    (first_fg(&row.first) == Some(GREY) || on_prompt_bg)
        && row.text == "  ctrl+x ctrl+s to send now"
}

/// Indent 5, grey, exactly `(ctrl+b to run in background)`: the hint under a running shell command
/// (measured 2026-12-04 on 22 of 35 archive recordings, ADR 3.4). The caller checks it sits under
/// a running tool.
pub fn is_ctrl_b_hint(row: &Row) -> bool {
    first_fg(&row.first) == Some(GREY) && row.text == "     (ctrl+b to run in background)"
}

/// Indent 5, grey, exactly `/usage-credits to request more usage from your admin.`: the second
/// sentence of the spend limit notice (ADR 3.4, decision 45). The caller checks it sits under
/// the `⎿  You've hit your individual spend limit` row.
pub fn is_usage_credits_hint(row: &Row) -> bool {
    first_fg(&row.first) == Some(GREY)
        && row.text == "     /usage-credits to request more usage from your admin."
}

/// `Task "<description>" still running in background`, the text after a grey `⏺` (decision 45).
pub fn is_task_still_running(text: &str) -> bool {
    text.strip_prefix("Task \"")
        .and_then(|t| t.strip_suffix("\" still running in background"))
        .is_some_and(|d| !d.is_empty() && !d.contains('"'))
}

/// `All background agents stopped`, the text after a red `⏺` (decision 45).
pub fn is_agents_stopped(text: &str) -> bool {
    text == "All background agents stopped"
}

const ORG_CONFIG_TEXT: &str = "Your organization may apply global configuration to Claude Code. These settings are centrally managed by your IT administrator.";

/// The shortest cut seen on the archive (10 rows, 4 shapes): `Your organization may apply…`, the
/// 27 characters before the `…`.
const ORG_CONFIG_SHORTEST_CUT: usize = 27;

/// The collapsed text of a grey `⏺` block is the whole organization notice, or its start cut with
/// `…` (decision 45). A start without the `…` is no notice.
pub fn is_org_config(collapsed: &str) -> bool {
    collapsed == ORG_CONFIG_TEXT
        || collapsed.strip_suffix('…').is_some_and(|start| {
            start.chars().count() >= ORG_CONFIG_SHORTEST_CUT && ORG_CONFIG_TEXT.starts_with(start)
        })
}

/// `⎿  UserPromptSubmit hook [<name>] timed out after <n>s — output discarded. Raise the hook's
/// "timeout" to allow more time.`, the row text (decision 45). The caller checks it sits under a
/// `Background command … completed` row.
pub fn is_hook_timeout_note(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("⎿  UserPromptSubmit hook [") else {
        return false;
    };
    let Some((name, rest)) = rest.split_once("] timed out after ") else {
        return false;
    };
    let Some((secs, tail)) = rest.split_once("s — ") else {
        return false;
    };
    !name.is_empty()
        && !secs.is_empty()
        && secs.bytes().all(|b| b.is_ascii_digit())
        && tail == "output discarded. Raise the hook's \"timeout\" to allow more time."
}

/// `Running 1 shell command…` or `Running 2 shell commands · 3s…`, the whole row without its dot
/// (the dot blinked off in the first frame, there is no frame before to restore it from). Only a
/// running shell group, with a count of at least 1, whole row.
pub fn is_running_group_text(trimmed: &str) -> bool {
    let Some(label) = trimmed.strip_suffix('…') else {
        return false;
    };
    let label = match label.rsplit_once(" · ") {
        Some((head, tail)) if is_counter(tail) => head,
        _ => label,
    };
    let Some(rest) = label.strip_prefix("Running ") else {
        return false;
    };
    let Some((count, tail)) = rest.split_once(' ') else {
        return false;
    };
    count.bytes().all(|b| b.is_ascii_digit())
        && count.parse::<u32>().is_ok_and(|n| n > 0)
        && (tail == "shell command" || tail == "shell commands")
}

fn is_counter(tail: &str) -> bool {
    tail.split(' ').all(|part| {
        let digits = part.trim_end_matches(['s', 'm', 'h']);
        !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && part.len() == digits.len() + 1
    })
}

/// Indent 2 after a blank row, grey, `Thought for 2s` (3.4, 6.5).
pub fn is_thought(text: &str) -> bool {
    let mut p = P(text.strip_prefix("  ").unwrap_or(""));
    p.eat("Thought for ") && p.duration() && p.done()
}

/// The last row of a thinking summary block ends in a grey ` ·` NBSP `summary` (measured 2026-12-03
/// on an inline resume, 22 blocks, each equal to a `thinking` entry of the transcript).
pub fn ends_thinking_summary(text: &str) -> bool {
    const TAIL: &str = "·\u{a0}summary";
    text == TAIL || text.ends_with(&format!(" {TAIL}"))
}

/// The first row of a task notification: `Background command "x"` or `Agent "x" finished` (measured
/// 2026-12-03, 5 background commands and 1 agent on two inline resumes, ADR 3.4).
pub fn is_notification_head(text: &str) -> bool {
    text.starts_with("Background command \"") || text.starts_with("Agent \"")
}

/// `✢ Pontificating… pattern delete, risky`: a spinner row that carries the thinking text after
/// the verb (measured on a live recording of Nov 2026). The glyph is a spinner frame, white `⏺`
/// is one of them. The verb is a capitalised word in `ing`, so an answer that starts with
/// `Okay…` is none.
pub fn is_spinner_with_text(text: &str) -> bool {
    let Some(rest) = text.strip_prefix(['✻', '✶', '✳', '✢', '✽', '·', '⏺']) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(' ') else {
        return false;
    };
    let Some((verb, text)) = rest.split_once("… ") else {
        return false;
    };
    let capital = verb.chars().next().is_some_and(char::is_uppercase);
    capital
        && verb.ends_with("ing")
        && verb.chars().all(char::is_alphabetic)
        && !text.trim().is_empty()
        && !text.starts_with('(')
}

/// The elapsed time a spinner row shows in its brackets, `✻ Moonwalking… (running hooks… 0/2 ·
/// 0s)` is 0, `✢ Ideating… (4m 23s · ↓ 2.4k tokens)` is 263 seconds.
pub fn spinner_clock(text: &str) -> Option<u64> {
    let body = text
        .strip_prefix(['✻', '✶', '✳', '✢', '✽', '·'])?
        .strip_prefix(' ')?;
    let (verb, rest) = body.split_once('…')?;
    let capital = verb.chars().next().is_some_and(char::is_uppercase);
    if !capital || !verb.chars().all(char::is_alphabetic) {
        return None;
    }
    let inside = rest.trim().strip_prefix('(')?.strip_suffix(')')?;
    inside.split(" · ").find_map(duration_seconds)
}

/// `0s`, `39s`, `4m 23s`, `1h 2m`: seconds, `None` for anything else.
fn duration_seconds(part: &str) -> Option<u64> {
    let mut total = 0;
    let mut seen = false;
    for token in part.split(' ') {
        let unit = token.chars().last()?;
        let digits = token.strip_suffix(unit)?;
        let n: u64 = digits.parse().ok()?;
        total += n * match unit {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            _ => return None,
        };
        seen = true;
    }
    seen.then_some(total)
}

/// `✻ Resuming conversation…`: the whole row, loading a resumed session (measured on live casts of
/// Claude Code 2.1.322 and on both Dec 3 inline resume recordings, ADR 6.7).
pub fn is_resuming_spinner(text: &str) -> bool {
    let body = text.trim_start();
    let Some(rest) = body.strip_prefix(['✻', '✶', '✳', '✢', '✽', '·']) else {
        return false;
    };
    rest.trim_start_matches(' ')
        .strip_prefix("Resuming conversation…")
        == Some("")
        && rest.starts_with(' ')
}

/// A row of `─` only, 20 or more: the input box border drawn alone when a dialog or a redraw
/// leaves one of the two rules behind (measured on the live casts of 2.1.322, 12 in one session).
pub fn is_full_width_rule(text: &str) -> bool {
    text.chars().count() >= 20 && text.chars().all(|c| c == '─')
}

/// One clause of a folded group: `Ran 2 shell commands`, `listed 1 directory`, `read 3 files`,
/// `searched for 2 patterns`. The first clause of a row starts with a capital letter.
fn group_clause(p: &mut P, first: bool) -> bool {
    let lead = |word: &str| {
        if first {
            word.to_string()
        } else {
            word.to_lowercase()
        }
    };
    let phrase =
        |p: &mut P, verb: &str, noun: &str| p.eat(&lead(verb)) && p.digits() && p.eat(noun);
    if phrase(p, "Ran ", " shell command")
        || phrase(p, "Read ", " file")
        || phrase(p, "Searched for ", " pattern")
    {
        return p.opt("s");
    }
    phrase(p, "Listed ", " director") && (p.eat("y") || p.eat("ies"))
}

/// `Ran 2 shell commands`, `Listed 1 directory`, `Searched for 2 patterns, read 1 file` and the
/// like, optionally with `(ctrl+o to expand)`: the whole row (3.4, 6.5, measured on the archive and
/// on live casts of 2.1.322).
pub fn is_counted_group(text: &str) -> bool {
    let mut p = P(text.strip_prefix("  ").unwrap_or(""));
    if !group_clause(&mut p, true) {
        return false;
    }
    while p.eat(", ") {
        if !group_clause(&mut p, false) {
            return false;
        }
    }
    p.opt(" (ctrl+o to expand)");
    p.done()
}

/// The finished form of a running label, to find the row that replaced it: `Running 3 shell
/// commands · 4s…` gives `Ran 3 shell command`, `Calling bifrost 2 times…` gives `Called bifrost
/// 2 times`, `Reading 1 file…` gives `Read 1 file`, `Searching for 1 pattern…` gives `Searched for
/// 1 pattern`, `Listing 1 directory…` gives `Listed 1 director`.
pub fn finished_form(text: &str) -> Option<String> {
    let text = text.strip_suffix(" (ctrl+o to expand)").unwrap_or(text);
    let body = text.split(" · ").next()?.trim_end_matches('…').trim_end();
    if let Some(rest) = body.strip_prefix("Running ") {
        let n = rest.split(' ').next()?;
        return rest
            .contains("shell command")
            .then(|| format!("Ran {n} shell command"));
    }
    for (running, done, cut) in [
        ("Calling ", "Called ", ""),
        ("Reading ", "Read ", ""),
        ("Searching for ", "Searched for ", ""),
    ] {
        if let Some(rest) = body.strip_prefix(running) {
            return (!rest.is_empty()).then(|| format!("{done}{rest}{cut}"));
        }
    }
    let rest = body.strip_prefix("Listing ")?;
    rest.starts_with(|c: char| c.is_ascii_digit()).then(|| {
        format!(
            "Listed {}",
            rest.trim_end_matches(['y', 's']).trim_end_matches("ie")
        )
    })
}

/// A footer rule: only `─`, or `─` runs around ` <title> ` in grey (3.4).
pub fn is_titled_rule(row: &Row) -> bool {
    let t = row.text.as_str();
    let rest = t.trim_start_matches('─');
    if rest.len() == t.len() || rest.is_empty() {
        return rest.is_empty() && !t.is_empty();
    }
    let title = rest.trim_end_matches('─');
    let tail = &rest[title.len()..];
    first_fg(&row.first) == Some(RULE_GREY)
        && title.len() > 2
        && title.starts_with(' ')
        && title.ends_with(' ')
        && !tail.is_empty()
        && !title.contains('─')
}

/// The version in the first banner row, `2.1.322` from `▗ ▗   ▖ ▖  Claude Code v2.1.322`.
pub fn banner_version(text: &str) -> Option<String> {
    let (logo_part, version) = text.split_once("  Claude Code v")?;
    let mut p = P(version);
    let ok = logo_part.starts_with('▗')
        && p.digits()
        && p.eat(".")
        && p.digits()
        && p.eat(".")
        && p.digits()
        && p.done();
    ok.then(|| version.to_string())
}

/// `1 new message (click) ↓` or `3 new messages (click) ↓`: the pill Claude Code draws over the
/// bottom row of the conversation while the user has scrolled up, it may sit inside a text row
/// (measured on 7 archive recordings, ADR 3.4).
pub fn has_new_messages_pill(text: &str) -> bool {
    text.match_indices(" (click) ↓").any(|(at, _)| {
        let before = &text[..at];
        let count = before
            .strip_suffix(" new messages")
            .or_else(|| before.strip_suffix(" new message"));
        count.is_some_and(|c| c.ends_with(|d: char| d.is_ascii_digit()))
    })
}
