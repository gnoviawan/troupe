//! Differential property test for resolving a headless agent's file path (#3012, P1.3af),
//! from c1bcfca8e (#1718): `resolve` used to fold `..` before following symlinks, so with
//! `docs/link` pointing outside the run folder, `docs/link/../secret.txt` passed as
//! `docs/secret.txt` while the OS opened a file outside. It now canonicalizes the prefix
//! before each `..`, the way the OS walks a path.
//!
//! A temp tree holds the root with plain dirs and files and symlinks that lead inside the root,
//! outside it, and above it, beside an outside dir. Paths are random component sequences over
//! those names, `.`, `..` and a name that doesn't exist, weighted toward a symlink followed by
//! `..` and toward several `..` runs in one path. The OS is the oracle:
//! - for a path it can walk, `resolve` must give exactly `canonicalize`'s answer;
//! - for a new file, it must give the canonical parent joined with the new name, which is
//!   where a write would land.
//!
//! In both cases `path_permitted` must admit the path exactly when that location is inside
//! the root. One difference is allowed: `resolve` refuses (`None`) a walk that climbs past `/`,
//! where the OS stays at `/`. A refusal only denies, so it is allowed for exactly that walk,
//! when it lands outside the root.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};

use proptest::prelude::*;

use super::{path_permitted, resolve};

/// Path segments: single names, and the moves that matter here, a symlink followed by `..`
/// and a `..` back into `a`, where the symlinks live.
fn segment() -> impl Strategy<Value = Vec<&'static str>> {
    prop_oneof![
        3 => proptest::sample::select(
            &["a", "b", "in", "out", "up", "f.txt", "g.txt", "sub", "..", ".", "new.txt"][..]
        )
        .prop_map(|name| vec![name]),
        2 => proptest::sample::select(&["in", "out", "up"][..]).prop_map(|link| vec![link, ".."]),
        1 => Just(vec!["..", "a"]),
    ]
}

/// A path below the root: usually starting in `a`, then one to four segments.
fn parts() -> impl Strategy<Value = Vec<&'static str>> {
    (
        proptest::bool::weighted(0.8),
        proptest::collection::vec(segment(), 1..5),
    )
        .prop_map(|(in_a, segments)| {
            let mut parts = if in_a { vec!["a"] } else { Vec::new() };
            parts.extend(segments.into_iter().flatten());
            parts
        })
}

/// The tree, rooted at a canonical temp dir:
///
/// ```text
/// base/root/a/f.txt
/// base/root/a/in  -> base/root/b
/// base/root/a/out -> base/outside/sub
/// base/root/a/up  -> base
/// base/root/b/
/// base/outside/sub/g.txt
/// ```
fn tree() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let base = dir.path().canonicalize().expect("a canonical temp dir");
    let root = base.join("root");
    fs::create_dir_all(root.join("a")).expect("root/a");
    fs::create_dir_all(root.join("b")).expect("root/b");
    fs::create_dir_all(base.join("outside/sub")).expect("outside/sub");
    fs::write(root.join("a/f.txt"), "inside").expect("f.txt");
    fs::write(base.join("outside/sub/g.txt"), "outside").expect("g.txt");
    symlink(root.join("b"), root.join("a/in")).expect("a/in");
    symlink(base.join("outside/sub"), root.join("a/out")).expect("a/out");
    symlink(&base, root.join("a/up")).expect("a/up");
    (dir, root)
}

/// Where the OS lands for `full`: the canonical path when it exists, else the canonical
/// parent joined with a new final name. `None` when the OS can't get there.
fn os_location(full: &Path) -> Option<PathBuf> {
    if let Ok(canonical) = full.canonicalize() {
        return Some(canonical);
    }
    let Some(Component::Normal(name)) = full.components().next_back() else {
        return None;
    };
    let parent = full.parent()?.canonicalize().ok()?;
    parent.is_dir().then(|| parent.join(name))
}

/// Whether walking `full` the way the OS does takes a `..` at `/`, where the OS stays put:
/// each `..` leaves the real (symlink-followed) location of the path so far.
fn climbs_past_root(full: &Path) -> bool {
    let mut current = PathBuf::from("/");
    for component in full.components() {
        match component {
            Component::Normal(name) => current.push(name),
            Component::ParentDir => {
                let real = current.canonicalize().unwrap_or_else(|_| current.clone());
                match real.parent() {
                    Some(parent) => current = parent.to_path_buf(),
                    None => return true,
                }
            }
            _ => {}
        }
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn resolve_lands_where_the_os_does(
        parts in parts(),
    ) {
        let (_dir, root) = tree();
        let full = parts.iter().fold(root.clone(), |path, part| path.join(part));
        let Some(landed) = os_location(&full) else {
            return Ok(());
        };
        let inside = landed.starts_with(&root);
        match resolve(&root, &full) {
            Some(resolved) => prop_assert_eq!(resolved, landed, "{:?}", parts),
            // `resolve` refuses a walk that climbs past `/`, where the OS stays at `/`. Only
            // that walk may be refused, and only when it lands outside the root.
            None => prop_assert!(
                climbs_past_root(&full) && !inside,
                "{:?} refused but lands at {:?}",
                parts,
                landed
            ),
        }
        prop_assert_eq!(path_permitted(&root, &full), inside, "{:?}", parts);
    }
}
