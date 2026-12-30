//! What `--check` found, the same for every agent (ADR 8).

use std::collections::BTreeMap;

/// What the check found. `ok` is false for any wrong turn, duplicate, stale running tool or flag.
/// The window block and the output entry a printed check line is about, and the transcript item
/// it comes from where it has one. `entry` and `block` are the gap's for a line that names a gap
/// at the position of the turn that took it, that turn is `turn_entry` and `turn_block`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineIds {
    /// `problems` when true, else `listed`.
    pub problem: bool,
    pub entry: Option<u64>,
    pub block: Option<u64>,
    pub turn_entry: Option<u64>,
    pub turn_block: Option<u64>,
    pub item: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckReport {
    /// Matched out of the transcript total.
    pub prompts: (u64, u64),
    pub answers: (u64, u64),
    pub tools: (u64, u64),
    pub wrong: u64,
    pub duplicates: u64,
    pub stale_running: u64,
    pub gaps: BTreeMap<&'static str, u64>,
    pub redrawn_matched: u64,
    pub wrong_flags: u64,
    pub missing_flags: u64,
    /// Prompts, answer parts and calls of the transcript that lie between two adjacent matched
    /// turns and are drawn nowhere (ADR 8, decision 36).
    pub missing: u64,
    /// Pre-start items the screen does not prove were drawn: not missing, counted on their own
    /// (ADR 8, exclusions).
    pub pre_start_unproven: u64,
    /// Items stamped past the lower end of a clamped recording, whose real end is unknown: not
    /// left out, counted on their own against the finish line (PLAN TRUE END).
    pub after_recording_unproven: u64,
    /// Running rows whose call's result lies past the lower end of a clamped recording: maybe
    /// still running at the real end, counted on their own against the finish line.
    pub stale_running_unproven: u64,
    /// Holds of an item stamped more than 600 s past the upper end: impossible, left out of the
    /// lower end and listed, a credit without proof against the finish line (PLAN TRUE END).
    pub held_after_file_end: u64,
    /// 1 when the lower end lies above the upper end: the stretch between is unproven, listed.
    pub end_contradiction: u64,
    /// The recording end the check used and what set it, for whoever reads the report.
    pub end_note: Option<String>,
    /// Items the missing rule left out, per reason (never-drawn, group-run, after-recording), and
    /// the pre-start items it counted because the screen proves them (counted-proven-on-screen).
    pub missing_excluded: BTreeMap<&'static str, u64>,
    /// Tool rows whose command is cut to less than the program and one word, neither matched nor
    /// wrong (ADR 8, decision 39).
    pub unverified: u64,
    /// Unclassified gaps that hold an earlier, shorter version of an assistant or tool turn that
    /// was matched later, not duplicates (ADR 8, decision 52).
    pub earlier_version_gaps: u64,
    /// Queue preview gaps whose text a later kept user turn has too, not duplicates (decision 54).
    pub queued_preview_gaps: u64,
    /// Assistant turns that matched a word run of a thinking block, no text part (ADR 8, decision
    /// 41). Not wrong, drawn thinking looks like an answer.
    pub answers_from_thinking: u64,
    /// Queue preview gaps with no delivered user turn whose text is a typed message of the
    /// transcript: found, neither missing nor wrong.
    pub queued_preview_found: u64,
    /// Gaps paired with the repeat of a continued session instead of its earlier copy, by place
    /// (PLAN 8.5). Counted so no repeat the check takes stays silent.
    pub continued_repeat: u64,
    /// From the conversion: block copies dropped as scroll-back redraws (decision 63), counted
    /// and listed, no failure.
    pub scrollback_redraw: u64,
    /// Gap copies of an item that no turn took, beyond the first copy. They are no duplicate (a
    /// gap alone is one drawing repeated) but they are counted, so `duplicates 0` hides none.
    pub gap_copies_no_turn: u64,
    /// From the conversion: rows erased in place within 500 ms of being set (ADR 6.6.1).
    pub erased_unsettled: u64,
    /// From the conversion: settled rows overwritten with other text that shows nowhere else.
    pub overwritten_vanished: u64,
    /// One JSON line per prompt, answer part and call of the transcript: where it is in the
    /// output (`turn`, `gap` or `none`), for the loss gauge. Read only, the check result does not
    /// depend on it.
    pub coverage: Vec<String>,
    /// One line per wrong turn, duplicate, stale tool or wrong flag, for whoever investigates.
    pub problems: Vec<String>,
    /// One line per occurrence of a count-only bucket of the check line (`unverified`,
    /// `earlier-version-gaps`, `pre-start-unproven`, ...), with its position, for the gate listing.
    pub listed: Vec<String>,
    /// Where each line of `problems` and `listed` comes from, in the order the lines were pushed
    /// (R.10.1 part 1c). Pushed together with the line by the matcher, never edited alone. Read
    /// only, the check result does not depend on it.
    pub line_ids: Vec<LineIds>,
    /// `session start <id8> <secs>` per session of the transcript and the count of items without
    /// a session id (PLAN P1d), printed for the gate.
    pub sessions: Vec<String>,
    /// Items a row was drawn too early for, before their session started (PLAN P1d part 2), each
    /// once. Not in `ok`: the refused candidate holds nothing.
    pub refused_before_session: u64,
    /// Items stamped more than 600 s past the upper end of the recording that a candidate was
    /// refused for (PLAN P1d after-end half), each once. Not in `ok`: the item lands in
    /// after-recording.
    pub refused_after_recording: u64,
    /// Entries whose pairing the rematch after a refused late hold changed, besides the refused
    /// item itself (PLAN P1d after-end half), one listed line each.
    pub moved_pairings: u64,
    /// Entries that hold the same items after the rematch but whose problem or listed lines
    /// changed, one listed line each (PLAN P1d after-end half).
    pub changed_fates: u64,
    /// Items whose own column (missing, pre-start-unproven, after-recording-unproven or a
    /// missing-left-out reason) the rematch changed, besides the refused items, one listed line each.
    pub changed_items: u64,
    /// Matching passes the check ran, 1 when no late hold was refused.
    pub passes: u64,
}

