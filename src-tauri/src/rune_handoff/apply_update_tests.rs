//! The update start's decisions with a fake updater (the env request, the channel it checks,
//! which version the relaunch runs on success, failure and no update), and the pre-update
//! backup's copy, exclusions and retention.

use std::ffi::OsStr;
use std::fs;

use super::apply_update::{
    apply_update, apply_update_guarded, back_up, is_request, redact, relaunch_for, Applied,
    BackupInfo, Relaunch, ShellUpdate, Step, BACKUPS_DIR,
};
use super::install::Channel;
use super::UPDATER_PREFERENCES_FILE;

/// A scripted updater that records the steps it ran.
struct Fake {
    check: Result<Option<String>, String>,
    back_up: Result<(), String>,
    install: Result<(), String>,
    panic_on_install: bool,
    calls: Vec<String>,
}

impl Fake {
    fn offering(version: Option<&str>) -> Fake {
        Fake {
            check: Ok(version.map(str::to_owned)),
            back_up: Ok(()),
            install: Ok(()),
            panic_on_install: false,
            calls: Vec::new(),
        }
    }
}

impl ShellUpdate for Fake {
    fn check(&mut self, channel: Channel) -> Result<Option<String>, String> {
        self.calls.push(format!("check {channel:?}"));
        self.check.clone()
    }

    fn back_up(&mut self) -> Result<(), String> {
        self.calls.push("back_up".into());
        self.back_up.clone()
    }

    fn install(&mut self) -> Result<(), String> {
        self.calls.push("install".into());
        if self.panic_on_install {
            panic!("installer blew up");
        }
        self.install.clone()
    }
}

#[test]
fn only_an_env_value_of_1_asks_for_an_update_start() {
    assert!(is_request(Some(OsStr::new("1"))));
    assert!(!is_request(None));
    assert!(!is_request(Some(OsStr::new(""))));
    assert!(!is_request(Some(OsStr::new("0"))));
    assert!(!is_request(Some(OsStr::new("true"))));
}

#[test]
fn an_installed_update_relaunches_the_new_version_after_a_backup() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(Some("0.9.0"));

    let applied = apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(
        applied,
        Applied::Installed {
            from: "0.8.0".into(),
            to: "0.9.0".into()
        }
    );
    assert_eq!(fake.calls, ["check Stable", "back_up", "install"]);
    assert_eq!(relaunch_for(&applied), Relaunch::New("0.9.0".into()));
}

#[test]
fn a_failed_install_relaunches_the_old_version() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(Some("0.9.0"));
    fake.install = Err("signature mismatch".into());

    let applied = apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(
        applied,
        Applied::Failed {
            version: "0.8.0".into(),
            step: Step::Install
        }
    );
    assert_eq!(relaunch_for(&applied), Relaunch::Old("0.8.0".into()));
}

#[test]
fn a_failed_check_relaunches_the_old_version_without_backup_or_install() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(None);
    fake.check = Err("offline".into());

    let applied = apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(
        applied,
        Applied::Failed {
            version: "0.8.0".into(),
            step: Step::Check
        }
    );
    assert_eq!(fake.calls, ["check Stable"]);
    assert_eq!(relaunch_for(&applied), Relaunch::Old("0.8.0".into()));
}

#[test]
fn a_failed_backup_installs_nothing_and_relaunches_the_old_version() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(Some("0.9.0"));
    fake.back_up = Err("disk full".into());

    let applied = apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(
        applied,
        Applied::Failed {
            version: "0.8.0".into(),
            step: Step::Backup
        }
    );
    assert_eq!(fake.calls, ["check Stable", "back_up"]);
    assert_eq!(relaunch_for(&applied), Relaunch::Old("0.8.0".into()));
}

#[test]
fn no_update_relaunches_the_same_version_without_backup() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(None);

    let applied = apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(
        applied,
        Applied::UpToDate {
            version: "0.8.0".into()
        }
    );
    assert_eq!(fake.calls, ["check Stable"]);
    assert_eq!(relaunch_for(&applied), Relaunch::Same("0.8.0".into()));
}

#[test]
fn a_panicking_step_relaunches_the_old_version() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(Some("0.9.0"));
    fake.panic_on_install = true;

    let applied = apply_update_guarded(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(relaunch_for(&applied), Relaunch::Old("0.8.0".into()));
}

#[test]
fn the_check_uses_the_stored_channel() {
    let data = tempfile::tempdir().unwrap();
    fs::write(
        data.path().join(UPDATER_PREFERENCES_FILE),
        br#"{"updater.updateChannel":"nightly"}"#,
    )
    .unwrap();
    let mut fake = Fake::offering(None);

    apply_update(Some(data.path()), "0.8.0", &mut fake);

    assert_eq!(fake.calls, ["check Nightly"]);
}

#[test]
fn the_check_is_stable_with_no_setting_or_no_data_dir() {
    let data = tempfile::tempdir().unwrap();
    let mut fake = Fake::offering(None);
    apply_update(Some(data.path()), "0.8.0", &mut fake);
    apply_update(None, "0.8.0", &mut fake);

    assert_eq!(fake.calls, ["check Stable", "check Stable"]);
}

