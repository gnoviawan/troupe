//! Properties for loading `projects.json` (#3012, P1.3s), from 29a5efb2b (#2318): a desktop
//! server loads the file leniently, so one deleted project folder does not stop Troupe from
//! starting, while a standalone server still refuses a bad root.
//!
//! A file is generated as parts: projects whose root is an existing folder, a missing path,
//! a file, or empty, sometimes spelled through `..`; archived or not; a default project id;
//! a schema version. The oracle is
//! the documented rule set of `load_with`:
//!
//! * `Strict` fails on the first root that is not an existing folder, naming its project, and
//!   otherwise keeps every root, canonicalized in its everyday spelling (no Windows `\\?\`
//!   prefix), in order;
//! * `Lenient` keeps every root exactly as stored, in order;
//! * the default project survives only when it names a loaded, unarchived root with a path;
//! * a schema newer than this build is refused before parsing and is not backed up as corrupt.

use std::path::{Path, PathBuf};

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::json;

use super::{FileProjectRegistry, ProjectRegistryError, RootCheck, SCHEMA_VERSION};
use crate::path_validation::strip_verbatim_path;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Root {
    Folder,
    Missing,
    File,
    Empty,
}

#[derive(Clone, Debug)]
struct Project {
    root: Root,
    archived: bool,
    /// Stored as `project-i/../project-i`: a spelling canonicalization changes.
    roundabout: bool,
}

#[derive(Clone, Debug)]
enum DefaultId {
    None,
    /// The project at this index (when there is one).
    Project(usize),
    Ghost,
}

fn project() -> impl Strategy<Value = Project> {
    (
        prop_oneof![5 => Just(Root::Folder), 2 => Just(Root::Missing), 1 => Just(Root::File), 1 => Just(Root::Empty)],
        proptest::bool::weighted(0.25),
        any::<bool>(),
    )
        .prop_map(|(root, archived, roundabout)| Project { root, archived, roundabout })
}

fn default_choice() -> impl Strategy<Value = DefaultId> {
    prop_oneof![
        1 => Just(DefaultId::None),
        3 => (0usize..5).prop_map(DefaultId::Project),
        1 => Just(DefaultId::Ghost),
    ]
}

/// Writes the projects' roots under `dir` and returns each stored path.
fn lay_out(dir: &Path, projects: &[Project]) -> Vec<PathBuf> {
    projects
        .iter()
        .enumerate()
        .map(|(i, project)| {
            let path = dir.join(format!("project-{i}"));
            match project.root {
                Root::Folder => std::fs::create_dir(&path).expect("a folder"),
                Root::File => std::fs::write(&path, b"not a folder").expect("a file"),
                Root::Missing => {}
                Root::Empty => return PathBuf::new(),
            }
            if project.roundabout {
                path.join("..").join(format!("project-{i}"))
            } else {
                path
            }
        })
        .collect()
}

fn write_file(
    file: &Path,
    version: u32,
    projects: &[Project],
    paths: &[PathBuf],
    default: Option<String>,
) {
    let entries: Vec<_> = projects
        .iter()
        .zip(paths)
        .enumerate()
        .map(|(i, (project, path))| {
            json!({ "id": format!("p{i}"), "name": format!("Project {i}"), "path": path, "color": "#888", "isArchived": project.archived })
        })
        .collect();
    let mut body = json!({ "schemaVersion": version, "projects": entries, "imported": false });
    if let Some(id) = default {
        body["defaultProjectId"] = json!(id);
    }
    std::fs::write(file, serde_json::to_vec(&body).expect("json")).expect("the projects file");
}

fn default_id(default: &DefaultId, count: usize) -> Option<String> {
    match default {
        DefaultId::None => None,
        DefaultId::Project(i) => Some(format!("p{}", i % count.max(1))),
        DefaultId::Ghost => Some("ghost".into()),
    }
}

/// The default that survives: it names a loaded, unarchived root whose path is not empty.
fn surviving_default(
    id: &Option<String>,
    projects: &[Project],
    paths: &[PathBuf],
) -> Option<String> {
    let id = id.as_ref()?;
    let i: usize = id.strip_prefix('p')?.parse().ok()?;
    let keeps = i < projects.len() && !projects[i].archived && !paths[i].as_os_str().is_empty();
    keeps.then(|| id.clone())
}

