//! Property tests for path handling, one per past fix (#3012, P1.4a).
//!
//! Verbatim paths are built from parts whose meaning is known, so each case's
//! expected answer comes from how it was built, not from the code under test.

use std::borrow::Cow;
use std::path::PathBuf;

use proptest::prelude::*;
use proptest::sample::select;

use super::{strip_verbatim_path, strip_verbatim_prefix, validate_search_path, windows_git_path};

/// A name Windows reads the same with or without `\\?\`: no `.`/`..`, no trailing dot or
/// space, no `/`, and never a device name (the leading `d` rules those out).
fn safe_name() -> impl Strategy<Value = String> {
    (
        "[A-Za-z0-9_-]{0,6}",
        proptest::option::of("[A-Za-z0-9]{1,3}"),
    )
        .prop_map(|(stem, ext)| match ext {
            Some(ext) => format!("d{stem}.{ext}"),
            None => format!("d{stem}"),
        })
}

/// A name a plain (non-verbatim) path would read differently.
fn unsafe_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(".".to_string()),
        Just("..".to_string()),
        "[a-z]{1,4}".prop_map(|n| format!("{n}.")),
        "[a-z]{1,4}".prop_map(|n| format!("{n} ")),
        "[a-z]{1,4}".prop_map(|n| format!("{n}/x")),
        select(
            &["CON", "nul", "Aux", "prn", "COM1", "lpt9", "COM²", "con.txt", "NUL .log", "CONIN$"]
                [..]
        )
        .prop_map(str::to_string),
    ]
}

/// A verbatim path and its plain spelling: `\\?\C:\a\b` / `C:\a\b`, or `\\?\UNC\s\h\a` /
/// `\\s\h\a`.
fn verbatim(names: Vec<String>) -> impl Strategy<Value = (String, String)> {
    (any::<bool>(), "[A-Za-z]", any::<bool>()).prop_map(move |(unc, drive, trailing)| {
        let mut rest = names.join("\\");
        if trailing {
            rest.push('\\');
        }
        if unc {
            (format!(r"\\?\UNC\{rest}"), format!(r"\\{rest}"))
        } else {
            (format!(r"\\?\{drive}:\{rest}"), format!(r"{drive}:\{rest}"))
        }
    })
}

fn safe_verbatim() -> impl Strategy<Value = (String, String)> {
    proptest::collection::vec(safe_name(), 1..5).prop_flat_map(verbatim)
}

fn unsafe_verbatim() -> impl Strategy<Value = String> {
    (
        proptest::collection::vec(safe_name(), 1..4),
        unsafe_name(),
        any::<prop::sample::Index>(),
    )
        .prop_flat_map(|(mut names, bad, at)| {
            names.insert(at.index(names.len() + 1), bad);
            verbatim(names)
        })
        .prop_map(|(path, _)| path)
}

