//! What `--check` found, the same for every agent (ADR 8).

use std::collections::BTreeMap;

/// What the check found. `ok` is false for any wrong turn, duplicate, stale running tool or flag.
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
    /// Tool rows whose command is cut to less than the program and one word, neither matched nor
    /// wrong (ADR 8, decision 39).
    pub unverified: u64,
    /// Unclassified gaps that hold an earlier, shorter version of an assistant or tool turn that
    /// was matched later, not duplicates (ADR 8, decision 52).
    pub earlier_version_gaps: u64,
    /// Queue preview gaps whose text a later kept user turn has too, not duplicates (decision 54).
    pub queued_preview_gaps: u64,
    /// From the conversion: rows erased in place within 500 ms of being set (ADR 6.6.1).
    pub erased_unsettled: u64,
    /// From the conversion: settled rows overwritten with other text that shows nowhere else.
    pub overwritten_vanished: u64,
    /// One line per wrong turn, duplicate, stale tool or wrong flag, for whoever investigates.
    pub problems: Vec<String>,
}

impl CheckReport {
    pub fn ok(&self) -> bool {
        self.wrong
            + self.duplicates
            + self.stale_running
            + self.wrong_flags
            + self.missing_flags
            + self.missing
            == 0
    }

    /// The report as one line.
    pub fn line(&self) -> String {
        let gap = |name: &str| self.gaps.get(name).copied().unwrap_or(0);
        format!(
            "check: prompts {}/{} answers {}/{} tools {}/{} wrong {} duplicates {} stale-running {} gaps collapsed={} cut={} unseen={} unclassified={} redrawn={} redrawn-turns {} wrong-flags {} missing-flags {} missing {} erased-unsettled {} overwritten-vanished {} unverified {} earlier-version-gaps {} queued-preview-gaps {}",
            self.prompts.0, self.prompts.1, self.answers.0, self.answers.1, self.tools.0, self.tools.1,
            self.wrong, self.duplicates, self.stale_running,
            gap("collapsed"), gap("cut"), gap("unseen"), gap("unclassified"), gap("redrawn"),
            self.redrawn_matched, self.wrong_flags, self.missing_flags, self.missing,
            self.erased_unsettled, self.overwritten_vanished, self.unverified,
            self.earlier_version_gaps, self.queued_preview_gaps
        )
    }
}
