//! Property for the files a canvas export may write (#3012, P1.3aw), from 212742ee1 (#1460):
//! every refusal said the path was "not a relative path inside the project", even when it was
//! one and a link in it led outside, so agents retried with other spellings. A refusal now
//! names its cause, and a link by its name and target.
//!
//! Each case builds a project and a folder beside it from random folders, files and links. The
//! links lead inside, outside, nowhere, in circles, or out and back in. An export then asks for
//! a random path. What should happen comes from [`real`], which follows links one at a time as
//! the kernel does and never calls `canonicalize`:
//! - a path is refused exactly when it is malformed, or its deepest existing part is outside
//!   the project or can't be followed, and the message names the first part that is to blame;
//! - an accepted path is written in the project, whenever its folders can exist;
//! - no other entry changes, inside the project or beside it, whatever the outcome.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use proptest::prelude::*;
use proptest::sample::select;

use super::{resolve_project_file, write_project_file, CanvasErrorCode, ProjectFile};

const NAMES: [&str; 3] = ["a", "b", "c"];
/// The project and the folder beside it. One name starts with the other.
const SIDES: [&str; 2] = ["project", "project-out"];

/// A place in the tree: which side, then names below it.
type Place = (usize, Vec<&'static str>);

#[derive(Clone, Debug)]
enum Kind {
    Folder,
    File,
    /// A link to a place that may or may not exist, by absolute path or relative to the link.
    Link(Place, bool),
}

fn place(project: u32, deepest: usize) -> impl Strategy<Value = Place> {
    let side = prop_oneof![project => Just(0), 1 => Just(1)];
    (
        side,
        proptest::collection::vec(select(&NAMES[..]), 0..=deepest),
    )
}

fn entry() -> impl Strategy<Value = (Place, Kind)> {
    let kind = prop_oneof![
        3 => Just(Kind::Folder),
        1 => Just(Kind::File),
        4 => (place(1, 2), any::<bool>()).prop_map(|(to, relative)| Kind::Link(to, relative)),
    ];
    (place(3, 3), kind)
}

/// What an export asks for: mostly names in the tree, some that no file may have.
fn requested() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        40 => select(&NAMES[..]),
        3 => select(&["new", "com", "console", "COM10", "nul-1", "."][..]),
        1 => select(&["..", "", "CON", "nul.txt", "Com1", "lpt9 .png", "a:b", "aux "][..]),
    ];
    let parts = proptest::collection::vec(part, 1..5).prop_map(|parts| parts.join("/"));
    prop_oneof![30 => parts, 1 => Just(String::new())]
}

/// Whether Windows would open a stream or a device for `part`. Only for the parts above.
fn reserved(part: &str) -> bool {
    ["CON", "nul.txt", "Com1", "lpt9 .png", "a:b", "aux "].contains(&part)
}

/// How many links the system follows in one path.
const MOST_LINKS: usize = if cfg!(target_os = "macos") { 32 } else { 40 };

/// Where `path` leads once every link in it is followed, if it exists.
fn real(path: &Path) -> Option<PathBuf> {
    let parts = |path: &Path| -> Vec<PathBuf> {
        path.components()
            .rev()
            .map(|part| part.as_os_str().into())
            .collect()
    };
    let mut left = parts(path);
    let mut at = PathBuf::new();
    let mut links = 0;
    while let Some(part) = left.pop() {
        if part == Path::new("..") {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        let kind = fs::symlink_metadata(&next).ok()?.file_type();
        if kind.is_symlink() {
            links += 1;
            if links > MOST_LINKS {
                return None;
            }
            left.extend(parts(&fs::read_link(&next).expect("the link")));
        } else if kind.is_dir() || left.is_empty() {
            at = next;
        } else {
            return None;
        }
    }
    Some(at)
}

/// Whether there is an entry at `path`, be it a link that leads nowhere.
fn entry_at(path: &Path) -> bool {
    let Some(folder) = real(path.parent().expect("a parent")) else {
        return false;
    };
    fs::symlink_metadata(folder.join(path.file_name().expect("a name"))).is_ok()
}

/// Every entry below `folder`, links as they are, with a file's text or a link's target.
fn snapshot(folder: &Path, into: &mut BTreeMap<PathBuf, String>) {
    for entry in fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        let kind = fs::symlink_metadata(&path).expect("an entry").file_type();
        let what = if kind.is_symlink() {
            format!(
                "link to {}",
                fs::read_link(&path).expect("the link").display()
            )
        } else if kind.is_dir() {
            snapshot(&path, into);
            "folder".to_owned()
        } else {
            format!("file {}", fs::read_to_string(&path).expect("text"))
        };
        into.insert(path, what);
    }
}

