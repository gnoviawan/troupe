//! The desktop updater's pieces: the key matches the classic app's, the manifest source and
//! install mode, the newer-version check, a signature failure stages nothing, and the
//! standalone swap keeps `.old` files. Classic mode follows the shell's channel and feed.

use std::fs;
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use troupe_update::Asset;

use super::*;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../crates/troupe-update/fixtures");

fn fixture(name: &str) -> Vec<u8> {
    fs::read(PathBuf::from(FIXTURES).join(name)).unwrap()
}

fn test_key() -> minisign_verify::PublicKey {
    troupe_update::resolve_public_key(&String::from_utf8(fixture("test.key.pub")).unwrap()).unwrap()
}

fn good() -> (Vec<u8>, String, &'static str) {
    if cfg!(windows) {
        (fixture("good.zip"), String::from_utf8(fixture("good.zip.sig")).unwrap(), "zip")
    } else {
        (fixture("good.tar.gz"), String::from_utf8(fixture("good.tar.gz.sig")).unwrap(), "tar.gz")
    }
}

fn asset_for(version: &str, bytes: &[u8], signature: &str, ext: &str) -> Asset {
    let platform = troupe_update::platform_key().unwrap_or("linux-x64");
    Asset {
        file: format!("troupe-rune-{version}-{platform}.{ext}"),
        url: format!("https://github.com/gnoviawan/troupe/releases/download/nightly/troupe-rune-{version}-{platform}.{ext}"),
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size: bytes.len() as u64,
        signature: signature.to_owned(),
    }
}

#[test]
fn the_updater_key_is_the_classic_apps_key() {
    let conf = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../src-tauri/tauri.conf.json")).unwrap();
    let conf: serde_json::Value = serde_json::from_str(&conf).unwrap();
    assert_eq!(conf["plugins"]["updater"]["pubkey"].as_str(), Some(UPDATER_PUBKEY));
    troupe_update::resolve_public_key(UPDATER_PUBKEY).unwrap();
}

#[test]
fn the_source_is_the_channel_unless_overridden() {
    let url = model::updater::NIGHTLY_MANIFEST;
    assert_eq!(Source::pick(url, |_| None), Source::Release(url.to_owned()));
    assert_eq!(Source::pick(url, |_| Some("https://example.test/m.json".into())), Source::Url("https://example.test/m.json".into()));
    assert_eq!(Source::pick(url, |_| Some("file:///tmp/m.json".into())), Source::File("/tmp/m.json".into()));
}

#[test]
fn the_classic_app_puts_installs_beside_its_own() {
    // Absolute on every OS (`/opt/troupe` is not absolute on Windows).
    let base = std::env::temp_dir();
    let data = base.join("data");
    let classic_exe = base.join("troupe-classic");
    let exe = base.join("troupe-rune");
    let given = classic_exe.to_string_lossy().into_owned();
    let classic = crate::switch_back::classic_exe(|name| (name == crate::switch_back::CLASSIC_EXE_ENV).then(|| given.clone())).unwrap();
    assert_eq!(
        mode_for(&data, Some(classic.clone()), Some(exe.clone())),
        Some(Mode::Classic { root: data.join("rune"), classic })
    );
    assert_eq!(mode_for(&data, None, Some(exe.clone())), Some(Mode::Standalone { exe }));
}

#[test]
fn only_a_newer_version_is_offered() {
    let (bytes, sig, ext) = good();
    let platform = troupe_update::platform_key().unwrap_or("linux-x64");
    let asset = asset_for("0.6.130", &bytes, &sig, ext);
    let manifest: troupe_update::Manifest = serde_json::from_value(serde_json::json!({
        "schema": 1, "version": "0.6.130",
        "platforms": { platform: { "file": asset.file, "url": asset.url, "sha256": asset.sha256, "size": asset.size, "signature": asset.signature } },
    }))
    .unwrap();
    assert!(compare(&manifest, platform, "0.6.121").unwrap().is_some());
    assert!(compare(&manifest, platform, "0.6.130").unwrap().is_none());
    assert!(compare(&manifest, platform, "0.7.0").unwrap().is_none());
    assert!(compare(&manifest, "plan9-x64", "0.6.121").is_err());
}

