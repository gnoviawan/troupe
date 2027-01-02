use std::path::Path;

use super::antigravity_cli::{agy_install_dirs, is_agy_with_acp, parse_agy_version};

#[test]
fn parse_agy_version_accepts_plain_v_prefixed_and_prefixed_line() {
    assert_eq!(parse_agy_version("1.5.0"), Some((1, 5, 0)));
    assert_eq!(parse_agy_version("v1.5.2"), Some((1, 5, 2)));
    assert_eq!(parse_agy_version("agy 1.6.0\n"), Some((1, 6, 0)));
    assert_eq!(parse_agy_version("antigravity-cli 2.0.1"), Some((2, 0, 1)));
    assert_eq!(parse_agy_version("1.5"), Some((1, 5, 0)));
}

#[test]
fn parse_agy_version_rejects_garbage_and_empty() {
    assert_eq!(parse_agy_version(""), None);
    assert_eq!(parse_agy_version("   \n"), None);
    assert_eq!(parse_agy_version("agy"), None);
    assert_eq!(parse_agy_version("v.x.y"), None);
}

#[test]
fn acp_floor_accepts_1_5_32_and_later() {
    assert!(is_agy_with_acp("1.5.32"));
    assert!(is_agy_with_acp("v1.5.33"));
    assert!(is_agy_with_acp("1.6.0"));
    assert!(is_agy_with_acp("1.6.3"));
    assert!(is_agy_with_acp("v2.0.0"));
    assert!(is_agy_with_acp("agy 2.1.0\n"));
}

#[test]
fn acp_floor_rejects_pre_1_5_32() {
    assert!(!is_agy_with_acp("1.5.31"));
    assert!(!is_agy_with_acp("v1.5.9"));
    assert!(!is_agy_with_acp("1.5.0"));
    assert!(!is_agy_with_acp("1.5"));
    assert!(!is_agy_with_acp("1.4.9"));
    assert!(!is_agy_with_acp("v1.4.9"));
    assert!(!is_agy_with_acp("1.0.0"));
    assert!(!is_agy_with_acp(""));
}

#[test]
fn parse_scans_multi_line_output_for_a_version_token() {
    assert!(is_agy_with_acp("Antigravity CLI\n1.5.32\n"));
    assert_eq!(
        parse_agy_version("Antigravity CLI\nversion v1.5.0\n"),
        Some((1, 5, 0))
    );
    assert_eq!(
        parse_agy_version("1.5.0\ncommit 6473668667244544\n"),
        Some((1, 5, 0))
    );
}

#[test]
fn install_dirs_cover_googles_windows_and_unix_installers() {
    let dirs = agy_install_dirs(Some(Path::new("home")), Some(Path::new("local")));
    assert!(dirs.contains(&Path::new("local").join("agy").join("bin")));
    assert!(dirs.contains(&Path::new("home").join(".local").join("bin")));
    assert!(agy_install_dirs(None, None).is_empty());
}
