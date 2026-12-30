//! Full-screen pages: the screen at a complete frame.

use super::scroll::Cover;
use super::Replay;
use crate::transcript::{Page, Row, RowAccount};

impl Replay<'_> {
    /// A turn starts: the input box held text and is empty now, and the working indicator
    /// starts counting again (it is new, or its clock went down). A message sent while the agent
    /// works clears the box too, but the clock keeps counting up.
    fn note_submit(&mut self, rows: &[Row]) {
        let typed = self
            .agent
            .input_text(rows)
            .is_some_and(|text| !text.is_empty());
        let clock = self.agent.turn_clock(rows);
        let restarted = match (self.clock, clock) {
            (Some(before), Some(now)) => now < before,
            (None, Some(now)) => now == 0,
            _ => false,
        };
        if self.typed && !typed && restarted {
            self.ledger.note_submit();
            self.report.turn_starts += 1;
        }
        self.typed = typed;
        self.clock = clock;
    }

    /// What every frame showed, parsed or not: overlay pages and frames that are no page are on
    /// screen too.
    pub(super) fn note_seen(&mut self, rows: &[Row]) {
        for (i, row) in rows.iter().enumerate() {
            if row.text.is_empty() || self.last_rows.get(i) == Some(&row.text) {
                continue;
            }
            self.inline.seen.insert(row.text.trim().to_string());
        }
        self.last_rows = rows.iter().map(|r| r.text.clone()).collect();
    }

    /// Reads the screen as a page, or skips it by a named rule (ADR 6.3). Every page ends
    /// as exactly one of parsed or skipped.
    pub(super) fn page(&mut self) -> Result<(), String> {
        let mut rows: Vec<Row> = (0..self.buf.height())
            .filter_map(|r| self.buf.row(r))
            .map(Row::from_cells)
            .collect();
        if let Some(previous) = &self.prev_page {
            self.agent.restore_blinked(&mut rows, previous);
        }
        self.note_submit(&rows);
        self.report.pages += 1;
        self.note_seen(&rows);
        self.note_version(&rows);
        self.watch_resuming(&rows);
        // The idle time is kept for a trigger found late, the burst closes after the page is read.
        let idle = self.idle_now(&rows);
        if idle {
            self.ledger.note_idle(self.now_ms);
        }
        let was_open = self.ledger.burst_open();
        self.palette |= self.agent.shows_submitted_prompt(&rows);
        // The conversation above the footer is what the last page had: nothing to parse. Typing in
        // the input box or a spinner changes the screen and not the conversation.
        let conversation = self.agent.end_rows(&rows);
        if conversation.len() < rows.len() && self.prev_page.as_deref() == Some(conversation) {
            self.report.skip_page("same-page");
            self.ledger.repeat_frame();
            self.close_burst(idle);
            return Ok(());
        }
        match self.agent.parse_page(&rows)? {
            Page::NoFooter => {
                self.report.skip_page("no-footer");
                // A menu or dialog over the screen: the rows above it can still show a call the
                // window holds as running in its finished state.
                let parsed = self.agent.parse(&rows)?;
                self.ledger.finish_running_from(&parsed.blocks);
            }
            Page::Overlay => {
                self.report.skip_page("overlay");
                // Old content is already known, new rows must not vanish if this page is the last.
                let shown = self.agent.overlay_rows(&rows);
                let conversation = self.agent.end_rows(&shown);
                let parsed = self.agent.parse(conversation)?;
                let (drawn, cover) = self.drawn(self.agent.end_rows(&rows));
                let agent = self.agent;
                let restore = |now: &mut [Row], before: &[Row]| agent.restore_blinked(now, before);
                if let Some(strip) = self.scroll.add(&drawn, &cover, self.now_ms, &restore, true) {
                    self.give_strip(strip)?;
                }
                self.ledger.finish_running_from(&parsed.blocks);
            }
            Page::Blocks {
                parsed,
                conversation_rows,
            } => {
                let conversation = rows[..conversation_rows].to_vec();
                if self.prev_page.as_ref() == Some(&conversation) {
                    self.report.skip_page("same-page");
                    self.ledger.repeat_frame();
                    self.close_burst(idle);
                    return Ok(());
                }
                self.report.pages_parsed += 1;
                self.report.page_rows += rows.len() as u64;
                self.report.tally(&parsed.rows);
                self.report.blocks_fed += parsed.blocks.len() as u64;
                let forms = self.drawn_blocks(&rows[..conversation_rows], &parsed);
                let (held, fed): (Vec<_>, Vec<_>) = parsed
                    .blocks
                    .iter()
                    .cloned()
                    .zip(forms)
                    .map(|(mut b, f)| {
                        self.resolve_grey(&mut b);
                        (b, f)
                    })
                    .partition(|(b, _)| b.repeat.is_some());
                let held: Vec<_> = held.into_iter().map(|(b, _)| b).collect();
                let (blocks, drawn): (Vec<_>, Vec<_>) = fed.into_iter().unzip();
                held.iter().for_each(|b| self.ledger.hold(b, self.now_ms));
                let agent = self.agent;
                let placed = self
                    .ledger
                    .align_drawn(&blocks, &drawn, self.now_ms, &|text| agent.call_key(text))?;
                if placed {
                    self.flush_strip()?;
                    let (drawn, cover) = self.drawn(&conversation);
                    self.scroll.place(&drawn, &cover);
                } else {
                    self.unplaced(&conversation, &parsed.rows)?;
                }
                self.prev_page = Some(conversation);
                self.look_for_resume();
                self.close_burst(idle && was_open);
            }
        }
        Ok(())
    }

    /// Per block fed to the ledger the rule of the chrome table when every row of that block was
    /// drawn as a table form (by row position on this page), else `None`.
    fn drawn_blocks(
        &self,
        rows: &[Row],
        parsed: &super::super::Parsed,
    ) -> Vec<Option<&'static str>> {
        let forms = self.agent.drawn_forms(rows);
        let mut rule: Vec<Option<Option<&'static str>>> = vec![None; parsed.blocks.len()];
        for (row, account) in parsed.rows.iter().enumerate() {
            if let RowAccount::InBlock(b) | RowAccount::InGap(b) = account {
                let one = forms.get(row).copied().flatten();
                let blank = rows.get(row).is_some_and(|r| r.text.trim().is_empty());
                rule[*b] = match (rule[*b], blank) {
                    (cur, true) => cur,
                    (None, _) => Some(one),
                    (Some(a), _) => Some(a.filter(|_| a == one)),
                };
            }
        }
        rule.into_iter().map(Option::flatten).collect()
    }

    /// A tied or scrolled-up page lies in the strip like an overlay frame. A row the page parse
    /// left out as chrome (a spinner) is weak, compared on its whole text. A label row is a row: a
    /// new label is new text.
    fn unplaced(&mut self, conversation: &[Row], accounts: &[RowAccount]) -> Result<(), String> {
        let (drawn, mut cover) = self.drawn(conversation);
        for ((c, row), account) in cover.iter_mut().zip(&drawn).zip(accounts) {
            if c.is_none() && matches!(account, RowAccount::Chrome(_)) {
                *c = Some((row.text.clone(), String::new()));
            }
        }
        let agent = self.agent;
        let restore = |now: &mut [Row], before: &[Row]| agent.restore_blinked(now, before);
        match self
            .scroll
            .add(&drawn, &cover, self.now_ms, &restore, false)
        {
            Some(strip) => self.give_strip(strip),
            None => Ok(()),
        }
    }

    /// The rows as drawn for the scroll strip: a row the agent hides is blank, so the rows under
    /// it keep their place, and a row it drew over has the words it still shows (`Cover`).
    fn drawn(&self, rows: &[Row]) -> (Vec<Row>, Vec<Cover>) {
        rows.iter()
            .map(|r| match self.agent.hidden_row(r) {
                true => (Row::new("", r.first), None),
                false => (r.clone(), self.agent.drawn_over(r)),
            })
            .unzip()
    }

    /// The overlay frames since the last placed page end here.
    pub(super) fn flush_strip(&mut self) -> Result<(), String> {
        match self.scroll.take() {
            Some(strip) => self.give_strip(strip),
            None => Ok(()),
        }
    }

    /// A strip of overlay frames goes to the ledger as blocks, with those that lie on the placed
    /// page's own rows marked.
    fn give_strip(&mut self, strip: super::scroll::Strip) -> Result<(), String> {
        let parsed = self.agent.parse(&strip.rows)?;
        let mut known = vec![true; parsed.blocks.len()];
        let mut seen = vec![false; parsed.blocks.len()];
        for (row, account) in parsed.rows.iter().enumerate() {
            if let RowAccount::InBlock(b) | RowAccount::InGap(b) = account {
                seen[*b] = true;
                known[*b] &= strip.known[row];
            }
        }
        for (k, s) in known.iter_mut().zip(&seen) {
            *k &= *s;
        }
        if strip.pill_only {
            self.ledger
                .scrolled_back(&parsed.blocks, &known, strip.time_ms);
        } else {
            self.ledger.scrolled(&parsed.blocks, &known, strip.time_ms);
        }
        for (rule, row) in &strip.dropped {
            self.ledger.drop_strip_row(rule, &row.text);
        }
        Ok(())
    }
}
