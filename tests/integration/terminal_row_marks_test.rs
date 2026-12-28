//! The buffer marks the rows it wrote, so a reader can skip the others.

use agr::terminal::TerminalBuffer;

fn marks(buf: &TerminalBuffer) -> Vec<bool> {
    (0..buf.height()).map(|r| buf.row_changed(r)).collect()
}

#[test]
fn a_new_buffer_has_every_row_marked_and_clearing_unmarks_them() {
    let mut buf = TerminalBuffer::new(10, 4);
    assert_eq!(marks(&buf), vec![true; 4]);
    buf.clear_marks();
    assert_eq!(marks(&buf), vec![false; 4]);
}

#[test]
fn writing_marks_only_the_written_row() {
    let mut buf = TerminalBuffer::new(10, 4);
    buf.clear_marks();
    buf.process("\x1b[3;1Hab", None);
    assert_eq!(marks(&buf), vec![false, false, true, false]);
}

#[test]
fn erasing_in_a_row_marks_that_row() {
    let mut buf = TerminalBuffer::new(10, 4);
    buf.process("\x1b[2;1Hab", None);
    buf.clear_marks();
    buf.process("\x1b[2;1H\x1b[K", None);
    assert_eq!(marks(&buf), vec![false, true, false, false]);
}

#[test]
fn scrolling_marks_every_row() {
    let mut buf = TerminalBuffer::new(10, 3);
    buf.clear_marks();
    buf.process("\x1b[3;1H\n", None);
    assert_eq!(marks(&buf), vec![true; 3]);
}

#[test]
fn inserting_and_deleting_lines_marks_every_row() {
    let mut buf = TerminalBuffer::new(10, 4);
    buf.clear_marks();
    buf.process("\x1b[2;1H\x1b[L", None);
    assert_eq!(marks(&buf), vec![true; 4]);
    buf.clear_marks();
    buf.process("\x1b[M", None);
    assert_eq!(marks(&buf), vec![true; 4]);
}

#[test]
fn a_resize_marks_every_row() {
    let mut buf = TerminalBuffer::new(10, 4);
    buf.clear_marks();
    buf.resize(12, 5);
    assert_eq!(marks(&buf), vec![true; 5]);
}

#[test]
fn a_row_the_marks_do_not_cover_is_unmarked_only_when_untouched() {
    let mut buf = TerminalBuffer::new(10, 4);
    buf.clear_marks();
    // Sequences that write nothing leave the marks alone.
    buf.process("\x1b[2;3H", None);
    assert_eq!(marks(&buf), vec![false; 4]);
}