#[test]
fn errors_lose_their_urls_before_the_log() {
    assert_eq!(
        redact("error sending request for url (https://example.test/a.json): timed out"),
        "error sending request for url (<url> timed out"
    );
    assert_eq!(redact("no url here"), "no url here");
}

#[test]
fn the_backup_copies_data_but_not_downloads_locks_or_older_backups() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path();
    fs::write(dir.join("store.json"), b"{\"a\":1}").unwrap();
    fs::write(dir.join("store.json.lock"), b"").unwrap();
    fs::create_dir_all(dir.join("chats/one")).unwrap();
    fs::write(dir.join("chats/one/log.jsonl"), b"hello").unwrap();
    fs::create_dir_all(dir.join("rune/0.8.0")).unwrap();
    fs::write(dir.join("rune/0.8.0/troupe-rune"), b"binary").unwrap();
    fs::create_dir_all(dir.join("acp-registry-binaries/x")).unwrap();
    fs::write(dir.join("acp-registry-binaries/x/agent"), b"binary").unwrap();

    let target = back_up(dir, "1000", "0.8.0", "2026-12-12T10:00:00.000Z").unwrap();

    assert_eq!(target, dir.join(BACKUPS_DIR).join("1000"));
    assert_eq!(fs::read(target.join("store.json")).unwrap(), b"{\"a\":1}");
    assert_eq!(
        fs::read(target.join("chats/one/log.jsonl")).unwrap(),
        b"hello"
    );
    assert!(!target.join("store.json.lock").exists());
    assert!(!target.join("rune").exists());
    assert!(!target.join("acp-registry-binaries").exists());
    assert!(!target.join(BACKUPS_DIR).exists());
    let info: BackupInfo =
        serde_json::from_slice(&fs::read(target.join("backup-info.json")).unwrap()).unwrap();
    assert_eq!(
        info,
        BackupInfo {
            id: "1000".into(),
            timestamp: "2026-12-12T10:00:00.000Z".into(),
            version: "0.8.0".into(),
            size: 12,
            file_count: 2,
        }
    );
    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join("backup-info.json")).unwrap()).unwrap();
    assert_eq!(raw["fileCount"], 2);
}

#[test]
fn the_backup_keeps_the_three_newest() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path();
    fs::write(dir.join("store.json"), b"{}").unwrap();
    for (id, day) in [("1", "01"), ("2", "02"), ("3", "03"), ("4", "04")] {
        back_up(dir, id, "0.8.0", &format!("2026-12-{day}T00:00:00.000Z")).unwrap();
    }

    let mut left: Vec<String> = fs::read_dir(dir.join(BACKUPS_DIR))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["2", "3", "4"]);
}

#[test]
fn a_backup_name_already_taken_fails_and_keeps_that_folder() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path();
    fs::create_dir_all(dir.join(BACKUPS_DIR).join("7")).unwrap();
    fs::write(dir.join(BACKUPS_DIR).join("7/keep.txt"), b"x").unwrap();

    assert!(back_up(dir, "7", "0.8.0", "2026-12-12T00:00:00.000Z").is_err());
    assert!(dir.join(BACKUPS_DIR).join("7/keep.txt").is_file());
}

#[cfg(unix)]
#[test]
fn the_backup_skips_symlinks() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path();
    fs::write(dir.join("real.txt"), b"x").unwrap();
    std::os::unix::fs::symlink(dir.join("real.txt"), dir.join("link.txt")).unwrap();

    let target = back_up(dir, "1", "0.8.0", "2026-12-12T00:00:00.000Z").unwrap();

    assert!(target.join("real.txt").is_file());
    assert!(fs::symlink_metadata(target.join("link.txt")).is_err());
}

#[test]
fn the_log_lines_name_the_versions() {
    let installed = Applied::Installed {
        from: "0.8.0".into(),
        to: "0.9.0".into(),
    };
    assert_eq!(installed.describe(), "installed 0.9.0 over 0.8.0");
    let failed = Applied::Failed {
        version: "0.8.0".into(),
        step: Step::Backup,
    };
    assert_eq!(failed.describe(), "Backup failed; staying at 0.8.0");
    assert_eq!(
        relaunch_for(&failed).describe(),
        "relaunching at the old version 0.8.0"
    );
    assert_eq!(
        Relaunch::Same("0.8.0".into()).describe(),
        "relaunching at 0.8.0"
    );
}

#[test]
fn the_rune_start_carries_this_apps_version_for_the_update_check() {
    use super::{OsSpawner, CLASSIC_EXE_ENV, CLASSIC_VERSION_ENV};
    let spawner = OsSpawner {
        classic_exe: Some("/opt/Troupe/troupe".into()),
    };
    let command = spawner.command(std::path::Path::new("/data/rune/0.8.5/troupe-rune"));
    let envs: Vec<_> = command.get_envs().collect();
    assert!(envs.contains(&(
        OsStr::new("TROUPE_CLASSIC_VERSION"),
        Some(OsStr::new(env!("CARGO_PKG_VERSION")))
    )));
    assert!(envs.contains(&(
        OsStr::new("TROUPE_CLASSIC_EXE"),
        Some(OsStr::new("/opt/Troupe/troupe"))
    )));
    assert_eq!(CLASSIC_VERSION_ENV, "TROUPE_CLASSIC_VERSION");
    assert_eq!(CLASSIC_EXE_ENV, "TROUPE_CLASSIC_EXE");
}