/// A tree and a request. Some go out through one link and back in through another.
fn case() -> impl Strategy<Value = (Vec<(Place, Kind)>, String)> {
    let any = (proptest::collection::vec(entry(), 0..14), requested());
    let name = || select(&NAMES[..]);
    prop_oneof![
        9 => any,
        1 => (name(), name(), proptest::collection::vec(entry(), 0..6)).prop_map(
            |(out, back, more)| {
                let mut entries = vec![
                    ((0, vec![out]), Kind::Link((1, vec![]), false)),
                    ((1, vec![back]), Kind::Link((0, vec![]), false)),
                ];
                entries.extend(more);
                (entries, format!("{out}/{back}"))
            }
        ),
    ]
}

fn build(top: &Path, entries: &[(Place, Kind)]) {
    for side in SIDES {
        fs::create_dir(top.join(side)).expect("a folder");
    }
    let at = |(side, names): &Place| -> PathBuf {
        let mut path = top.join(SIDES[*side]);
        path.extend(names);
        path
    };
    for (place, kind) in entries {
        let path = at(place);
        // An entry goes in a real folder, where nothing is yet.
        let folder = path.parent().expect("a parent");
        if real(folder).as_deref() != Some(folder) || fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        if !folder.is_dir() {
            continue;
        }
        match kind {
            Kind::Folder => fs::create_dir(&path).expect("a folder"),
            Kind::File => fs::write(&path, "old").expect("a file"),
            Kind::Link(to, false) => symlink(at(to), &path).expect("a link"),
            Kind::Link(to, true) => {
                let mut target = PathBuf::new();
                for _ in place.1.iter() {
                    target.push("..");
                }
                target.push(SIDES[to.0]);
                target.extend(&to.1);
                symlink(target, &path).expect("a link");
            }
        }
    }
}

/// What an export to `requested` should come to.
#[derive(Debug)]
enum Expected {
    /// These parts of the message.
    Refused(Vec<String>),
    Allowed(ProjectFile),
}

fn expected(root: &Path, requested: &str) -> Expected {
    let refused =
        |parts: &[&str]| Expected::Refused(parts.iter().map(|p| (*p).to_owned()).collect());
    if requested.starts_with('/') {
        return refused(&["is absolute"]);
    }
    let parts: Vec<&str> = requested
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if let Some(bad) = parts.iter().find(|part| **part == ".." || reserved(part)) {
        return if *bad == ".." {
            refused(&["does not follow `..`"])
        } else {
            refused(&[&format!("`{bad}` names a Windows stream or device")])
        };
    }
    if parts.is_empty() {
        return refused(&["names no file"]);
    }
    let prefix = |count: usize| -> PathBuf { root.join(parts[..count].join("/")) };
    let existing = (1..=parts.len())
        .rev()
        .find(|count| entry_at(&prefix(*count)));
    let leads = existing.map(|count| real(&prefix(count)));
    if leads.is_none_or(|to| to.is_some_and(|to| to.starts_with(root))) {
        return Expected::Allowed(ProjectFile {
            absolute: prefix(parts.len()),
            relative: parts.join("/"),
        });
    }
    Expected::Refused(blame(root, &parts))
}

