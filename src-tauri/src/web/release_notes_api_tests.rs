//! Version normalization and validation for the release-notes route.

use super::release_notes_api::{normalize_version, valid_version, MAX_VERSION_LEN};

#[test]
fn versions_normalize_and_validate_as_the_renderer_does() {
    assert_eq!(normalize_version("v1.2.3+build"), "1.2.3");
    assert_eq!(normalize_version(" 1.2.3-nightly.4 "), "1.2.3");
    assert!(valid_version("1.2.3"));
    assert!(!valid_version(""));
    assert!(!valid_version("../1"));
    assert!(!valid_version("1/2"));
    assert!(!valid_version(&"1".repeat(MAX_VERSION_LEN + 1)));
}