proptest! {
    /// From 63e68fc7a (#347) and 83012e7fd (#1735): git.exe rejects `\\?\` paths, so a drive
    /// or UNC verbatim path whose plain spelling names the same folder is always rewritten.
    #[test]
    fn a_verbatim_path_with_a_plain_twin_is_rewritten((path, plain) in safe_verbatim()) {
        let rewritten = windows_git_path(&path);
        prop_assert_eq!(rewritten.as_ref(), plain.as_str());
        prop_assert_eq!(strip_verbatim_path(PathBuf::from(&path)), PathBuf::from(&plain));
    }

    /// From 83012e7fd (#1735) and 72ad09df5 (#2147): Windows would read the plain spelling
    /// of these as another folder (a trailing dot or space trimmed, `.`/`..` resolved, `/`
    /// split, a device name opened), so they keep their verbatim spelling.
    #[test]
    fn a_verbatim_path_without_a_plain_twin_is_kept(path in unsafe_verbatim()) {
        prop_assert!(matches!(windows_git_path(&path), Cow::Borrowed(_)), "rewrote {:?}", path);
        prop_assert_eq!(strip_verbatim_path(PathBuf::from(&path)), PathBuf::from(&path));
    }

    /// From 72ad09df5 (#2147): a `\\?\Volume{GUID}\` root has no plain spelling. Stripping the
    /// prefix left a relative `Volume{…}\…` path, so project roots keep it verbatim.
    #[test]
    fn a_volume_guid_root_is_kept(guid in "[0-9a-f]{8}-[0-9a-f]{4}", names in proptest::collection::vec(safe_name(), 0..4)) {
        let path = format!(r"\\?\Volume{{{guid}}}\{}", names.join("\\"));
        prop_assert!(matches!(windows_git_path(&path), Cow::Borrowed(_)));
        prop_assert_eq!(strip_verbatim_path(PathBuf::from(&path)), PathBuf::from(&path));
    }

    /// From be696dfc8 (#364): only a leading `\\?\` is rewritten. Every other path comes back
    /// as it was, leading whitespace included (it used to be trimmed).
    #[test]
    fn a_path_without_the_prefix_is_returned_as_is(
        path in prop_oneof![
            "[ \t]{0,3}[A-Za-z0-9 ._:/\\\\?-]{0,24}",
            // The old bug: a prefix right after leading whitespace was stripped too.
            "[ \t]{1,3}\\\\\\\\\\?\\\\(UNC\\\\)?[A-Za-z]:?\\\\[a-z]{0,8}",
        ]
    ) {
        prop_assume!(!path.starts_with(r"\\?\"));
        let stripped = strip_verbatim_prefix(&path);
        prop_assert_eq!(stripped.as_ref(), path.as_str());
        prop_assert!(matches!(strip_verbatim_prefix(&path), Cow::Borrowed(_)));
        let for_git = windows_git_path(&path);
        prop_assert_eq!(for_git.as_ref(), path.as_str());
    }
}

/// A project root with `a/b` and `c` inside, a folder outside it, and (on Unix) a symlink
/// `link` inside the root that points outside.
struct Tree {
    _dir: tempfile::TempDir,
    root: PathBuf,
    outside: PathBuf,
}

fn tree() -> Tree {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    for sub in [
        root.join("a").join("b"),
        root.join("c"),
        outside.join("secret"),
    ] {
        std::fs::create_dir_all(sub).expect("create dir");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).expect("symlink");
    Tree {
        _dir: dir,
        root,
        outside,
    }
}

/// A search path: relative to the root, absolute inside it, or absolute outside it.
fn search_path() -> impl Strategy<Value = (u8, Vec<&'static str>)> {
    (
        0u8..3,
        proptest::collection::vec(
            select(&["a", "b", "c", "link", "secret", ".", ".."][..]),
            0..4,
        ),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// From 0662a84a9 (#204): a file search never reaches outside its project. Whatever path
    /// comes in (relative, absolute, with `..`, through a symlink), an accepted path is the
    /// canonical form of a folder inside the canonical root, and a path with `..` is refused.
    #[test]
    fn a_search_path_never_resolves_outside_the_project((base, names) in search_path()) {
        let tree = tree();
        let joined = names.join(std::path::MAIN_SEPARATOR_STR);
        let path = match base {
            0 => joined.clone(),
            1 => tree.root.join(&joined).to_string_lossy().into_owned(),
            _ => tree.outside.join(&joined).to_string_lossy().into_owned(),
        };
        let root = std::fs::canonicalize(&tree.root).unwrap();
        // An existing folder inside the root, reached without `..` or the symlink, is accepted:
        // refusing everything would satisfy the boundary rule below on its own.
        let plainly_inside = base < 2
            && !names.contains(&"..")
            && !names.contains(&"link")
            && tree.root.join(&joined).exists();
        let result = validate_search_path(&path, tree.root.to_str().unwrap());
        if plainly_inside {
            prop_assert!(result.is_ok(), "refused {:?}: {:?}", path, result);
        }
        if let Ok(found) = result {
            prop_assert!(found.starts_with(&root), "{:?} resolved outside the root to {:?}", path, found);
            prop_assert!(found.is_dir() || found.is_file());
            prop_assert!(!names.contains(&".."), "accepted {:?}", path);
        }
    }
}