/// The parts of the message about the first of `parts` that leads outside or nowhere.
fn blame(root: &Path, parts: &[&str]) -> Vec<String> {
    for count in 1..=parts.len() {
        let name = parts[..count].join("/");
        match real(&root.join(&name)) {
            Some(to) if to.starts_with(root) => {}
            Some(to) => {
                return vec![
                    format!("`{name}` is a link to `{}`,", to.display()),
                    "outside the project".to_owned(),
                ]
            }
            None => return vec![format!("cannot tell whether `{name}` in")],
        }
    }
    unreachable!("some part leads outside")
}

/// The entry a write to `path` makes or replaces, if it can: its folders exist, or can be made
/// below one that does.
fn lands_at(root: &Path, path: &Path) -> Option<PathBuf> {
    let folder = path.parent().expect("a parent");
    let deepest = folder
        .ancestors()
        .find(|above| *above == root || entry_at(above))
        .expect("the project");
    let below = path.strip_prefix(deepest).expect("a path below it");
    let entry = real(deepest).filter(|folder| folder.is_dir())?.join(below);
    // Renaming over a folder fails, over a link or a file it doesn't.
    let folder = fs::symlink_metadata(&entry).is_ok_and(|entry| entry.is_dir());
    (!folder).then_some(entry)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn an_export_writes_in_the_project_or_says_what_leads_out(
        (entries, requested) in case(),
        through_link in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("temp dir");
        let top = fs::canonicalize(dir.path()).expect("the temp dir");
        build(&top, &entries);
        let root = top.join(SIDES[0]);
        // The project may itself be opened through a link.
        let opened = if through_link {
            symlink(&root, top.join("opened")).expect("a link");
            top.join("opened")
        } else {
            root.clone()
        };
        let mut before = BTreeMap::new();
        snapshot(&top, &mut before);
        let expected = expected(&root, &requested);
        // Worked out before the write: `b/b` with `b` a link to the project replaces `b`.
        let (lands, folder) = match &expected {
            Expected::Allowed(file) => {
                let folder = file.absolute.parent().expect("a parent");
                (lands_at(&root, &file.absolute), real(folder))
            }
            Expected::Refused(_) => (None, None),
        };

        let resolved = resolve_project_file(&opened, &requested);
        let written = write_project_file(&opened, &requested, b"new");
        let mut after = BTreeMap::new();
        snapshot(&top, &mut after);

        match &expected {
            Expected::Refused(parts) => {
                for error in [resolved.unwrap_err(), written.unwrap_err()] {
                    prop_assert_eq!(error.code, CanvasErrorCode::UnsupportedInKiosk);
                    for part in parts {
                        prop_assert!(error.message.contains(part), "no {part:?} in {error:?}");
                    }
                }
                prop_assert_eq!(after, before);
            }
            Expected::Allowed(file) => {
                prop_assert_eq!(resolved.as_ref(), Ok(file));
                if folder.is_some_and(|folder| !folder.starts_with(&root)) {
                    // Out through one link and back through the last part: the path ends in the
                    // project, but the file would be put in the folder outside.
                    let parts: Vec<&str> = file.relative.split('/').collect();
                    let error = written.unwrap_err();
                    prop_assert_eq!(error.code, CanvasErrorCode::UnsupportedInKiosk);
                    for part in blame(&root, &parts) {
                        prop_assert!(error.message.contains(&part), "no {part:?} in {error:?}");
                    }
                } else if let Some(entry) = lands {
                    prop_assert_eq!(written.as_ref(), Ok(file));
                    prop_assert!(entry.starts_with(&root), "written to {}", entry.display());
                    prop_assert_eq!(after.remove(&entry), Some("file new".to_owned()));
                    before.remove(&entry);
                    // Only the folders on the way to the file may be new.
                    for folder in entry.ancestors().skip(1).filter(|f| !before.contains_key(*f)) {
                        after.remove(folder);
                    }
                } else {
                    let error = written.unwrap_err();
                    prop_assert_eq!(error.code, CanvasErrorCode::EngineError, "{:?}", error);
                }
                prop_assert_eq!(after, before);
            }
        }
    }
}
