//! Properties for the spawn-time PATH refresh (#3012, P1.3q).
//!
//! * From 9a551b569 (#687): under systemd `SHELL` is usually unset, so the login shell comes
//!   from the account database. A shell is used only when it is an absolute path to an
//!   existing file named like a known login shell; otherwise the choice falls back to the
//!   system shell, then `/bin/sh`.
//! * From b0d6e5063 (#275): the refreshed PATH keeps the fresh segments first, then the
//!   inherited ones not already present, trimmed, without empty segments, deduplicated (by
//!   letter case too when the delimiter is `;`, as on Windows).
//! * The login probe's PATH is the rest of the line after the last probe marker, whatever
//!   the shell printed around it.

use proptest::prelude::*;
use proptest::sample::select;

use super::{merge_path_segments, parse_login_path_output, PATH_PROBE_MARKER};

/// Segments free of `:`, for a `:`-delimited PATH.
const UNIX_SEGMENTS: [&str; 8] = [
    "/usr/bin",
    "/USR/bin",
    "/bin",
    " /opt/x ",
    "",
    "  ",
    "/home/me/.cargo/bin",
    "/bin/",
];
/// Segments free of `;`, for a `;`-delimited PATH.
const WINDOWS_SEGMENTS: [&str; 8] = [
    r"C:\Tools",
    r"c:\tools",
    r"C:\App",
    r" C:\App ",
    "",
    " ",
    r"D:\x",
    r"C:\Tools\",
];

fn path(segments: &'static [&'static str]) -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(select(segments), 0..6)
}

/// The documented merge, worked on the segments.
fn merged(fresh: &[&str], inherited: &[&str], delimiter: char) -> String {
    let mut keys: Vec<String> = Vec::new();
    let mut out: Vec<&str> = Vec::new();
    for segment in fresh.iter().chain(inherited) {
        let trimmed = segment.trim();
        let key = if delimiter == ';' {
            trimmed.to_ascii_lowercase()
        } else {
            trimmed.to_owned()
        };
        if !trimmed.is_empty() && !keys.contains(&key) {
            keys.push(key);
            out.push(trimmed);
        }
    }
    out.join(&delimiter.to_string())
}

/// Lines of shell startup output: never the probe marker itself.
const NOISE: [&[u8]; 7] = [
    b"",
    b"zsh: startup notice",
    b"PATH=/not/this:/usr/bin",
    b"__TERMUL_LOGIN_PATH__",
    b"__TERMUL_LOGIN_PATH_=/nope",
    b"\xff\xfe not utf-8",
    b"   ",
];

fn noise() -> impl Strategy<Value = Vec<u8>> {
    select(&NOISE[..]).prop_map(<[u8]>::to_vec)
}

/// A marker line: optional text before the marker on the same line, and the value after it.
fn marker() -> impl Strategy<Value = (&'static str, &'static str)> {
    (
        select(&["", "motd ", "\u{1b}[0m"][..]),
        select(&["/custom/bin:/usr/bin", " /a:/b ", "", "  ", r"C:\x;C:\y"][..]),
    )
}

