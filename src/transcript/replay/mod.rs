//! Replays a recording into a terminal buffer and routes what it shows (ADR 6.2, 6.3).
//!
//! Outside the alternate screen the rows that scroll off are inline rows, inside it the screen
//! at each complete frame is a page. The replay holds no agent knowledge, the `Agent` does.

mod canvas;
mod flush;
mod inline;
mod page;
mod repaint;
mod scroll;

use super::{ms_from_secs, Agent, Block, Entry, Ledger, NextEvent, Repeat, Report};
use crate::asciicast::{AsciicastFile, Event};
use crate::terminal::{Cell, ScreenEvent, TerminalBuffer};
use inline::Inline;

struct Replay<'a> {
    agent: &'a dyn Agent,
    buf: TerminalBuffer,
    in_alt: bool,
    now_ms: u64,
    /// The index of the cast event being replayed (a strip names it, ADR 69).
    event_idx: u64,
    /// `AGR_RC_OFF` is set: no strip block is known by its window block id (ADR 69), the output is
    /// the one before RC. For the gate measure, which needs the gaps RC removes.
    rc_off: bool,
    ledger: Ledger,
    report: Report,
    inline: Inline,
    /// The row texts of the last full-screen frame, to add only the rows that changed.
    last_rows: Vec<String>,
    prev_page: Option<Vec<super::Row>>,
    /// The overlay frames since the last placed page (scroll.rs).
    scroll: scroll::Scroll,
    /// The input box of the last screen held typed text.
    typed: bool,
    /// The working indicator's clock of the last screen.
    clock: Option<u64>,
    /// A prompt drawn the way a submitted one is was seen, so the grey of a queued prompt can be
    /// trusted (decision 55).
    palette: bool,
    /// The screen before a full repaint, which is drawn by this event and the ones after it that
    /// follow without a pause.
    repainting: Option<Vec<(super::Row, u64)>>,
    /// A `Resuming conversation…` row was on screen and the burst it opened is not closed yet.
    loading_seen: bool,
    /// The row canvas of placed pages, window block ids per row (ADR 69).
    canvas: canvas::Canvas,
}

/// The entries of the recording and the totals, which are checked to close in every build.
pub(super) fn run(file: &AsciicastFile, agent: &dyn Agent) -> Result<(Vec<Entry>, Report), String> {
    let (cols, rows) = file.terminal_size();
    let buf = TerminalBuffer::new(cols as usize, rows as usize);
    let mut replay = Replay {
        agent,
        inline: Inline::new(&buf),
        last_rows: Vec::new(),
        buf,
        in_alt: false,
        now_ms: 0,
        event_idx: 0,
        rc_off: std::env::var_os("AGR_RC_OFF").is_some_and(|v| !v.is_empty()),
        ledger: Ledger::settling(2),
        report: Report::default(),
        prev_page: None,
        scroll: scroll::Scroll::default(),
        typed: false,
        clock: None,
        palette: false,
        repainting: None,
        loading_seen: false,
        canvas: canvas::Canvas::new(cols as usize),
    };
    replay.report.widths.push(cols as usize);
    if agent.resumes_at_start(file.header.command.as_deref().unwrap_or("")) {
        replay.ledger.trigger_redraw();
    }
    for (i, event) in file.events.iter().enumerate() {
        replay.now_ms += ms_from_secs(event.time);
        replay.event_idx = i as u64;
        replay.event(event, file.events.get(i + 1))?;
    }
    replay.finish()
}

