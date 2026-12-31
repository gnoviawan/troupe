use std::fs;
use std::path::Path;

use super::{remove, rename, resolve_entry_path, resolve_existing_entry};

fn delete(path: &Path, recursive: bool) -> std::io::Result<()> {
    remove(&resolve_existing_entry(path).expect("a path"), recursive)
}

fn move_to(from: &Path, to: &Path) -> std::io::Result<()> {
    rename(
        &resolve_existing_entry(from).expect("a path"),
        &resolve_entry_path(to).expect("a path"),
    )
}

/// A folder with something in it goes only when the client asked for all of it.
#[test]
fn a_full_folder_needs_to_be_deleted_with_its_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::create_dir(at("full")).expect("a folder");
    fs::write(at("full/file"), "x").expect("a file");
    fs::create_dir(at("empty")).expect("a folder");
    fs::write(at("file"), "x").expect("a file");
    delete(&at("full"), false).expect_err("there is a file in it");
    assert!(at("full/file").exists());
    for (name, recursive) in [("full", true), ("empty", false), ("file", false)] {
        delete(&at(name), recursive).expect(name);
        assert!(!at(name).exists(), "{name}");
    }
}

/// Deleting `CLAUDE.md` where it is a link to `AGENTS.md` must not delete `AGENTS.md`.
#[cfg(unix)]
#[test]
fn deleting_a_link_keeps_what_it_leads_to() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::write(at("AGENTS.md"), "rules").expect("a file");
    fs::create_dir(at("real")).expect("a folder");
    fs::write(at("real/file"), "x").expect("a file");
    symlink("AGENTS.md", at("CLAUDE.md")).expect("a link");
    symlink("real", at("linked")).expect("a link");
    symlink("empty", at("to-empty")).expect("a link");
    fs::create_dir(at("empty")).expect("a folder");
    symlink("nowhere", at("dangling")).expect("a link");
    for (link, recursive) in [
        ("CLAUDE.md", false),
        ("linked", true),
        ("to-empty", false),
        ("dangling", false),
    ] {
        delete(&at(link), recursive).expect(link);
        assert!(fs::symlink_metadata(at(link)).is_err(), "{link} is gone");
    }
    assert_eq!(fs::read_to_string(at("AGENTS.md")).expect("kept"), "rules");
    assert!(at("real/file").exists() && at("empty").exists());
}

/// Renaming a linked `node_modules` must not move the folder of the main checkout.
#[cfg(unix)]
#[test]
fn renaming_a_link_moves_the_link() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::create_dir(at("main")).expect("a folder");
    fs::write(at("main/file"), "x").expect("a file");
    symlink(at("main"), at("node_modules")).expect("a link");
    move_to(&at("node_modules"), &at("modules")).expect("a rename");
    assert!(at("main/file").exists(), "the real folder stays");
    assert_eq!(fs::read_link(at("modules")).expect("a link"), at("main"));
    assert!(fs::symlink_metadata(at("node_modules")).is_err());
}

/// Renaming onto a name in use must not delete what has it.
#[test]
fn a_rename_never_replaces_another_entry() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::write(at("a.txt"), "a").expect("a file");
    fs::write(at("b.txt"), "b").expect("a file");
    fs::create_dir(at("folder")).expect("a folder");
    fs::create_dir(at("empty")).expect("a folder");
    for (from, to) in [("a.txt", "b.txt"), ("a.txt", "empty"), ("folder", "empty")] {
        let refused = move_to(&at(from), &at(to)).expect_err("the name is in use");
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(refused.to_string(), format!("\"{to}\" already exists"));
        assert!(at(from).exists() && at(to).exists(), "{from} to {to}");
    }
    assert_eq!(fs::read_to_string(at("b.txt")).expect("kept"), "b");
    // A link counts as one too, also when it leads nowhere.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("nowhere", at("link")).expect("a link");
        move_to(&at("a.txt"), &at("link")).expect_err("the name is in use");
    }
    move_to(&at("a.txt"), &at("c.txt")).expect("a free name");
    assert_eq!(fs::read_to_string(at("c.txt")).expect("moved"), "a");
}

/// Two hard links of one file are two names, and the system's rename would do nothing at all.
#[cfg(unix)]
#[test]
fn a_rename_onto_another_link_of_the_same_file_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::write(at("a.txt"), "a").expect("a file");
    fs::hard_link(at("a.txt"), at("b.txt")).expect("a hard link");
    let refused = move_to(&at("a.txt"), &at("b.txt")).expect_err("the name is in use");
    assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(at("a.txt").exists() && at("b.txt").exists());
    move_to(&at("a.txt"), &at("c.txt")).expect("a free name");
}

/// Two files whose names differ only in case are two files, where the disk tells them apart.
#[test]
fn a_rename_onto_a_file_in_another_case_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = |name: &str| dir.path().join(name);
    fs::write(at("a.txt"), "small").expect("a file");
    if at("A.txt").exists() {
        return; // This disk ignores case: there is no second file to lose.
    }
    fs::write(at("A.txt"), "large").expect("a file");
    move_to(&at("a.txt"), &at("A.txt")).expect_err("the name is in use");
    assert_eq!(fs::read_to_string(at("A.txt")).expect("kept"), "large");
}

/// Nothing is moved to the place of a host credential, also while it isn't there.
#[test]
fn a_rename_onto_an_absent_host_credential_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = dir.path().canonicalize().expect("a folder");
    crate::web::host_secrets::protect(&folder.join("host.token"));
    let refused = resolve_entry_path(&folder.join("host.token")).expect_err("refused");
    assert_eq!(refused.1, "FORBIDDEN");
    resolve_entry_path(&folder.join("other")).expect("its neighbour is free");
}

/// A name may still change only its case, also on a disk where both spellings are one file.
#[test]
fn a_name_can_change_its_case() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("readme.md"), "x").expect("a file");
    move_to(&dir.path().join("readme.md"), &dir.path().join("README.md")).expect("a rename");
    let names: Vec<_> = fs::read_dir(dir.path())
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(names, ["README.md"]);
}