proptest! {
    #[test]
    fn a_refreshed_path_keeps_fresh_segments_first_without_repeats(
        windows in any::<bool>(),
        fresh in path(&UNIX_SEGMENTS),
        inherited in path(&UNIX_SEGMENTS),
        fresh_w in path(&WINDOWS_SEGMENTS),
        inherited_w in path(&WINDOWS_SEGMENTS),
    ) {
        let (delimiter, fresh, inherited) = if windows { (';', fresh_w, inherited_w) } else { (':', fresh, inherited) };
        let join = |segments: &[&str]| segments.join(&delimiter.to_string());
        let out = merge_path_segments(&join(&fresh), &join(&inherited), delimiter);
        prop_assert_eq!(&out, &merged(&fresh, &inherited, delimiter), "{:?} + {:?}", fresh, inherited);
        // Merging again changes nothing: a refresh never grows the PATH by itself.
        prop_assert_eq!(&merge_path_segments(&out, &join(&inherited), delimiter), &out);
        prop_assert_eq!(&merge_path_segments(&out, &out, delimiter), &out);
    }

    #[test]
    fn the_probe_reads_the_path_after_the_last_marker(
        lines in proptest::collection::vec(prop_oneof![3 => noise().prop_map(Err), 2 => marker().prop_map(Ok)], 0..7),
        crlf in any::<bool>(),
    ) {
        let end: &[u8] = if crlf { b"\r\n" } else { b"\n" };
        let mut output = Vec::new();
        for line in &lines {
            match line {
                Err(noise) => output.extend_from_slice(noise),
                Ok((before, value)) => {
                    output.extend_from_slice(before.as_bytes());
                    output.extend_from_slice(PATH_PROBE_MARKER.as_bytes());
                    output.extend_from_slice(value.as_bytes());
                }
            }
            output.extend_from_slice(end);
        }
        let expected = lines.iter().rev().find_map(|line| line.as_ref().ok()).and_then(|(_, value)| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        });
        prop_assert_eq!(parse_login_path_output(&output), expected, "{:?}", String::from_utf8_lossy(&output));
    }
}

#[cfg(not(target_os = "windows"))]
mod shells {
    use proptest::prelude::*;
    use proptest::sample::select;

    use super::super::{is_trusted_shell_path, select_login_shell};

    const KNOWN: [&str; 8] = ["bash", "zsh", "fish", "sh", "dash", "ash", "ksh", "busybox"];
    const NAMES: [&str; 13] = [
        "bash", "zsh", "fish", "sh", "dash", "ash", "ksh", "busybox", "python", "bash.exe", "Bash",
        "evil", "zsh5",
    ];

    /// A shell value: an existing file named `name`, a missing absolute path, a relative
    /// name, or empty.
    #[derive(Clone, Debug)]
    enum Shell {
        Existing(&'static str),
        Missing(&'static str),
        Relative(&'static str),
        Empty,
    }

    fn shell() -> impl Strategy<Value = Shell> {
        prop_oneof![
            6 => select(&NAMES[..]).prop_map(Shell::Existing),
            1 => select(&NAMES[..]).prop_map(Shell::Missing),
            1 => select(&NAMES[..]).prop_map(Shell::Relative),
            1 => Just(Shell::Empty),
        ]
    }

    fn written(shell: &Shell, dir: &std::path::Path) -> String {
        match shell {
            Shell::Existing(name) => {
                let file = dir.join(name);
                std::fs::write(&file, b"").expect("a temp file");
                file.to_string_lossy().into_owned()
            }
            Shell::Missing(name) => dir
                .join("missing")
                .join(name)
                .to_string_lossy()
                .into_owned(),
            Shell::Relative(name) => format!("bin/{name}"),
            Shell::Empty => String::new(),
        }
    }

    fn trusted(shell: &Shell) -> bool {
        matches!(shell, Shell::Existing(name) if KNOWN.contains(name))
    }

    proptest! {
        /// The login shell is `SHELL` when trusted, else the account database's shell when
        /// trusted, else `/bin/sh`; trusted means an absolute path to an existing file named
        /// like a known login shell (exact name).
        #[test]
        fn the_login_shell_is_the_first_trusted_choice(env in proptest::option::of(shell()), system in proptest::option::of(shell())) {
            let dir = tempfile::tempdir().expect("a temp dir");
            let env_written = env.as_ref().map(|s| written(s, dir.path()));
            let system_written = system.as_ref().map(|s| written(s, dir.path()));
            for (shell, value) in [(&env, &env_written), (&system, &system_written)] {
                if let (Some(shell), Some(value)) = (shell, value) {
                    prop_assert_eq!(is_trusted_shell_path(value), trusted(shell), "{:?} as {:?}", shell, value);
                }
            }
            let expected = match (&env, &system) {
                (Some(shell), _) if trusted(shell) => env_written.clone().expect("written"),
                (_, Some(shell)) if trusted(shell) => system_written.clone().expect("written"),
                _ => "/bin/sh".to_owned(),
            };
            prop_assert_eq!(select_login_shell(env_written, system_written), expected, "{:?}, {:?}", env, system);
        }
    }
}
