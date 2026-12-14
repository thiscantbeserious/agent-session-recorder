//! Block builders and output shape for the ledger tests.

use agr::transcript::{Block, BlockKind, Entry, Ledger, Repeat, Role, ToolState};

pub fn block(kind: BlockKind, text: &str) -> Block {
    Block {
        kind,
        text: text.into(),
        collapsed: false,
        repeat: None,
    }
}

/// A prompt that looks queued: the delivered copy decides at the end.
pub fn queued(text: &str) -> Block {
    Block {
        repeat: Some(Repeat::Queued),
        ..user(text)
    }
}

/// The sticky prompt row of a scrolled page.
pub fn sticky(text: &str) -> Block {
    Block {
        repeat: Some(Repeat::Sticky),
        ..user(text)
    }
}

pub fn user(text: &str) -> Block {
    block(BlockKind::User, text)
}

pub fn answer(text: &str) -> Block {
    block(BlockKind::Assistant, text)
}

pub fn tool(state: ToolState, text: &str) -> Block {
    block(BlockKind::Tool(state), text)
}

pub fn cut(text: &str) -> Block {
    block(BlockKind::Cut, text)
}

pub fn unknown(text: &str) -> Block {
    block(BlockKind::Unknown, text)
}

/// `role:text` for turns, `gap:reason` (and `:text` when kept) for gaps.
pub fn shape(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| match (e.role(), e.reason()) {
            (Role::Gap, Some(r)) => match e.text() {
                Some(t) => format!("gap:{r:?}:{t}"),
                None => format!("gap:{r:?}"),
            },
            (role, _) => format!("{role:?}:{}", e.text().unwrap_or("")),
        })
        .collect()
}

pub fn aligned(pages: &[Vec<Block>]) -> Ledger {
    let mut ledger = Ledger::new();
    for (i, page) in pages.iter().enumerate() {
        ledger.align(page, 1000 * (i as u64 + 1)).unwrap();
    }
    ledger
}

pub fn done(text: &str) -> Block {
    tool(ToolState::Done, text)
}

/// The last prompt above a queue marker, taken for the queued one by its position alone.
pub fn inferred(text: &str) -> Block {
    Block {
        repeat: Some(Repeat::Inferred),
        ..user(text)
    }
}