fn ids_and_paths(registry: &FileProjectRegistry) -> Vec<(String, PathBuf)> {
    registry
        .roots()
        .iter()
        .map(|r| (r.id.clone(), r.path.clone()))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn strict_and_lenient_loads_follow_the_roots(
        projects in proptest::collection::vec(project(), 0..5),
        default in default_choice(),
        version in 1u32..=SCHEMA_VERSION,
    ) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = lay_out(dir.path(), &projects);
        let id = default_id(&default, projects.len());
        let file = dir.path().join("projects.json");
        write_file(&file, version, &projects, &paths, id.clone());

        let stored: Vec<(String, PathBuf)> = paths.iter().enumerate().map(|(i, p)| (format!("p{i}"), p.clone())).collect();
        let lenient = FileProjectRegistry::load_with(&file, RootCheck::Lenient).expect("a lenient load never fails on roots");
        prop_assert_eq!(ids_and_paths(&lenient), stored.clone(), "lenient keeps every root as stored");
        prop_assert_eq!(lenient.default_project_id().map(str::to_owned), surviving_default(&id, &projects, &paths));

        let first_bad = projects.iter().position(|p| p.root != Root::Folder);
        match (FileProjectRegistry::load_with(&file, RootCheck::Strict), first_bad) {
            (Err(ProjectRegistryError::InvalidRoot { id: bad, .. }), Some(i)) => prop_assert_eq!(bad, format!("p{i}")),
            (Ok(strict), None) => {
                let canonical: Vec<(String, PathBuf)> = stored.iter().map(|(id, p)| (id.clone(), strip_verbatim_path(p.canonicalize().expect("a folder")))).collect();
                prop_assert_eq!(ids_and_paths(&strict), canonical, "strict keeps every root, canonicalized");
                prop_assert_eq!(strict.default_project_id().map(str::to_owned), surviving_default(&id, &projects, &paths));
            }
            (other, first_bad) => prop_assert!(false, "strict load {:?} with the first bad root at {:?}", other.map(|r| ids_and_paths(&r)), first_bad),
        }

        // A lenient registry saved and loaded again is the same registry.
        let saved = dir.path().join("saved.json");
        lenient.save_atomic(&saved).expect("save");
        let again = FileProjectRegistry::load_with(&saved, RootCheck::Lenient).expect("reload");
        prop_assert_eq!(&again, &lenient);
    }

    #[test]
    fn a_newer_schema_is_refused_and_not_backed_up(
        projects in proptest::collection::vec(project(), 0..3),
        ahead in 1u32..4,
        check in select(&[RootCheck::Strict, RootCheck::Lenient][..]),
        reshaped in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = lay_out(dir.path(), &projects);
        let file = dir.path().join("projects.json");
        write_file(&file, SCHEMA_VERSION + ahead, &projects, &paths, None);
        if reshaped {
            // A newer build may change the shape: this one must not read it as corrupt.
            let mut body: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).expect("read")).expect("json");
            body["projects"] = json!({ "byId": body["projects"].take() });
            std::fs::write(&file, serde_json::to_vec(&body).expect("json")).expect("write");
        }
        let listing = || {
            let mut names: Vec<_> = std::fs::read_dir(dir.path()).expect("list").map(|e| e.expect("entry").file_name()).collect();
            names.sort();
            names
        };
        let before = listing();
        let bytes = std::fs::read(&file).expect("read");
        match FileProjectRegistry::load_with(&file, check) {
            Err(ProjectRegistryError::BadSchemaVersion { expected, found }) => {
                prop_assert_eq!(expected, SCHEMA_VERSION);
                prop_assert_eq!(found, SCHEMA_VERSION + ahead);
            }
            other => prop_assert!(false, "{:?}", other.map(|r| ids_and_paths(&r))),
        }
        // Nothing was written, renamed or rewritten: same names, same bytes.
        prop_assert_eq!(listing(), before, "the directory changed");
        prop_assert!(std::fs::read(&file).expect("read") == bytes, "the file was rewritten");
    }
}
