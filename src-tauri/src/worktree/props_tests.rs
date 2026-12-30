//! Property tests for worktree name validation, one per past fix (#3012, P1.4c).

use std::path::{Component, Path};

use proptest::prelude::*;
use proptest::sample::select;

use super::manager::is_only_plain_folder_names;

/// Names joined from plain parts and the parts that move a path (`.`, `..`, empty, a root).
fn name() -> impl Strategy<Value = String> {
    (
        proptest::option::of(select(&["/", "\\", "C:\\", "C:", "//server/"][..])),
        proptest::collection::vec(
            (
                select(&["feat", "login", "x", "a.b", "..", ".", "", " ", "...", "-x"][..]),
                select(&["/", "\\"][..]),
            ),
            1..5,
        ),
    )
        .prop_map(|(root, parts)| {
            let mut name = root.unwrap_or_default().to_string();
            for (i, (part, sep)) in parts.iter().enumerate() {
                if i > 0 {
                    name.push_str(sep);
                }
                name.push_str(part);
            }
            name
        })
}

/// Whether `name` names a folder below the worktrees folder, read as text: not rooted,
/// at least one real part, and no `.` or `..` part. Empty parts (`feat/`, `feat//x`) are
/// harmless: they still name a folder inside. `\` separates only on Windows.
fn plain_by_segments(name: &str) -> bool {
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    !name.starts_with(separators)
        && (cfg!(not(windows)) || !name.contains(':'))
        && name.split(separators).any(|part| !part.is_empty())
        && name
            .split(separators)
            .all(|part| part != "." && part != "..")
}

proptest! {
    /// From 80ca4c5d4 (#1219): a worktree with no explicit target is created at
    /// `<project>/.termul/worktrees/<name>/`, so only a name made of plain folder names may
    /// build that path. `../../x` used to place the worktree outside the project.
    #[test]
    fn a_default_worktree_target_never_leaves_the_worktrees_folder(name in name()) {
        if is_only_plain_folder_names(&name) {
            // Depth below `.termul/worktrees/`: a root, a drive, or a `..` that climbs above
            // the folder leaves it.
            let mut depth: i32 = 0;
            for component in Path::new(&name).components() {
                match component {
                    Component::ParentDir => depth -= 1,
                    Component::Normal(_) => depth += 1,
                    Component::CurDir => {}
                    Component::RootDir | Component::Prefix(_) => {
                        prop_assert!(false, "{:?} is absolute", name);
                    }
                }
                prop_assert!(depth >= 0, "{:?} climbs out of the worktrees folder", name);
            }
            prop_assert!(depth >= 1, "{:?} names the worktrees folder itself", name);
            // `\` separates only on Windows; on POSIX `..\feat` is one folder named that
            // (a literal backslash), which stays inside the worktrees folder.
            let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
            prop_assert!(
                !name.split(separators).any(|part| part == "." || part == ".."),
                "{:?} was accepted with a . or .. part", name
            );
            // POSIX reads `\` as part of a name, so the text check is stricter than the
            // component check there; it must never accept what the text check refuses on
            // a `/`-only name.
            if !name.contains('\\') {
                prop_assert!(plain_by_segments(&name), "{:?} was accepted", name);
            }
        }
        // Every name of plain folder names is accepted (refusing all would pass the above).
        if plain_by_segments(&name) && !name.contains('\\') {
            prop_assert!(is_only_plain_folder_names(&name), "{:?} was refused", name);
        }
    }
}