#[test]
fn errors_name_no_url_or_path() {
    assert_eq!(redact("cannot read https://github.com/x/y.tar.gz from /home/alice/app"), "cannot read … from …");
    assert_eq!(redact("the download returned HTTP 404"), "the download returned HTTP 404");
}

#[test]
fn a_bad_signature_stages_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    let (bytes, _, ext) = good();
    let wrong = String::from_utf8(fixture(if cfg!(windows) { "good.tar.gz.sig" } else { "good.zip.sig" })).unwrap();
    let asset = asset_for("9.9.1", &bytes, &wrong, ext);
    assert!(stage(&exe, "9.9.1", &asset, &bytes, &test_key()).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let mut tampered = bytes.clone();
    tampered[10] ^= 0xff;
    let asset = asset_for("9.9.1", &bytes, &good().1, ext);
    assert!(stage(&exe, "9.9.1", &asset, &tampered, &test_key()).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_downloaded_archive_stages_from_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    let (bytes, sig, ext) = good();
    let asset = asset_for("9.9.1", &bytes, &sig, ext);
    let archive = dir.path().join("download.part");
    fs::write(&archive, &bytes).unwrap();
    let staging = stage_file(&exe, "9.9.1", &asset, &archive, &test_key()).unwrap();
    assert!(staging.join(troupe_update::rune_exe_name()).is_file());
    assert!(staging.join(".troupe-rune-update").is_file());
    assert!(archive.is_file(), "the caller removes its own download");
}

#[test]
fn a_standalone_install_swaps_files_and_keeps_old_ones() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    fs::write(&exe, b"old rune").unwrap();
    let (bytes, sig, ext) = good();
    let asset = asset_for("9.9.1", &bytes, &sig, ext);
    let staging = stage(&exe, "9.9.1", &asset, &bytes, &test_key()).unwrap();
    assert!(staging.join(troupe_update::rune_exe_name()).is_file());
    swap_in(&exe, &staging).unwrap();
    assert!(!staging.exists());
    assert_ne!(fs::read(&exe).unwrap(), b"old rune");
    let old = PathBuf::from(format!("{}.old", exe.display()));
    assert_eq!(fs::read(&old).unwrap(), b"old rune");
    remove_leftovers(&exe);
    assert!(!old.exists());
    assert!(exe.is_file());
}

/// A staging folder with `VERSION` and `troupe-rune`, where `troupe-rune` cannot be written
/// (its `.new` is a folder), so the swap fails after `VERSION` went in.
fn failing_swap(dir: &std::path::Path) -> (PathBuf, PathBuf) {
    let exe = dir.join("troupe-rune");
    fs::write(&exe, b"old rune").unwrap();
    fs::create_dir(dir.join("troupe-rune.new")).unwrap();
    let staging = dir.join(".update-9.9.1");
    fs::create_dir(&staging).unwrap();
    fs::write(staging.join("VERSION"), b"9.9.1").unwrap();
    fs::write(staging.join("troupe-rune"), b"new rune").unwrap();
    (exe, staging)
}

#[test]
fn a_failed_swap_deletes_a_file_the_update_added() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, staging) = failing_swap(dir.path());
    let message = format!("{:#}", swap_in(&exe, &staging).unwrap_err());
    assert!(message.starts_with("cannot replace troupe-rune: cannot write the new troupe-rune: "), "{message}");
    assert!(!dir.path().join("VERSION").exists());
    assert!(!dir.path().join("VERSION.old").exists());
    assert_eq!(fs::read(&exe).unwrap(), b"old rune");
}

