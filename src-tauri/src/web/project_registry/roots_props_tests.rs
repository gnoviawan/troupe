//! Which files a client may touch: those in the folder of a project that is not archived. The rule:
//! that follows each change of the project list, and folders that come and go on disk, at once. If
//! it broke, a client could still read a project that was removed, or not open one just added.
//!
//! Not in here: a project's folder that is replaced by a link to another place while the host runs.
//! The host then refuses its files until the project list changes or it starts again.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::tests::{sample, tempdir_like};
use super::*;

/// `ab` begins like `a` and is another folder, `link` leads to `b`, `gone` is not there at first.
const FOLDERS: [&str; 6] = ["a", "a/sub", "ab", "b", "link", "gone"];

#[derive(Clone, Debug)]
enum Step {
    /// A project is added, or moves to another folder.
    Put(usize, &'static str),
    Archive(usize, bool),
    Remove(usize),
    /// A new list: the folder of each project, and whether it is archived.
    Set(Vec<(&'static str, bool)>),
    Delete(&'static str),
    Create(&'static str),
    /// `b` gets another name on disk.
    MoveAway,
}

fn step() -> impl Strategy<Value = Step> {
    let folder = || prop::sample::select(FOLDERS.to_vec());
    prop_oneof![
        6 => (0..3usize, folder()).prop_map(|(id, folder)| Step::Put(id, folder)),
        3 => (0..3usize, any::<bool>()).prop_map(|(id, archived)| Step::Archive(id, archived)),
        2 => (0..3usize).prop_map(Step::Remove),
        1 => prop::collection::vec((folder(), any::<bool>()), 0..4).prop_map(Step::Set),
        3 => folder().prop_map(Step::Delete),
        3 => folder().prop_map(Step::Create),
        1 => Just(Step::MoveAway),
    ]
}

fn create(root: &Path, folder: &str) {
    let path = root.join(folder);
    if folder != "link" {
        std::fs::create_dir_all(path).unwrap();
    } else if std::fs::symlink_metadata(&path).is_err() {
        std::os::unix::fs::symlink(root.join("b"), path).unwrap();
    }
}

fn delete(root: &Path, folder: &str) {
    let path = root.join(folder);
    let _ = if folder == "link" { std::fs::remove_file(path) } else { std::fs::remove_dir_all(path) };
}

fn check(registry: &ProjectRegistry, root: &Path, projects: &BTreeMap<String, (&str, bool)>) -> Result<(), TestCaseError> {
    // What the disk says now, without anything kept from before.
    let now = |id: &str| {
        let (folder, archived) = projects.get(id)?;
        std::fs::canonicalize(root.join(folder)).ok().filter(|_| !archived)
    };
    for id in ["p0", "p1", "p2"] {
        prop_assert_eq!(registry.canonical_root(id), now(id), "the folder of {} in {:?}", id, projects);
    }
    for folder in FOLDERS.iter().copied().chain(["moved", ""]) {
        for path in [root.join(folder), root.join(folder).join("file")] {
            let inside = projects.keys().filter_map(|id| now(id)).any(|folder| path.starts_with(folder));
            prop_assert_eq!(registry.is_within_any_registered_root(&path), inside, "{:?} with {:?}", path, projects);
        }
    }
    Ok(())
}

fn run(root: &Path, steps: &[Step]) -> Result<(), TestCaseError> {
    let text = |folder: &str| root.join(folder).to_str().unwrap().to_owned();
    for folder in FOLDERS.iter().filter(|folder| **folder != "gone") {
        create(root, folder);
    }
    let registry = ProjectRegistry::new();
    let mut projects: BTreeMap<String, (&str, bool)> = BTreeMap::new();
    for step in steps {
        match step {
            Step::Put(id, folder) => {
                let id = format!("p{id}");
                registry.upsert(sample(&id, Some(&text(folder)), false));
                projects.insert(id, (folder, false));
            }
            Step::Archive(id, archived) => {
                let id = format!("p{id}");
                let known = projects.get_mut(&id).map(|project| project.1 = *archived).is_some();
                prop_assert_eq!(registry.update(&id, None, None, Some(*archived)), known);
            }
            Step::Remove(id) => {
                let id = format!("p{id}");
                prop_assert_eq!(registry.remove(&id), projects.remove(&id).is_some());
            }
            Step::Set(list) => {
                projects = list.iter().enumerate().map(|(id, project)| (format!("p{id}"), *project)).collect();
                let list = projects.iter().map(|(id, (folder, archived))| sample(id, Some(&text(folder)), *archived));
                registry.set(list.collect(), None);
            }
            Step::Delete(folder) => delete(root, folder),
            Step::Create(folder) => create(root, folder),
            Step::MoveAway => {
                let _ = std::fs::rename(root.join("b"), root.join("moved"));
            }
        }
        check(&registry, root, &projects)?;
    }
    Ok(())
}

proptest! {
    #[test]
    fn a_client_may_touch_the_folders_of_the_projects_in_the_list(steps in prop::collection::vec(step(), 1..20)) {
        let root = tempdir_like("props");
        let result = run(&root, &steps);
        let _ = std::fs::remove_dir_all(&root);
        result?;
    }
}
