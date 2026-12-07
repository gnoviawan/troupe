use std::path::{Path, PathBuf};

use crate::macos_bundle_name::{bundle_root, plan, take_marker, write_marker, Plan};

const LEGACY_EXE: &str = "/Applications/Termul Manager.app/Contents/MacOS/troupe";

fn nothing_exists(_: &Path) -> bool {
    false
}

#[test]
fn bundle_root_finds_the_app_bundle() {
    assert_eq!(
        bundle_root(Path::new(LEGACY_EXE)),
        Some(Path::new("/Applications/Termul Manager.app"))
    );
    assert_eq!(
        bundle_root(Path::new("/Users/me/Apps/Troupe.app/Contents/MacOS/troupe")),
        Some(Path::new("/Users/me/Apps/Troupe.app"))
    );
}

#[test]
fn bundle_root_ignores_binaries_outside_a_bundle() {
    for exe in [
        "/home/me/troupe/src-tauri/target/debug/troupe",
        "/Applications/Termul Manager.app/Contents/Resources/troupe",
        "/Applications/Termul Manager/Contents/MacOS/troupe",
        "troupe",
    ] {
        assert_eq!(bundle_root(Path::new(exe)), None, "{exe}");
    }
}

#[test]
fn legacy_bundle_is_renamed_next_to_itself() {
    assert_eq!(
        plan(Path::new(LEGACY_EXE), nothing_exists),
        Plan::Rename {
            from: PathBuf::from("/Applications/Termul Manager.app"),
            to: PathBuf::from("/Applications/Troupe.app"),
        }
    );
    assert_eq!(
        plan(
            Path::new("/Users/me/Applications/Termul Manager.app/Contents/MacOS/termul-manager"),
            nothing_exists
        ),
        Plan::Rename {
            from: PathBuf::from("/Users/me/Applications/Termul Manager.app"),
            to: PathBuf::from("/Users/me/Applications/Troupe.app"),
        }
    );
}

#[test]
fn current_name_and_dev_builds_are_kept() {
    assert_eq!(
        plan(
            Path::new("/Applications/Troupe.app/Contents/MacOS/troupe"),
            nothing_exists
        ),
        Plan::Keep
    );
    assert_eq!(
        plan(
            Path::new("/Users/me/troupe/src-tauri/target/release/troupe"),
            nothing_exists
        ),
        Plan::Keep
    );
}

#[test]
fn an_existing_troupe_app_is_never_overwritten() {
    let exists = |path: &Path| path == Path::new("/Applications/Troupe.app");
    assert_eq!(
        plan(Path::new(LEGACY_EXE), exists),
        Plan::TargetTaken(PathBuf::from("/Applications/Troupe.app"))
    );
}

#[test]
fn translocated_copies_are_left_alone() {
    let exe = "/private/var/folders/xy/T/AppTranslocation/1A2B/d/Termul Manager.app/Contents/MacOS/troupe";
    assert_eq!(plan(Path::new(exe), nothing_exists), Plan::Translocated);
}

#[test]
fn marker_is_read_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data_dir = dir.path().join("com.termul-manager.app");
    assert_eq!(take_marker(&data_dir), None);

    write_marker(&data_dir, Path::new("/Applications/Termul Manager.app"));
    assert_eq!(
        take_marker(&data_dir).as_deref(),
        Some("/Applications/Termul Manager.app")
    );
    assert_eq!(take_marker(&data_dir), None);
}