#[test]
fn a_failed_swap_puts_a_replaced_file_back() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, staging) = failing_swap(dir.path());
    fs::write(dir.path().join("VERSION"), b"0.6.121").unwrap();
    assert!(swap_in(&exe, &staging).is_err());
    assert_eq!(fs::read(dir.path().join("VERSION")).unwrap(), b"0.6.121");
    assert!(!dir.path().join("VERSION.old").exists());
    assert_eq!(fs::read(&exe).unwrap(), b"old rune");
}

#[test]
fn cleanup_removes_only_what_the_updater_left() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    fs::write(&exe, b"rune").unwrap();
    let rune_old = dir.path().join(format!("{}.old", troupe_update::rune_exe_name()));
    fs::write(&rune_old, b"old rune").unwrap();
    fs::write(dir.path().join("troupe-rune-notes.old"), b"mine").unwrap();
    fs::create_dir(dir.path().join(".update-notes")).unwrap();
    fs::write(dir.path().join(".update-notes/todo.txt"), b"mine").unwrap();
    // Named like a download but without the updater's marker.
    fs::create_dir(dir.path().join(".update-1.2.3")).unwrap();
    fs::write(dir.path().join(".update-1.2.3/todo.txt"), b"mine").unwrap();
    // A real download.
    let (bytes, sig, ext) = good();
    let staging = stage(&exe, "9.9.1", &asset_for("9.9.1", &bytes, &sig, ext), &bytes, &test_key()).unwrap();
    assert!(staging.join(".troupe-rune-update").is_file());

    remove_leftovers(&exe);
    assert!(!rune_old.exists());
    assert!(!staging.exists());
    assert_eq!(fs::read(dir.path().join("troupe-rune-notes.old")).unwrap(), b"mine");
    assert_eq!(fs::read(dir.path().join(".update-notes/todo.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(dir.path().join(".update-1.2.3/todo.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(&exe).unwrap(), b"rune");
}

#[test]
fn a_download_never_clears_a_folder_it_did_not_make() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    fs::create_dir(dir.path().join(".update-9.9.1")).unwrap();
    fs::write(dir.path().join(".update-9.9.1/todo.txt"), b"mine").unwrap();
    let (bytes, sig, ext) = good();
    let message = format!("{:#}", stage(&exe, "9.9.1", &asset_for("9.9.1", &bytes, &sig, ext), &bytes, &test_key()).unwrap_err());
    assert_eq!(message, "a folder not made by the updater is in the way of the download");
    assert_eq!(fs::read(dir.path().join(".update-9.9.1/todo.txt")).unwrap(), b"mine");
}

#[test]
fn the_marker_is_not_swapped_in() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(troupe_update::rune_exe_name());
    fs::write(&exe, b"old rune").unwrap();
    let (bytes, sig, ext) = good();
    let staging = stage(&exe, "9.9.1", &asset_for("9.9.1", &bytes, &sig, ext), &bytes, &test_key()).unwrap();
    swap_in(&exe, &staging).unwrap();
    assert!(!dir.path().join(".troupe-rune-update").exists());
}

#[test]
fn the_repeat_check_waits_between_twelve_and_fourteen_hours() {
    let twelve = std::time::Duration::from_secs(12 * 60 * 60);
    let two_hours_ms = 2 * 60 * 60 * 1000;
    assert_eq!(periodic_delay(0), twelve);
    assert_eq!(periodic_delay(two_hours_ms), twelve, "the stagger wraps, so 14 hours is not included");
    assert_eq!(periodic_delay(two_hours_ms - 1), twelve + std::time::Duration::from_millis(two_hours_ms - 1));
    let top = periodic_delay(u64::MAX);
    assert!(top >= twelve && top < twelve + std::time::Duration::from_secs(2 * 60 * 60));
}

fn with_updater(f: impl FnOnce()) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f();
}

fn fake_install(root: &std::path::Path, version: &str) {
    let dir = root.join(version);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(troupe_update::rune_exe_name()), b"rune").unwrap();
    fs::write(dir.join(troupe_update::INSTALLED_MARKER), version).unwrap();
}

