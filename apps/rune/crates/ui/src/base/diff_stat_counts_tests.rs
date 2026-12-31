//! `tabular-nums`: the counts' figures are tabular, on top of Inter's stylistic sets.

use super::{INTER_TNUM_FEATURES, tabular};
use crate::type_::TEXT_XS;

#[test]
fn the_counts_set_tabular_figures_and_keep_inters_features() {
    let font = tabular(TEXT_XS);
    assert!(font.features.contains("'tnum' 1"), "{}", font.features);
    assert!(INTER_TNUM_FEATURES.starts_with(theme::INTER_FEATURES), "{INTER_TNUM_FEATURES}");
    assert!(font.features.contains("'cv05' 1"), "{}", font.features);
    assert!(font.features.contains("'cv08' 1"), "{}", font.features);
    assert!(font.features.contains("'cv11' 1"), "{}", font.features);
    assert_eq!((font.size, font.weight, font.line_height), (TEXT_XS.size, TEXT_XS.weight, TEXT_XS.line_height));
}
