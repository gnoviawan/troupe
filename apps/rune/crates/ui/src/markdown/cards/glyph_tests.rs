use super::*;

#[test]
fn an_icon_is_found_however_its_name_is_written() {
    for name in ["map-pin", "MapPin", "map_pin", "map pin", " Map Pin "] {
        assert_eq!(canonical(name), "map-pin");
    }
    assert_eq!(canonical("BarChart3"), "bar-chart-3");
    assert_eq!(canonical("Volume2"), "volume-2");
    assert!(known("BarChart3") && known("house") && known("home") && known("check-circle") && known("AlertTriangle"));
    assert!(!known("no-such-icon") && !known(""));
}

#[test]
fn every_bundled_icon_draws() {
    let broken: Vec<_> = SHAPES.keys().filter(|name| glyph(name, 16.0).is_none()).collect();
    assert!(SHAPES.len() > 1700, "{} names", SHAPES.len());
    assert!(broken.is_empty(), "{broken:?}");
    assert!(glyph("", 16.0).is_none());
    assert!(glyph("no-such-icon", 16.0).is_some(), "an unknown name draws the stand-in");
}