#[test]
fn abandon_forgets_a_ready_install_and_invalidates_an_in_flight_check() {
    with_updater(|| {
        let started = epoch();
        *lock(&READY) = Some(Ready::Standalone { staging: PathBuf::from("/tmp/troupe-rune-update-test") });
        abandon();
        assert!(lock(&READY).is_none());
        assert!(!still_current(started), "a check that started before the channel change is dropped");
        assert!(!PathBuf::from("/tmp/troupe-rune-update-test").exists());
    });
}

#[test]
fn abandon_removes_the_classic_install_this_download_unpacked() {
    with_updater(|| {
        let root = tempfile::tempdir().unwrap();
        fake_install(root.path(), "9.9.1");
        fake_install(root.path(), "1.0.0");
        *lock(&READY) = Some(Ready::Classic { root: root.path().to_path_buf(), version: "9.9.1".to_owned(), remove: true });
        abandon();
        assert!(!root.path().join("9.9.1").exists(), "the dropped install is removed");
        assert!(troupe_update::is_installed(root.path(), "1.0.0"), "an older install stays");
    });
}

#[test]
fn abandon_leaves_an_install_that_was_already_there() {
    with_updater(|| {
        let root = tempfile::tempdir().unwrap();
        fake_install(root.path(), "9.9.1");
        *lock(&READY) = Some(Ready::Classic { root: root.path().to_path_buf(), version: "9.9.1".to_owned(), remove: false });
        abandon();
        assert!(troupe_update::is_installed(root.path(), "9.9.1"));
    });
}

#[test]
fn abandon_removes_a_standalone_staging_folder_and_leaves_a_users_folder() {
    with_updater(|| {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join(".update-9.9.1");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join(".troupe-rune-update"), b"").unwrap();
        let users = dir.path().join(".update-1.2.3");
        fs::create_dir(&users).unwrap();
        fs::write(users.join("todo.txt"), b"mine").unwrap();
        *lock(&READY) = Some(Ready::Standalone { staging: staging.clone() });
        abandon();
        assert!(!staging.exists());
        assert_eq!(fs::read(users.join("todo.txt")).unwrap(), b"mine");
    });
}

fn found(version: &str) -> Found {
    Found {
        version: version.to_owned(),
        asset: Some(Asset {
            file: format!("{version}.tar.gz"),
            url: "https://example.invalid/archive".to_owned(),
            sha256: "ab".to_owned(),
            size: 1,
            signature: String::new(),
        }),
        source: Source::Release("https://example.invalid/manifest".to_owned()),
    }
}

#[test]
fn a_failed_download_keeps_its_build_while_the_channel_is_current() {
    with_updater(|| {
        let started = epoch();
        *lock(&FOUND) = None;
        restore_found(started, found("9.9.1"));
        assert_eq!(lock(&FOUND).as_ref().map(|f| f.version.as_str()), Some("9.9.1"));
    });
}

#[test]
fn a_failed_download_from_the_old_channel_does_not_replace_the_new_build() {
    with_updater(|| {
        let started = epoch();
        abandon();
        *lock(&FOUND) = Some(found("9.9.2"));
        restore_found(started, found("9.9.1"));
        assert_eq!(lock(&FOUND).as_ref().map(|f| f.version.as_str()), Some("9.9.2"));
    });
}

#[test]
fn a_download_that_lands_after_the_channel_change_is_removed() {
    with_updater(|| {
        let root = tempfile::tempdir().unwrap();
        fake_install(root.path(), "9.9.1");
        let started = epoch();
        abandon();
        let ready = Ready::Classic { root: root.path().to_path_buf(), version: "9.9.1".to_owned(), remove: true };
        assert!(!keep_ready(started, ready));
        assert!(!root.path().join("9.9.1").exists());
        assert!(lock(&READY).is_none());
    });
}

