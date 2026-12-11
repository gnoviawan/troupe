//! The version compare and boot-check rules of `use-whats-new.ts`.

use super::*;

#[test]
fn versions_compare_like_the_web_facade() {
    assert_eq!(normalize_version("v1.2.3+build"), "1.2.3");
    assert_eq!(normalize_version("1.2.3-nightly"), "1.2.3");
    assert!(compare_versions("1.2.4", "1.2.3") > 0);
    assert!(compare_versions("1.2", "1.2.0") == 0);
    assert!(compare_versions("v1.10.0", "1.9.9") > 0);
    assert!(compare_versions("0.9", "1.0") < 0);
    assert!(compare_versions("dev", "0.0.0") == 0);
}

#[test]
fn the_boot_check_is_fresh_updated_or_quiet() {
    assert_eq!(start("1.0.0", None), Start::Fresh);
    assert_eq!(start("1.0.0", Some("")), Start::Fresh);
    assert_eq!(start("1.0.1", Some("1.0.0")), Start::Updated);
    assert_eq!(start("1.0.0", Some("1.0.0")), Start::SameOrOlder);
    assert_eq!(start("0.9.0", Some("1.0.0")), Start::SameOrOlder);
}
