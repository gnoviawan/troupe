//! Property for the git write block in a worktree that went away (#3012, P1.3b).
//!
//! From 59c442628 (#2895): `is_write_blocked` (`isGitWriteBlocked`) refuses a git write in a
//! path that is unresolved for some project (inside its managed worktree folder, under no
//! worktree it lists) and resolved for none. Paths here are built from segments and rendered
//! in the forms the app meets (a trailing slash, Windows backslashes and letter case), and the
//! oracle works on the segments, apart from the code's string prefixes.

use proptest::prelude::*;
use proptest::sample::{select, subsequence};

use super::is_write_blocked;
use crate::prefs::{ClientFields, Worktree};
use crate::projects::Project;

const MANAGED: [&str; 2] = [".termul", "worktrees"];
const NAMES: [&str; 2] = ["x", "y"];

/// The project roots: a folder, one whose name starts with the first's, one inside the first's
/// managed worktree folder, and a Windows folder.
const ROOTS: [&[&str]; 4] = [
    &["w", "p0"],
    &["w", "p0x"],
    &["w", "p0", ".termul", "worktrees", "x"],
    &["E:", "Proj"],
];

fn segs(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

fn windows(path: &[String]) -> bool {
    path.first().is_some_and(|s| s.ends_with(':'))
}

/// How a path is written.
#[derive(Clone, Copy, Debug)]
struct Form {
    trailing: bool,
    backslash: bool,
    upper: bool,
}

fn form() -> impl Strategy<Value = Form> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(trailing, backslash, upper)| Form {
        trailing,
        backslash,
        upper,
    })
}

fn render(path: &[String], form: Form) -> String {
    let mut text = if windows(path) {
        let sep = if form.backslash { "\\" } else { "/" };
        let joined = path.join(sep);
        if form.upper {
            joined.to_uppercase()
        } else {
            joined.to_lowercase()
        }
    } else {
        format!("/{}", path.join("/"))
    };
    if form.trailing {
        text.push(if windows(path) && form.backslash {
            '\\'
        } else {
            '/'
        });
    }
    text
}

/// One project as the generator builds it: which root, which worktrees it lists, and how its
/// paths are written.
#[derive(Clone, Debug)]
struct Spec {
    root: usize,
    listed: Vec<&'static str>,
    form: Form,
}

fn managed(root: &[String], name: &str) -> Vec<String> {
    let mut path = root.to_vec();
    path.extend(MANAGED.iter().map(|s| (*s).to_owned()));
    path.push(name.to_owned());
    path
}

fn project(spec: &Spec) -> Project {
    let root = segs(ROOTS[spec.root]);
    let worktrees = spec
        .listed
        .iter()
        .map(|name| Worktree {
            id: (*name).into(),
            name: (*name).into(),
            branch: format!("b-{name}"),
            path: render(&managed(&root, name), spec.form),
            created_at: "2026-01-01T00:00:00.000Z".into(),
            outside_project_root: None,
        })
        .collect();
    Project {
        id: format!("p{}", spec.root),
        name: "P".into(),
        color: "blue".into(),
        path: Some(render(&root, spec.form)),
        is_active: None,
        is_default: None,
        is_archived: None,
        client: ClientFields {
            is_git_repo: Some(true),
            worktrees: Some(worktrees),
            ..ClientFields::default()
        },
    }
}

