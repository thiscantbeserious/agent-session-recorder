//! Integration tests for the overlay store key of a strip with no place (decision 40, 48).
//!
//! The store writes one gap per key (block above, block, block below). A strip block that lies
//! on the placed page's own rows is not stored, but it is still a neighbour: dropping it from
//! the list shifts the keys of the blocks around it, so two different occurrences can share one
//! key and one gap vanishes with no record, or a key splits and an extra copy appears. The key
//! comes from the page as it shows the blocks, the known block only not stored.

use crate::helpers::ledger_blocks::*;
use agr::transcript::Ledger;

fn finished(mut l: Ledger) -> Vec<String> {
    l.close().unwrap();
    shape(&l.finish())
}

fn count(got: &[String], what: &str) -> usize {
    got.iter().filter(|s| s.contains(what)).count()
}

/// Two strips, each with a known block directly above the same unknown text, but a different
/// known block. As shown, the above-neighbour differs, so the two occurrences are two keys and
/// two gaps. With the known blocks dropped, both occurrences are alone and share one key, so one
/// of them vanishes with no record.
#[test]
fn a_known_block_above_the_same_text_keeps_the_two_occurrences_apart() {
    let mut l = Ledger::new();
    l.scrolled(
        &[answer("alpha known"), unknown("loose")],
        &[true, false],
        1000,
    );
    l.scrolled(
        &[answer("beta known"), unknown("loose")],
        &[true, false],
        2000,
    );
    let got = finished(l);
    assert_eq!(count(&got, "loose"), 2, "{got:?}");
}

/// The other direction: the known block sits between two stored blocks, so dropping it makes the
/// two stored blocks neighbours of each other. Their keys then equal the keys of an earlier store
/// that held them side by side, and one occurrence merges away.
#[test]
fn a_known_block_between_two_stored_blocks_keeps_their_keys_apart() {
    let mut l = Ledger::new();
    l.scrolled(&[unknown("top"), unknown("bottom")], &[false, false], 1000);
    l.scrolled(
        &[unknown("top"), answer("known between"), unknown("bottom")],
        &[false, true, false],
        2000,
    );
    let got = finished(l);
    assert_eq!(count(&got, "top"), 2, "{got:?}");
    assert_eq!(count(&got, "bottom"), 2, "{got:?}");
}

/// A page whose blocks are all unknown is keyed by its text alone; a known block in the list makes
/// it a page with neighbours. The alone flag must follow the page as shown, not the shortened
/// list, else a page flips its key when a known block joins it.
#[test]
fn an_all_unknown_page_and_a_page_with_a_known_block_are_keyed_apart() {
    let mut l = Ledger::new();
    l.scrolled(&[unknown("only")], &[false], 1000);
    l.scrolled(&[unknown("only"), answer("known")], &[false, true], 2000);
    let got = finished(l);
    assert_eq!(count(&got, "only"), 2, "{got:?}");
}

/// A known block above a stored block is its nearest neighbour above, and the nearest neighbour
/// above that stands once in the ledger gives the gap its place. The strip below has two known
/// blocks that vote for two places, a tie, so it has no place. As shown, `loose` sits under
/// `k one`, so its gap goes right after `k one`. With the known blocks dropped, `loose` stands
/// alone, its `up` loses `k one`, and the gap lands somewhere else.
#[test]
fn a_known_block_above_a_stored_block_gives_the_gap_its_place() {
    let mut l = Ledger::new();
    l.align(
        &[
            user("a"),
            answer("k one"),
            user("b"),
            answer("k two"),
            user("c"),
        ],
        1000,
    )
    .unwrap();
    l.scrolled(
        &[answer("k two"), answer("k one"), unknown("loose")],
        &[true, true, false],
        2000,
    );
    let got = finished(l);
    let at = |what: &str| got.iter().position(|s| s.ends_with(what));
    assert_eq!(at(":loose"), at(":k one").map(|k| k + 1), "{got:?}");
}
