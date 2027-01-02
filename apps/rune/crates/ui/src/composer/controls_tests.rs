use super::*;

#[test]
fn both_spellings_of_accept_edits_are_one_kind_of_mode() {
    let (risk, glyph) = mode_kind("acceptEdits");
    let (other_risk, other_glyph) = mode_kind("accept-edits");
    assert_eq!((risk, other_risk), (Risk::Act, Risk::Act));
    assert!(std::ptr::eq(glyph, other_glyph));
}

#[test]
fn an_unknown_mode_stays_under_other_modes() {
    assert_eq!(mode_kind("accept-nothing").0, Risk::Other);
}