fn same(a: &str, b: &str, windows: bool) -> bool {
    if windows {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn inside(parent: &[String], path: &[String]) -> bool {
    let win = windows(parent) && windows(path);
    path.len() >= parent.len() && parent.iter().zip(path).all(|(a, b)| same(a, b, win))
}

#[derive(Debug, PartialEq)]
enum State {
    Resolved,
    Unresolved,
}

/// The spec, on segments: the deepest of the project's folder and listed worktrees holding the
/// path; a listed worktree resolves it; else a path strictly inside the managed worktree folder
/// is unresolved; else the project folder resolves it.
fn state(spec: &Spec, path: &[String]) -> Option<State> {
    let root = segs(ROOTS[spec.root]);
    let deepest_worktree = spec
        .listed
        .iter()
        .map(|name| managed(&root, name))
        .filter(|w| inside(w, path))
        .map(|w| w.len())
        .max();
    if deepest_worktree.is_some() {
        return Some(State::Resolved);
    }
    let mut folder = root.clone();
    folder.extend(MANAGED.iter().map(|s| (*s).to_owned()));
    if inside(&folder, path) && path.len() > folder.len() {
        return Some(State::Unresolved);
    }
    inside(&root, path).then_some(State::Resolved)
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        0..ROOTS.len(),
        subsequence(&NAMES[..], 0..=NAMES.len()),
        form(),
    )
        .prop_map(|(root, listed, form)| Spec { root, listed, form })
}

fn specs() -> impl Strategy<Value = Vec<Spec>> {
    proptest::collection::vec(spec(), 0..4)
        .prop_map(|mut specs| {
            specs.sort_by_key(|s| s.root);
            specs.dedup_by_key(|s| s.root);
            specs
        })
        .prop_shuffle()
}

/// A path the app may ask about: in a project folder, in a managed worktree (listed or not),
/// the managed folder itself, or a folder no project knows, with a sub-path.
/// What may follow the folder: nothing, a folder, a file.
const TAILS: [&[&str]; 3] = [&[], &["src"], &["src", "a.rs"]];

fn path() -> impl Strategy<Value = Vec<String>> {
    (
        0..ROOTS.len(),
        select(&["root", "worktree", "managed", "unknown"][..]),
        select(&NAMES[..]),
        select(&TAILS[..]),
    )
        .prop_map(|(root, kind, name, tail)| {
            let root = segs(ROOTS[root]);
            let mut path = match kind {
                "root" => root,
                "worktree" => managed(&root, name),
                "managed" => {
                    let mut p = root;
                    p.extend(MANAGED.iter().map(|s| (*s).to_owned()));
                    p
                }
                _ => segs(&["elsewhere", "repo"]),
            };
            path.extend(tail.iter().map(|s| (*s).to_owned()));
            path
        })
}

proptest! {
    /// A git write is refused exactly when the path is unresolved for some project and
    /// resolved for none, whatever the project order and however the paths are written.
    #[test]
    fn a_write_is_blocked_only_where_no_project_resolves_the_path(
        specs in specs(),
        path in path(),
        cwd_form in form(),
    ) {
        let projects: Vec<Project> = specs.iter().map(project).collect();
        let states: Vec<Option<State>> = specs.iter().map(|s| state(s, &path)).collect();
        let expected = states.contains(&Some(State::Unresolved)) && !states.contains(&Some(State::Resolved));
        let cwd = render(&path, cwd_form);
        prop_assert_eq!(is_write_blocked(Some(&cwd), &projects), expected, "{} in {:?}", cwd, specs);
    }

    /// No path is blocked when no project knows it, and an empty path never is.
    #[test]
    fn unknown_and_empty_paths_stay_writable(specs in specs(), cwd_form in form()) {
        let projects: Vec<Project> = specs.iter().map(project).collect();
        prop_assert!(!is_write_blocked(Some(&render(&segs(&["elsewhere", "repo"]), cwd_form)), &projects));
        prop_assert!(!is_write_blocked(Some(""), &projects));
        prop_assert!(!is_write_blocked(None, &projects));
    }

    /// A project whose folder sits in another project's managed worktree folder, under a name
    /// that project doesn't list: the path is unresolved for the outer project and resolved
    /// for the inner one, so the write goes through, in either project order. Without the
    /// inner project it is blocked. The property above rarely builds this nesting.
    #[test]
    fn a_project_inside_another_projects_worktree_folder_resolves_it(
        tail in select(&TAILS[..]),
        (outer_form, inner_form, cwd_form) in (form(), form(), form()),
        inner_first in any::<bool>(),
        inner_present in any::<bool>(),
    ) {
        let outer = Spec { root: 0, listed: vec!["y"], form: outer_form };
        let inner = Spec { root: 2, listed: vec![], form: inner_form };
        let mut specs = vec![outer];
        if inner_present {
            if inner_first { specs.insert(0, inner) } else { specs.push(inner) }
        }
        let projects: Vec<Project> = specs.iter().map(project).collect();
        let mut path = segs(ROOTS[2]);
        path.extend(tail.iter().map(|s| (*s).to_owned()));
        prop_assert_eq!(is_write_blocked(Some(&render(&path, cwd_form)), &projects), !inner_present);
    }
}
