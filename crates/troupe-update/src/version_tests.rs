//! SemVer 2.0 precedence for the update check.

use std::cmp::Ordering;

use crate::version::{compare_versions, is_newer, normalize_version};

#[test]
fn newer_versions_compare_by_core_then_prerelease() {
    assert!(is_newer("0.6.130", "0.6.121"));
    assert!(is_newer("0.7.0", "0.6.999"));
    assert!(!is_newer("0.6.121", "0.6.121"));
    assert!(!is_newer("0.6.120", "0.6.121"));
    assert!(is_newer("1.0.0", "1.0.0-rc.1"));
    assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.1"));
    assert!(is_newer("1.0.0-rc.10", "1.0.0-rc.2"));
    assert!(is_newer("1.0.0-beta", "1.0.0-1"));
    assert_eq!(compare_versions("v1.2.3+build", "1.2.3"), Ordering::Equal);
    assert_eq!(normalize_version(" v1.2.3+abc "), "1.2.3");
}