impl Replay<'_> {
    /// A prompt in the grey of a queued message is queued for a measured version of a recording
    /// that proves the palette, else the other marks decide.
    pub(super) fn resolve_grey(&self, block: &mut Block) {
        let fallback = match block.repeat {
            Some(Repeat::Grey) => None,
            Some(Repeat::GreyInferred) => Some(Repeat::Inferred),
            _ => return,
        };
        let trusted = self.palette
            && self
                .report
                .version
                .as_deref()
                .is_some_and(|v| self.agent.grey_prompts_are_queued(v));
        block.repeat = if trusted {
            Some(Repeat::Queued)
        } else {
            fallback
        };
    }

    fn event(&mut self, event: &Event, next: Option<&Event>) -> Result<(), String> {
        if event.is_resize() {
            if let Some((c, r)) = event.parse_resize() {
                self.buf.resize(c as usize, r as usize);
                self.canvas.resize(c as usize);
                if !self.report.widths.contains(&(c as usize)) {
                    self.report.widths.push(c as usize);
                }
                self.inline.resize(c as usize, r as usize, self.now_ms);
            }
        } else if event.is_output() {
            let next = next.map(|n| NextEvent {
                delay_ms: ms_from_secs(n.time),
                data: &n.data,
            });
            self.output(&event.data, next.as_ref())?;
        }
        Ok(())
    }

    fn output(&mut self, data: &str, next: Option<&NextEvent>) -> Result<(), String> {
        if self.repainting.is_none()
            && !self.in_alt
            && repaint::is_full_repaint(data, self.buf.height())
        {
            self.repainting = Some(self.screen_rows());
        }
        let mut seen = Vec::new();
        self.buf.process_with_events(data, &mut |e| seen.push(e));
        let mut queued = false;
        for event in seen {
            match event {
                ScreenEvent::Scrolled { row, top, bottom } => {
                    queued |= self.scrolled(&row, top, bottom)
                }
                ScreenEvent::ScrollbackCleared => self.cleared()?,
                ScreenEvent::AltScreen(on) => self.in_alt = on,
            }
        }
        if self.in_alt {
            let mut complete = self.agent.frame_complete(data, next, self.buf.height());
            if !complete && self.agent.single_park(data, next, self.buf.height()) {
                // The panel has the focus: a frame that ends with one park is a screen as well.
                let rows: Vec<super::Row> =
                    self.screen_rows().into_iter().map(|(r, _)| r).collect();
                complete = self.agent.panel_focus(&rows);
            }
            if !complete && next.is_none_or(|n| n.delay_ms > 0) {
                // A frame that is no page, like a dialog drawn without the park pair.
                let rows: Vec<super::Row> =
                    self.screen_rows().into_iter().map(|(r, _)| r).collect();
                self.note_seen(&rows);
                if self.burst_matters(data) {
                    self.watch_resuming(&rows);
                }
            }
            return if complete { self.page() } else { Ok(()) };
        }
        self.inline.update(&mut self.buf, self.now_ms);
        // Half the screen going blank at once is a screen clear, the history is reprinted.
        let cleared = self.inline.erased.len() >= self.buf.height() / 2;
        if self.repainting.is_some() || queued || cleared {
            self.inline.erased.clear();
            self.inline.overwritten.clear();
        }
        if next.is_none_or(|n| n.delay_ms > 0) {
            if let Some(before) = self.repainting.take() {
                return self.repainted(before);
            }
            self.keep_erased()?;
            // The rows are kept per event, the burst can be opened later by a block seen late.
            let rows = std::mem::take(&mut self.inline.rows);
            self.watch_burst(&rows);
            self.inline.rows = rows;
        }
        if queued {
            self.flush(false)?;
        }
        Ok(())
    }

    /// A row left the screen. Only a scroll of the whole screen is a transcript row.
    fn scrolled(&mut self, row: &[Cell], top: usize, bottom: usize) -> bool {
        if self.in_alt {
            self.report.scrolled_in_alt += 1;
            return false;
        }
        let ms = self.inline.scrolled(row, top, bottom, self.now_ms);
        if top != 0 || bottom + 1 != self.buf.height() {
            self.report.scrolled_partial += 1;
            return false;
        }
        self.inline.pending.push((super::Row::from_cells(row), ms));
        self.report.scrolled_rows += 1;
        true
    }

    /// The history is reprinted next, the rows seen so far are final.
    fn cleared(&mut self) -> Result<(), String> {
        self.flush(true)?;
        self.ledger.scrollback_cleared();
        Ok(())
    }

    fn finish(mut self) -> Result<(Vec<Entry>, Report), String> {
        if let Some(before) = self.repainting.take() {
            self.repainted(before)?;
        }
        if !self.in_alt && self.report.pages_parsed == 0 {
            self.queue_end_rows();
        }
        self.flush_strip()?;
        self.ledger.strip_took_last();
        self.flush(true)?;
        self.ledger.close()?;
        let rc = self.ledger.rc_take();
        self.report.ledger = *self.ledger.counts();
        for text in self.ledger.silent_exits() {
            let head: String = text.chars().take(80).collect();
            eprintln!("warning: a block left the live window or lost its text without a turn or a gap: {head:?}");
        }
        let mut seen: Vec<String> = self.inline.seen.iter().cloned().collect();
        seen.sort();
        self.report.screen_texts = seen;
        let agent = self.agent;
        let done = self.ledger.finish_counted(
            &|text| agent.chrome_rule(text),
            &|text| agent.call_key(text),
            &|head| agent.call_count(head),
        );
        self.report.lossy = done.lossy_rows;
        self.report.drop_log = done.drop_log;
        self.report.lossy_unshown = Ledger::lossy_unshown(&done.unshown);
        self.report.unshown_texts = done.unshown;
        let mut entries = done.entries;
        self.report.rc = std::mem::take(&mut self.canvas.counts);
        self.report.rc_known = rc_holders(&rc, &mut entries, &mut self.report.rc);
        self.report.rc_blocks = rc
            .blocks
            .iter()
            .map(|b| (b.event, b.first_row, b.fate, b.by_id))
            .collect();
        self.report.rc_redraws = rc
            .redraws
            .iter()
            .map(|(t, text, strips)| (*t, text_sha(text), strips.clone()))
            .collect();
        self.report.check()?;
        let versioned = done.versions;
        self.report.dropped = done.dropped;
        self.report.fated = done.fated;
        self.report.fate_holders = done.fate_holders;
        self.report.fate_places = done.fate_places;
        self.report.scrollback_redraw = done.scrollback_redraw;
        self.report.versioned = versioned;
        Ok((entries, self.report))
    }

    /// An inline recording ends with conversation rows still on the screen.
    fn queue_end_rows(&mut self) {
        let screen: Vec<(super::Row, u64)> = (0..self.buf.height())
            .filter_map(|r| self.inline.screen_row(&self.buf, r))
            .collect();
        let rows: Vec<super::Row> = screen.iter().map(|(row, _)| row.clone()).collect();
        let n = self.agent.end_rows(&rows).len();
        self.report.end_rows += n as u64;
        self.inline.pending.extend(screen.into_iter().take(n));
    }
}

