use super::*;

const CWD: &str = "/w/alpha";

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|p| (*p).to_owned()).collect()
}

const PLAIN: ClickMods = ClickMods { shift: false, toggle: false };
const SHIFT: ClickMods = ClickMods { shift: true, toggle: false };
const TOGGLE: ClickMods = ClickMods { shift: false, toggle: true };

#[test]
fn a_plain_click_selects_only_that_row() {
    let rows = paths(&["a", "b", "c"]);
    let mut s = Selection::default();
    s.click(CWD, "a", false, &rows, PLAIN);
    s.click(CWD, "b", false, &rows, PLAIN);
    assert!(s.contains(CWD, "b", false));
    assert!(!s.contains(CWD, "a", false));
    assert_eq!(s.count(CWD, false), 1);
}

#[test]
fn shift_selects_the_run_from_the_anchor_either_way() {
    let rows = paths(&["a", "b", "c", "d"]);
    let mut s = Selection::default();
    s.click(CWD, "b", false, &rows, PLAIN);
    s.click(CWD, "d", false, &rows, SHIFT);
    assert_eq!(s.targets_for(CWD, "c", false), paths(&["b", "c", "d"]));
    // The anchor stays on `b`: a second Shift-click re-runs from it.
    s.click(CWD, "a", false, &rows, SHIFT);
    assert_eq!(s.targets_for(CWD, "a", false), paths(&["a", "b"]));
    assert_eq!(s.count(CWD, false), 2);
}

#[test]
fn cmd_toggles_a_row_and_moves_the_anchor() {
    let rows = paths(&["a", "b", "c", "d"]);
    let mut s = Selection::default();
    s.click(CWD, "a", false, &rows, PLAIN);
    s.click(CWD, "c", false, &rows, TOGGLE);
    assert_eq!(s.targets_for(CWD, "a", false), paths(&["a", "c"]));
    s.click(CWD, "a", false, &rows, TOGGLE);
    assert_eq!(s.targets_for(CWD, "c", false), paths(&["c"]));
    s.click(CWD, "c", false, &rows, TOGGLE);
    assert_eq!(s.count(CWD, false), 0, "toggling the last row off empties the selection");
    // The anchor moved to `c` with the last toggle, but an empty selection has no section,
    // so Shift falls back to a plain click (React's `sameSection` check).
    s.click(CWD, "d", false, &rows, SHIFT);
    assert_eq!(s.targets_for(CWD, "d", false), paths(&["d"]));
}

#[test]
fn the_selection_keeps_to_one_section() {
    let unstaged = paths(&["a", "b"]);
    let staged = paths(&["a", "x"]);
    let mut s = Selection::default();
    s.click(CWD, "a", false, &unstaged, PLAIN);
    s.click(CWD, "b", false, &unstaged, SHIFT);
    assert_eq!(s.count(CWD, false), 2);
    assert!(!s.contains(CWD, "a", true), "the staged row of a partly staged file is not selected");
    // Cmd-click in the other section starts over there.
    s.click(CWD, "x", true, &staged, TOGGLE);
    assert_eq!(s.count(CWD, true), 1);
    assert_eq!(s.count(CWD, false), 0);
    // Shift into another section without an anchor there is a plain click.
    s.click(CWD, "b", false, &unstaged, SHIFT);
    assert_eq!(s.targets_for(CWD, "b", false), paths(&["b"]));
}

#[test]
fn a_row_outside_the_selection_acts_alone() {
    let rows = paths(&["a", "b", "c"]);
    let mut s = Selection::default();
    s.click(CWD, "a", false, &rows, PLAIN);
    s.click(CWD, "b", false, &rows, SHIFT);
    assert_eq!(s.targets_for(CWD, "c", false), paths(&["c"]));
    assert_eq!(s.targets_for(CWD, "a", false), paths(&["a", "b"]));
}

#[test]
fn another_working_copy_reads_the_selection_as_empty() {
    let rows = paths(&["a", "b"]);
    let mut s = Selection::default();
    s.click(CWD, "a", false, &rows, PLAIN);
    s.click(CWD, "b", false, &rows, SHIFT);
    assert_eq!(s.count("/w/beta", false), 0);
    assert_eq!(s.targets_for("/w/beta", "a", false), paths(&["a"]));
    // A click there starts a fresh selection.
    s.click("/w/beta", "b", false, &rows, TOGGLE);
    assert_eq!(s.count(CWD, false), 0);
    assert_eq!(s.count("/w/beta", false), 1);
    s.clear();
    assert_eq!(s.count("/w/beta", false), 0);
}
