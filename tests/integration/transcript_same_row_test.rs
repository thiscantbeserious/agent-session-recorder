//! A row cut with `…` holds what its kept row holds only when both are the same place: the same
//! window block at the same row. Equal or prefix text alone is never proof (decision 48).

use agr::transcript::{same_row, RowAt};

const KEPT: &str = "$ make lanterns --colour amber --count 12";
const CUT: &str = "$ make lanterns --colour am…";

fn at(block: u64, row: usize, text: &str) -> RowAt<'_> {
    RowAt { block, row, text }
}

#[test]
fn a_cut_row_at_the_same_block_and_row_is_an_earlier_frame_of_the_kept_row() {
    assert!(same_row(at(7, 2, CUT), at(7, 2, KEPT)));
}

#[test]
fn the_same_text_in_the_same_block_at_another_row_is_no_proof() {
    assert!(!same_row(at(7, 3, CUT), at(7, 2, KEPT)));
}

#[test]
fn the_same_text_in_another_block_at_the_same_row_is_no_proof() {
    assert!(!same_row(at(8, 2, CUT), at(7, 2, KEPT)));
}

#[test]
fn a_cut_row_that_is_no_truncation_of_the_kept_row_is_no_proof() {
    assert!(!same_row(
        at(7, 2, "$ make kites --colour am…"),
        at(7, 2, KEPT)
    ));
}

#[test]
fn a_cut_shorter_than_one_character_proves_nothing() {
    assert!(!same_row(at(7, 2, "…"), at(7, 2, KEPT)));
}

#[test]
fn an_equal_uncut_row_at_the_same_place_is_the_same_row() {
    assert!(same_row(at(7, 2, KEPT), at(7, 2, KEPT)));
}

#[test]
fn a_kept_row_shorter_than_the_cut_is_no_proof() {
    assert!(!same_row(at(7, 2, CUT), at(7, 2, "$ make lanterns")));
}
