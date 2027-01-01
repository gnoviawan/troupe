//! Rune Inter features: look-alike glyphs (`cv05`, `cv08`) plus the sets the UI already used.

use rune::Family;
use theme::{INTER_FEATURES, INTER_TNUM_FEATURES};

#[test]
fn inter_features_keep_the_existing_sets_and_add_i_l_disambiguation() {
    assert_eq!(
        INTER_FEATURES,
        "'cv02' 1, 'cv05' 1, 'cv08' 1, 'cv11' 1, 'ss01' 1, 'ss03' 1"
    );
    assert!(!INTER_FEATURES.contains("cv03"), "{INTER_FEATURES}");
    assert!(
        INTER_TNUM_FEATURES.starts_with(INTER_FEATURES),
        "{INTER_TNUM_FEATURES}"
    );
    assert!(
        INTER_TNUM_FEATURES.ends_with("'tnum' 1"),
        "{INTER_TNUM_FEATURES}"
    );
}

#[test]
fn kit_sans_styles_carry_inter_features_and_mono_does_not() {
    let kit = theme::kit(theme::DEFAULT_FAMILY, true);
    assert_eq!(kit.ty.ui.features, INTER_FEATURES);
    assert_eq!(kit.ty.body.features, INTER_FEATURES);
    assert_eq!(kit.ty.mono.features, "");
    assert_eq!(kit.ty.mono.family, Family::Mono);
}
