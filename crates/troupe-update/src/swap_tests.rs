//! `replace_file` / `rollback`: a replaced file comes back, a created file goes away, and
//! failures name the file but never its folder.

use std::fs;

use crate::swap::{replace_file, rollback, Swapped};

#[test]
fn replacing_keeps_the_old_file_and_rollback_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("VERSION");
    fs::write(&path, b"0.6.121").unwrap();
    let swapped = replace_file(&path, b"0.6.130").unwrap();
    let backup = dir.path().join("VERSION.old");
    assert_eq!(swapped, Swapped::Replaced { backup: backup.clone() });
    assert_eq!(fs::read(&path).unwrap(), b"0.6.130");
    assert_eq!(fs::read(&backup).unwrap(), b"0.6.121");
    assert!(!dir.path().join("VERSION.new").exists());

    rollback(&path, &swapped).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"0.6.121");
    assert!(!backup.exists());
}

#[test]
fn a_file_the_update_created_is_deleted_on_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("VERSION");
    let swapped = replace_file(&path, b"0.6.130").unwrap();
    assert_eq!(swapped, Swapped::Created);
    assert_eq!(fs::read(&path).unwrap(), b"0.6.130");
    assert!(!dir.path().join("VERSION.old").exists());

    rollback(&path, &swapped).unwrap();
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    // Already gone counts as rolled back.
    rollback(&path, &swapped).unwrap();
}

#[test]
fn rollback_failures_are_returned_without_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_string_lossy().into_owned();

    // The backup vanished: nothing to put back.
    let path = dir.path().join("troupe-rune");
    fs::write(&path, b"new").unwrap();
    let gone = Swapped::Replaced { backup: dir.path().join("troupe-rune.old") };
    let message = format!("{:#}", rollback(&path, &gone).unwrap_err());
    assert_eq!(message, "the previous troupe-rune is gone");
    assert_eq!(fs::read(&path).unwrap(), b"new");

    // The new file cannot be removed (a folder stands there): the backup is left alone.
    let blocked = dir.path().join("troupe-server");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("inner"), b"x").unwrap();
    let backup = dir.path().join("troupe-server.old");
    fs::write(&backup, b"old server").unwrap();
    let message = format!("{:#}", rollback(&blocked, &Swapped::Replaced { backup: backup.clone() }).unwrap_err());
    assert!(message.starts_with("cannot remove the new troupe-server: "), "{message}");
    assert!(!message.contains(&folder), "{message}");
    assert_eq!(fs::read(&backup).unwrap(), b"old server");
}

#[test]
fn a_failed_write_leaves_the_file_and_names_only_it() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_string_lossy().into_owned();
    let path = dir.path().join("troupe-rune");
    fs::write(&path, b"old rune").unwrap();
    // `.new` is a folder, so the new bytes cannot be written.
    fs::create_dir(dir.path().join("troupe-rune.new")).unwrap();
    let message = format!("{:#}", replace_file(&path, b"new rune").unwrap_err());
    assert!(message.starts_with("cannot write the new troupe-rune: "), "{message}");
    assert!(!message.contains(&folder), "{message}");
    assert_eq!(fs::read(&path).unwrap(), b"old rune");
    assert!(!dir.path().join("troupe-rune.old").exists());
}

#[test]
fn the_classic_server_keeps_its_critical_prefix() {
    // `atomic_swap` is the classic server's self-update path, moved verbatim; its stderr line
    // keeps the original prefix operators grep for.
    let source = include_str!("swap.rs");
    assert!(source.contains("\"troupe-server self-update: CRITICAL — promote {} -> {} failed ({e}) \\"));
}

#[cfg(unix)]
fn refuse_mode(_: &std::path::Path, _: Option<u32>) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "mode refused"))
}

#[cfg(unix)]
#[test]
fn a_failed_mode_change_puts_the_replaced_file_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("troupe-rune");
    fs::write(&path, b"old rune").unwrap();
    let message = format!("{:#}", crate::swap::replace_file_with(&path, b"new rune", refuse_mode).unwrap_err());
    assert_eq!(message, "cannot make troupe-rune executable: mode refused");
    assert_eq!(fs::read(&path).unwrap(), b"old rune");
    assert!(!dir.path().join("troupe-rune.old").exists());
    assert!(!dir.path().join("troupe-rune.new").exists());
}

#[cfg(unix)]
#[test]
fn a_failed_mode_change_deletes_a_created_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("troupe-server");
    let message = format!("{:#}", crate::swap::replace_file_with(&path, b"new server", refuse_mode).unwrap_err());
    assert_eq!(message, "cannot make troupe-server executable: mode refused");
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