#[test]
fn classic_mode_offers_the_version_in_the_shells_feed() {
    let feed = br#"{"version":"v0.8.1","notes":"","platforms":{"linux-x86_64":{"url":"x","signature":"y"}}}"#;
    assert_eq!(shell_offer(feed, "0.8.0").unwrap(), Some("0.8.1".to_owned()));
    assert_eq!(shell_offer(feed, "0.8.1").unwrap(), None);
    assert_eq!(shell_offer(feed, "0.8.5").unwrap(), None);
    assert_eq!(shell_offer(br#"{"version":"0.8.7"}"#, "0.8.6").unwrap(), Some("0.8.7".to_owned()));
    assert_eq!(shell_offer(b"<html>", "0.8.0").unwrap_err().to_string(), "the update feed is not a manifest");
    assert_eq!(shell_offer(br#"{"version":"latest"}"#, "0.8.0").unwrap_err().to_string(), "the update feed names no version");
}

#[test]
fn classic_mode_downloads_the_rune_archive_of_the_shells_version() {
    assert_eq!(
        rune_source(Channel::Stable, "0.8.1", |_| None),
        Source::Release("https://github.com/gnoviawan/troupe/releases/download/v0.8.1/rune-stable.json".to_owned())
    );
    assert_eq!(
        rune_source(Channel::Nightly, "0.8.12", |_| None),
        Source::Release("https://github.com/gnoviawan/troupe/releases/download/nightly/rune-nightly.json".to_owned())
    );
    assert_eq!(
        rune_source(Channel::Stable, "0.8.1", |name| (name == "TROUPE_RUNE_MANIFEST_URL").then(|| "file:///tmp/rune-stable.json".to_owned())),
        Source::File("/tmp/rune-stable.json".into())
    );
    // The shell's feed has its own override.
    assert_eq!(
        Source::pick_with(SHELL_MANIFEST_ENV, "https://example.test/latest.json", |name| (name == "TROUPE_SHELL_MANIFEST_URL").then(|| "/tmp/latest.json".to_owned())),
        Source::File("/tmp/latest.json".into())
    );
}

#[test]
fn a_rune_manifest_of_another_version_has_no_archive_for_the_shells() {
    let (bytes, sig, ext) = good();
    let platform = troupe_update::platform_key().unwrap_or("linux-x64");
    let asset = asset_for("0.8.2", &bytes, &sig, ext);
    let manifest: troupe_update::Manifest = serde_json::from_value(serde_json::json!({
        "schema": 1, "version": "0.8.2",
        "platforms": { platform: { "file": asset.file, "url": asset.url, "sha256": asset.sha256, "size": asset.size, "signature": asset.signature } },
    }))
    .unwrap();
    assert_eq!(asset_for_version(&manifest, platform, "0.8.2").unwrap().file, format!("troupe-rune-0.8.2-{platform}.{ext}"));
    assert_eq!(asset_for_version(&manifest, platform, "0.8.1").unwrap_err().to_string(), "the Rune build of version 0.8.1 is not published yet");
}

#[test]
fn the_shells_channel_is_read_and_written_in_its_preferences() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_shell_channel(dir.path()), Channel::Stable, "no file is stable");
    let prefs = dir.path().join("updater-preferences.json");
    fs::write(&prefs, r#"{"updater.updateChannel":"nightly","updater.autoCheck":false}"#).unwrap();
    assert_eq!(read_shell_channel(dir.path()), Channel::Nightly);
    write_shell_channel(dir.path(), Channel::Stable).unwrap();
    assert_eq!(read_shell_channel(dir.path()), Channel::Stable);
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
    assert_eq!(kept, serde_json::json!({ "updater.updateChannel": "stable", "updater.autoCheck": false }));
    assert!(write_shell_channel(dir.path(), Channel::Off).is_err());
    assert_eq!(read_shell_channel(dir.path()), Channel::Stable);
    fs::write(&prefs, "not json").unwrap();
    assert_eq!(read_shell_channel(dir.path()), Channel::Stable);
}

#[test]
fn install_and_restart_asks_the_classic_app_to_apply_its_update() {
    use std::ffi::OsStr;
    let pending = Pending { exe: "/opt/Troupe/troupe".into(), stale: vec![] };
    let command = crate::switch_back::launch_command(&pending, &[(APPLY_UPDATE_ENV, "1")]);
    let envs: Vec<_> = command.get_envs().collect();
    // The variable `src-tauri/src/rune_handoff/apply_update.rs` reads.
    assert!(envs.contains(&(OsStr::new("TROUPE_APPLY_UPDATE"), Some(OsStr::new("1")))));
    assert!(envs.contains(&(OsStr::new("TROUPE_RUNE_HANDOFF_WAIT"), Some(OsStr::new("1")))));
    assert!(envs.contains(&(OsStr::new("TROUPE_CLASSIC_EXE"), None)));
    assert!(envs.contains(&(OsStr::new("TROUPE_CLASSIC_VERSION"), None)));
    assert_eq!(command.get_program(), OsStr::new("/opt/Troupe/troupe"));
    // A plain switch back asks for no update.
    let plain = crate::switch_back::launch_command(&pending, &[]);
    assert!(!plain.get_envs().any(|(name, _)| name == OsStr::new("TROUPE_APPLY_UPDATE")));
}

#[test]
fn classic_mode_compares_the_feed_against_the_shells_version() {
    let shell = |v: &'static str| move |name: &str| (name == "TROUPE_CLASSIC_VERSION").then(|| v.to_owned());
    let feed = |v: &str| format!(r#"{{"version":"{v}"}}"#).into_bytes();
    // Rune 0.8.3 started by a 0.8.5 shell: the shell is up to date on a 0.8.5 feed.
    let current = shell_version(shell("0.8.5"), "0.8.3");
    assert_eq!(current, "0.8.5");
    assert_eq!(shell_offer(&feed("0.8.5"), &current).unwrap(), None);
    assert_eq!(shell_offer(&feed("0.8.6"), &current).unwrap(), Some("0.8.6".to_owned()));
    // Rune 0.8.6 (a background fetch) started by a 0.8.5 shell still offers the shell 0.8.6.
    assert_eq!(shell_offer(&feed("0.8.6"), &shell_version(shell("v0.8.5"), "0.8.6")).unwrap(), Some("0.8.6".to_owned()));
    // An older shell sets nothing: Rune's own version.
    assert_eq!(shell_version(|_| None, "0.8.3"), "0.8.3");
    assert_eq!(shell_offer(&feed("0.8.5"), &shell_version(|_| None, "0.8.3")).unwrap(), Some("0.8.5".to_owned()));
    // A value that is not a version: Rune's own.
    assert_eq!(shell_version(shell("latest"), "0.8.3"), "0.8.3");
}

#[cfg(unix)]
#[test]
fn an_aur_install_of_the_classic_app_is_package_managed() {
    use crate::switch_back::Classic;
    let db = tempfile::tempdir().unwrap();
    let package = db.path().join("termul-manager-0.8.0-1");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("files"), "%FILES%\nusr/\nusr/bin/\nusr/bin/troupe\n").unwrap();
    let other = db.path().join("zlib-1.3-1");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("files"), "%FILES%\nusr/bin/other\n").unwrap();
    let classic = |exe: &str, image: Option<&str>| Classic { exe: exe.into(), image: image.map(PathBuf::from), in_mount: false, stale: vec![] };
    assert!(package_managed(&classic("/usr/bin/troupe", None), db.path()));
    assert!(!package_managed(&classic("/usr/bin/other", None), db.path()), "owned by a package that is not Troupe");
    assert!(!package_managed(&classic("/opt/Troupe/troupe", None), db.path()));
    assert!(!package_managed(&classic("/usr/bin/troupe", Some("/home/u/Troupe.AppImage")), db.path()), "an AppImage updates itself");
    assert!(!package_managed(&classic("/usr/bin/troupe", None), &db.path().join("missing")), "not Arch");
}