impl CheckReport {
    pub fn ok(&self) -> bool {
        self.wrong
            + self.duplicates
            + self.stale_running
            + self.wrong_flags
            + self.missing_flags
            + self.missing
            + self.after_recording_unproven
            + self.stale_running_unproven
            + self.held_after_file_end
            == 0
    }

    /// The refusals by cause, printed right after the check line for the gate.
    /// The `moved pairings` line, printed right after the `refused` line.
    pub fn moved_line(&self) -> String {
        format!(
            "moved pairings {} changed fates {} changed items {} passes {}",
            self.moved_pairings, self.changed_fates, self.changed_items, self.passes
        )
    }

    pub fn refused_line(&self) -> String {
        format!(
            "refused before-session {} after-recording {}",
            self.refused_before_session, self.refused_after_recording
        )
    }

    /// The report as one line.
    pub fn line(&self) -> String {
        let gap = |name: &str| self.gaps.get(name).copied().unwrap_or(0);
        format!(
            "check: prompts {}/{} answers {}/{} tools {}/{} wrong {} duplicates {} stale-running {} gaps collapsed={} cut={} unseen={} unclassified={} redrawn={} redrawn-turns {} wrong-flags {} missing-flags {} missing {} after-recording-unproven {} stale-running-unproven {} held-after-file-end {} end-contradiction {} erased-unsettled {} overwritten-vanished {} unverified {} earlier-version-gaps {} scrollback-redraw {} queued-preview-gaps {} queued-preview-found {} pre-start-unproven {} answers-from-thinking {} gap-copies-no-turn {} continued-repeat {}",
            self.prompts.0, self.prompts.1, self.answers.0, self.answers.1, self.tools.0, self.tools.1,
            self.wrong, self.duplicates, self.stale_running,
            gap("collapsed"), gap("cut"), gap("unseen"), gap("unclassified"), gap("redrawn"),
            self.redrawn_matched, self.wrong_flags, self.missing_flags, self.missing,
            self.after_recording_unproven, self.stale_running_unproven,
            self.held_after_file_end, self.end_contradiction,
            self.erased_unsettled, self.overwritten_vanished, self.unverified,
            self.earlier_version_gaps, self.scrollback_redraw, self.queued_preview_gaps, self.queued_preview_found,
            self.pre_start_unproven, self.answers_from_thinking, self.gap_copies_no_turn,
            self.continued_repeat
        )
    }
}
