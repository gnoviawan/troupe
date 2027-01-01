//! Sans styles carry Inter's UI features; mono styles do not.

use rune::Family;

use super::{MONO_SM, MONO_XS, TEXT_SM, TEXT_XS, sans};
use crate::base::diff_stat_counts::tabular;

#[test]
fn sans_styles_carry_inter_features_including_cv05_and_cv08() {
    for font in [TEXT_XS, TEXT_SM, sans(14.0, 400.0, 20.0)] {
        assert_eq!(font.features, theme::INTER_FEATURES, "{}", font.features);
        assert_eq!(font.family, Family::Sans);
        assert!(font.features.contains("'cv05' 1"), "{}", font.features);
        assert!(font.features.contains("'cv08' 1"), "{}", font.features);
        assert!(font.features.contains("'cv11' 1"), "{}", font.features);
        assert!(!font.features.contains("cv03"), "{}", font.features);
    }
}

#[test]
fn mono_styles_leave_inter_features_off() {
    for font in [MONO_XS, MONO_SM] {
        assert_eq!(font.features, "");
        assert_eq!(font.family, Family::Mono);
    }
}

#[test]
fn tabular_sans_keeps_inter_features_and_adds_tnum() {
    let font = tabular(TEXT_XS);
    assert_eq!(font.features, theme::INTER_TNUM_FEATURES);
    assert!(font.features.contains("'tnum' 1"), "{}", font.features);
    assert!(
        font.features.starts_with(theme::INTER_FEATURES),
        "{}",
        font.features
    );
}