/// ADR 69: each strip block known by id names the entry of its window block id that holds its rows
/// whole. When none does (`rc_holder_missing`) the block is written as a gap at the end, so no
/// text is lost; by RC-PLAN 2.5 every holder is an item `finish_all` writes, so this stays at 0.
fn rc_holders(
    rc: &crate::transcript::ledger::RcLog,
    entries: &mut Vec<Entry>,
    counts: &mut std::collections::BTreeMap<&'static str, u64>,
) -> Vec<super::RcRecord> {
    use crate::transcript::ledger::{holds_run, text_rows};
    for (k, v) in &rc.counts {
        *counts.entry(k).or_default() += v;
    }
    let mut out = Vec::new();
    for k in &rc.known {
        let holder = entries
            .iter()
            .find(|e| {
                e.block() == Some(k.id)
                    && e.text().is_some_and(|t| holds_run(&text_rows(t), &k.rows))
            })
            .map(Entry::seq);
        if holder.is_none() {
            *counts.entry("rc_holder_missing").or_default() += 1;
            entries.push(Entry::unclassified(
                entries.len() as u64,
                k.time_ms,
                &k.text,
            ));
        }
        out.push(super::RcRecord {
            time_ms: k.time_ms,
            id: k.id,
            rows: k.rows.len(),
            placed: k.placed,
            scrollback: k.scrollback,
            holder_seq: holder,
            text_sha: text_sha(&k.text),
            event: k.event,
            first_row: k.first_row,
        });
    }
    out
}

/// The sha256 of a text with whitespace collapsed, hex.
fn text_sha(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
