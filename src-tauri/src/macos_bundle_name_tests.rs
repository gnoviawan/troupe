use std::path::{Path, PathBuf};

use crate::macos_bundle_name::{
    bundle_root, clear_marker, message, plan, read_marker, record_in, renamed_from, write_marker,
    Outcome, Plan,
};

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
        "/Applications/Troupe/Contents/MacOS/troupe",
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
fn marker_stays_until_cleared() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data_dir = dir.path().join("com.termul-manager.app");
    assert_eq!(read_marker(&data_dir), None);

    write_marker(&data_dir, Path::new("/Applications/Termul Manager.app"));
    let expected = Some(PathBuf::from("/Applications/Termul Manager.app"));
    assert_eq!(read_marker(&data_dir), expected);
    assert_eq!(read_marker(&data_dir), expected, "reading keeps the marker");

    clear_marker(&data_dir);
    assert_eq!(read_marker(&data_dir), None);
}

#[test]
fn marker_counts_only_for_the_bundle_it_renamed() {
    let renamed_exe = Path::new("/Applications/Troupe.app/Contents/MacOS/troupe");
    let marker = Path::new("/Applications/Termul Manager.app");
    assert_eq!(
        renamed_from(renamed_exe, Some(marker)),
        Some(marker.to_path_buf())
    );
    assert_eq!(renamed_from(renamed_exe, None), None);

    // Another installation's marker, same identifier, another folder.
    let other = Path::new("/Users/me/Applications/Termul Manager.app");
    assert_eq!(renamed_from(renamed_exe, Some(other)), None);
    // A legacy bundle elsewhere still gets planned, whatever the marker says.
    let other_legacy_exe =
        Path::new("/Users/me/Applications/Termul Manager.app/Contents/MacOS/troupe");
    assert_eq!(renamed_from(other_legacy_exe, Some(marker)), None);
    assert_eq!(
        plan(other_legacy_exe, nothing_exists),
        Plan::Rename {
            from: PathBuf::from("/Users/me/Applications/Termul Manager.app"),
            to: PathBuf::from("/Users/me/Applications/Troupe.app"),
        }
    );
}

#[test]
fn only_a_relaunch_or_a_stranded_bundle_ends_startup() {
    assert!(Outcome::Relaunched.ends_startup());
    assert!(Outcome::Stranded("x".into()).ends_startup());
    assert!(!Outcome::Unchanged.ends_startup());
    assert!(!Outcome::Failed("x".into()).ends_startup());
    assert!(!Outcome::Skipped("x".into()).ends_startup());
    assert!(!Outcome::Renamed { from: "x".into() }.ends_startup());
}

#[test]
fn every_recorded_outcome_has_a_line() {
    assert_eq!(message(&Outcome::Unchanged), None);
    assert_eq!(message(&Outcome::Relaunched), None);
    let renamed = message(&Outcome::Renamed {
        from: "/Applications/Termul Manager.app".into(),
    });
    assert_eq!(
        renamed,
        Some((
            false,
            "[bundle] renamed /Applications/Termul Manager.app to Troupe.app and restarted from it"
                .to_owned()
        ))
    );
    assert!(matches!(
        message(&Outcome::Failed("x".into())),
        Some((true, _))
    ));
    assert!(matches!(
        message(&Outcome::Stranded("x".into())),
        Some((true, _))
    ));
    assert!(matches!(
        message(&Outcome::Skipped("x".into())),
        Some((false, _))
    ));
}

#[test]
fn recording_a_rename_drops_the_marker_only_after_the_line_is_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data_dir = dir.path().join("com.termul-manager.app");
    let from = Path::new("/Applications/Termul Manager.app");
    let renamed = Outcome::Renamed {
        from: from.display().to_string(),
    };

    // The handoff log folder cannot be created: a file sits at its path.
    write_marker(&data_dir, from);
    let rune_dir = crate::rune_handoff::rune_root(&data_dir);
    std::fs::write(&rune_dir, "not a folder").expect("block the log folder");
    record_in(&renamed, &data_dir);
    assert_eq!(
        read_marker(&data_dir).as_deref(),
        Some(from),
        "a failed write keeps the marker for the next start"
    );

    // Once the log can be written, the line lands and the marker goes.
    std::fs::remove_file(&rune_dir).expect("unblock the log folder");
    record_in(&renamed, &data_dir);
    assert_eq!(read_marker(&data_dir), None);
    let log = std::fs::read_to_string(rune_dir.join("handoff.log")).expect("handoff log");
    assert!(
        log.contains("[bundle] renamed /Applications/Termul Manager.app to Troupe.app"),
        "{log}"
    );
}
