//! Transcript entries and their JSONL form.

use serde::{Serialize, Serializer};
use std::io::Write;

/// Who an entry belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    Tool,
    /// Thinking text Claude Code drew on screen (ADR 5.2, decision 28).
    Thinking,
    Gap,
}

/// Why a spot could not be read with certainty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GapReason {
    Collapsed,
    Cut,
    Unseen,
    Unclassified,
    Redrawn,
}

/// Roles a turn can have, a gap is never a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
    Tool,
    Thinking,
}

impl From<TurnRole> for Role {
    fn from(r: TurnRole) -> Self {
        match r {
            TurnRole::User => Role::User,
            TurnRole::Assistant => Role::Assistant,
            TurnRole::Tool => Role::Tool,
            TurnRole::Thinking => Role::Thinking,
        }
    }
}

/// Gap reasons that carry no text, `unclassified` is built by `Entry::unclassified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainGap {
    Collapsed,
    Cut,
    Unseen,
    Redrawn,
}

impl From<PlainGap> for GapReason {
    fn from(g: PlainGap) -> Self {
        match g {
            PlainGap::Collapsed => GapReason::Collapsed,
            PlainGap::Cut => GapReason::Cut,
            PlainGap::Unseen => GapReason::Unseen,
            PlainGap::Redrawn => GapReason::Redrawn,
        }
    }
}

/// One line of the transcript. `time_ms` is whole milliseconds since recording start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    seq: u64,
    #[serde(rename = "time", serialize_with = "as_seconds")]
    time_ms: u64,
    role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<GapReason>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    redrawn: bool,
    /// A tool turn that was still running when it was last seen. Kept for the check in the
    /// same process, never written.
    #[serde(skip)]
    running: bool,
    /// An unclassified gap that holds a queue preview: a message typed while the agent worked,
    /// drawn in the queue box before it was sent. Same use as `running`, never written.
    #[serde(skip)]
    queue_preview: bool,
    /// A queue preview known by its position alone, no hint row and no grey text. Never written.
    #[serde(skip)]
    position_only: bool,
    /// An unclassified gap that is the running version of a tool row. Same use, never written.
    #[serde(skip)]
    running_version: bool,
    /// The window block it came from (ledger `Live.id`), set in the ledger finish. Never written.
    #[serde(skip)]
    block: Option<u64>,
    /// The strip blocks an overlay gap stands for (cast event index, first row), for the gate
    /// measure. Never written to the turns.
    #[serde(skip)]
    strips: Vec<(u64, u64)>,
}

fn as_seconds<S: Serializer>(ms: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(*ms as f64 / 1000.0)
}

impl Entry {
    fn new(seq: u64, time_ms: u64, role: Role) -> Self {
        Self {
            seq,
            time_ms,
            role,
            reason: None,
            text: None,
            redrawn: false,
            running: false,
            queue_preview: false,
            position_only: false,
            running_version: false,
            block: None,
            strips: Vec::new(),
        }
    }

    /// The window block it came from, `None` for a gap or a block that never lived in the window.
    pub fn block(&self) -> Option<u64> {
        self.block
    }

    pub fn set_block(&mut self, id: Option<u64>) {
        self.block = id;
    }

    pub fn strips(&self) -> &[(u64, u64)] {
        &self.strips
    }

    pub fn set_strips(&mut self, strips: &[(u64, u64)]) {
        self.strips = strips.to_vec();
    }

    pub fn turn(seq: u64, time_ms: u64, role: TurnRole, text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            ..Self::new(seq, time_ms, role.into())
        }
    }

    /// A turn Claude Code redrew from an earlier session by a resume.
    pub fn redrawn_turn(seq: u64, time_ms: u64, role: TurnRole, text: &str) -> Self {
        Self {
            redrawn: true,
            ..Self::turn(seq, time_ms, role, text)
        }
    }

    pub fn gap(seq: u64, time_ms: u64, reason: PlainGap) -> Self {
        Self {
            reason: Some(reason.into()),
            ..Self::new(seq, time_ms, Role::Gap)
        }
    }

    /// The only gap that keeps the screen text.
    pub fn unclassified(seq: u64, time_ms: u64, text: &str) -> Self {
        Self {
            reason: Some(GapReason::Unclassified),
            text: Some(text.to_string()),
            ..Self::new(seq, time_ms, Role::Gap)
        }
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn time_ms(&self) -> u64 {
        self.time_ms
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn reason(&self) -> Option<GapReason> {
        self.reason
    }

    /// Mark an unclassified gap as a queue preview (ADR 8, decision 54).
    pub fn queue_preview(mut self) -> Self {
        self.queue_preview = true;
        self
    }

    pub fn position_only(mut self) -> Self {
        self.position_only = true;
        self
    }

    pub fn is_position_only(&self) -> bool {
        self.position_only
    }

    pub fn is_queue_preview(&self) -> bool {
        self.queue_preview
    }

    /// Mark an unclassified gap as the running version of a tool row: the ledger kept the row
    /// while it was drawn as running and a finished form replaced it (ADR 8, decision 52).
    pub fn running_version(mut self) -> Self {
        self.running_version = true;
        self
    }

    pub fn is_running_version(&self) -> bool {
        self.running_version
    }

    /// Mark a tool turn as still running.
    pub fn running(mut self) -> Self {
        self.running = true;
        self
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn is_redrawn(&self) -> bool {
        self.redrawn
    }
}

/// Whole milliseconds of a delay in seconds, so sums stay exact.
pub fn ms_from_secs(secs: f64) -> u64 {
    (secs * 1000.0).round() as u64
}

/// Write one JSON object per line.
pub fn write_jsonl(entries: &[Entry], out: &mut impl Write) -> std::io::Result<()> {
    for e in entries {
        serde_json::to_writer(&mut *out, e)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}
