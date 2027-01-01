#![allow(clippy::unwrap_used)]
//! The stand-in of the journeys in CI: only one on this computer is asked, and
//! a release knows nothing of it.

use super::super::test_server::KEY;
use super::super::Key;
use super::*;

#[test]
fn only_a_stand_in_on_this_computer_gets_the_key() {
    let beside = |base: &str| Telegram::beside(Key::new(KEY), base).is_ok();
    assert!(beside("http://127.0.0.1:8443"));
    for elsewhere in [
        "",
        "127.0.0.1:8443",
        "https://127.0.0.1:8443",
        "http://127.0.0.1.example:8443",
        "http://127.0.0.1@telegram.example",
        "http://telegram.example",
    ] {
        assert!(!beside(elsewhere), "{elsewhere}");
    }
}

/// The compiler leaves out what stands under the line above it, so the name
/// can't be in a release while it is written once and under that line.
/// `scripts/check-release-has-no-stand-in.sh` looks into the program itself.
#[test]
fn a_release_has_no_name_for_it() {
    let source = include_str!("../telegram.rs");
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let named: Vec<usize> = (0..lines.len())
        .filter(|at| lines[*at].contains(STAND_IN))
        .collect();
    let [named] = named[..] else {
        panic!("written {} times", named.len());
    };
    assert_eq!(lines[named - 1], "#[cfg(debug_assertions)]");
    let read = lines.iter().position(|line| line.contains("(STAND_IN)"));
    assert_eq!(lines[read.unwrap() - 1], "#[cfg(debug_assertions)]");
}
