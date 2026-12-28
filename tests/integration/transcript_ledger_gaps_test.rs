//! A reprint with many gaps ends in the order a one-by-one insert at the cursor gives.

use crate::helpers::ledger_blocks::*;
use agr::transcript::{Block, Ledger};

/// The history and cursor rules written out on plain strings: a block equal to the item at the
/// cursor moves the cursor on, any other block goes in before it, at the end it is appended.
fn model(items: &mut Vec<String>, cursor: &mut usize, blocks: &[Block]) {
    for b in blocks {
        let text = format!("User:{}", b.text);
        if *cursor >= items.len() {
            items.push(text);
            *cursor = items.len();
        } else if items[*cursor] == text {
            *cursor += 1;
        } else {
            items.insert(*cursor, format!("gap:Unclassified:{}", b.text));
            *cursor += 1;
        }
    }
}

fn next(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 33
}

#[test]
fn many_gaps_in_one_reprint_keep_the_one_by_one_order() {
    let mut l = Ledger::new();
    let (mut items, mut cursor) = (Vec::new(), 0);
    let history: Vec<Block> = (0..300).map(|i| user(&format!("old {i}"))).collect();
    l.follow(&history, 1000).unwrap();
    model(&mut items, &mut cursor, &history);
    let mut seed = 7;
    for round in 0..3u64 {
        l.scrollback_cleared();
        cursor = 0;
        let mut old = 0;
        let mut fresh = 0;
        let mut batch: Vec<Block> = Vec::new();
        for _ in 0..500 {
            let b = if next(&mut seed).is_multiple_of(3) && old < 300 {
                old += 1;
                user(&format!("old {}", old - 1))
            } else {
                fresh += 1;
                user(&format!("new {round} {fresh}"))
            };
            batch.push(b);
            // some blocks go in one call, some alone
            if next(&mut seed).is_multiple_of(4) {
                l.follow(&batch, 2000 + round).unwrap();
                model(&mut items, &mut cursor, &batch);
                batch.clear();
            }
        }
        l.follow(&batch, 2000 + round).unwrap();
        model(&mut items, &mut cursor, &batch);
    }
    assert_eq!(shape(&l.finish()), items);
}
