use std::collections::HashMap;
use std::ffi::OsString;

use super::webkit_dmabuf::{should_set, wayland_session};

fn read<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    let vars: HashMap<&str, OsString> = pairs
        .iter()
        .map(|(key, value)| (*key, OsString::from(*value)))
        .collect();
    move |key| vars.get(key).cloned()
}

#[test]
fn only_linux_wayland_nvidia_needs_the_opt_out() {
    for linux in [false, true] {
        for wayland in [false, true] {
            for nvidia in [false, true] {
                assert_eq!(
                    should_set(None, linux, wayland, nvidia),
                    linux && wayland && nvidia,
                    "linux={linux} wayland={wayland} nvidia={nvidia}"
                );
            }
        }
    }
}

#[test]
fn an_explicit_user_value_is_never_overridden() {
    for value in ["1", "0", ""] {
        let chosen = OsString::from(value);
        assert!(
            !should_set(Some(chosen.as_os_str()), true, true, true),
            "value {value:?} must stay untouched"
        );
    }
}

#[test]
fn wayland_comes_from_display_or_session_type() {
    assert!(wayland_session(read(&[("WAYLAND_DISPLAY", "wayland-1")])));
    assert!(wayland_session(read(&[("XDG_SESSION_TYPE", "wayland")])));
    assert!(wayland_session(read(&[
        ("WAYLAND_DISPLAY", ""),
        ("XDG_SESSION_TYPE", "wayland"),
    ])));
    // The compositor connection wins over a stale session type.
    assert!(wayland_session(read(&[
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("XDG_SESSION_TYPE", "x11"),
    ])));
    assert!(!wayland_session(read(&[("XDG_SESSION_TYPE", "x11")])));
    assert!(!wayland_session(read(&[])));
}
