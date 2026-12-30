//! The handoff's cases (a bad signature keeps the old install, two fast exits mark the version
//! failed, a repeated install is a no-op, a missing install opens classic to fetch it), the
//! `effective()` resolver's rules, plus the unpacker's refusals and the choice file's round
//! trip.
//!
//! The fixtures are signed with a throwaway key (`fixtures/test.key.pub`); its secret key is
//! not kept. `good.tar.gz` holds Unix names and `good.zip` Windows names, so each OS installs
//! the one its unpacker accepts.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::choice_tests::{nightly, shell};
use super::install::{self, Asset, Installed};
use super::*;

pub(super) const TEST_PUBKEY: &str = include_str!("fixtures/test.key.pub");

pub(super) fn archive() -> (&'static [u8], &'static str, &'static str) {
    if cfg!(windows) {
        (
            include_bytes!("fixtures/good.zip"),
            include_str!("fixtures/good.zip.sig"),
            "zip",
        )
    } else {
        (
            include_bytes!("fixtures/good.tar.gz"),
            include_str!("fixtures/good.tar.gz.sig"),
            "tar.gz",
        )
    }
}

pub(super) fn asset_for(version: &str, bytes: &[u8], signature: &str, ext: &str) -> Asset {
    let platform = install::platform_key().unwrap_or("linux-x64");
    Asset {
        file: format!("troupe-rune-{version}-{platform}.{ext}"),
        url: format!("https://github.com/gnoviawan/troupe/releases/download/nightly/troupe-rune-{version}-{platform}.{ext}"),
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size: bytes.len() as u64,
        signature: signature.to_owned(),
    }
}

pub(super) fn key() -> minisign_verify::PublicKey {
    crate::server_update::resolve_public_key(TEST_PUBKEY).expect("test key")
}

pub(super) fn install_good(root: &Path, version: &str) -> anyhow::Result<Installed> {
    let (bytes, sig, ext) = archive();
    install::install(
        root,
        version,
        &asset_for(version, bytes, sig, ext),
        bytes,
        &key(),
    )
}

#[test]
fn verifies_and_installs_a_signed_archive() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rune");
    assert_eq!(install_good(&root, "9.9.1").unwrap(), Installed::New);
    assert!(install::is_installed(&root, "9.9.1"));
    assert!(root.join("9.9.1").join(install::rune_exe_name()).is_file());
    assert_eq!(install::installed_versions(&root), vec!["9.9.1".to_owned()]);
    // No staging folder is left behind.
    let names: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(names.len(), 1);
}

#[test]
fn a_bad_signature_keeps_the_old_install() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rune");
    install_good(&root, "9.9.1").unwrap();

    let (bytes, _, ext) = archive();
    // A real minisign signature over other bytes (the other fixture).
    let wrong_sig = if cfg!(windows) {
        include_str!("fixtures/good.tar.gz.sig")
    } else {
        include_str!("fixtures/good.zip.sig")
    };
    let asset = asset_for("9.9.2", bytes, wrong_sig, ext);
    let err = install::install(&root, "9.9.2", &asset, bytes, &key()).unwrap_err();
    assert!(format!("{err:#}").contains("signature"), "{err:#}");
    assert!(!root.join("9.9.2").exists());
    assert_eq!(install::installed_versions(&root), vec!["9.9.1".to_owned()]);

    // Tampered bytes fail on the sha256 before the signature.
    let mut tampered = bytes.to_vec();
    tampered[10] ^= 0xff;
    let mut asset = asset_for("9.9.2", bytes, archive().1, ext);
    asset.size = tampered.len() as u64;
    let err = install::install(&root, "9.9.2", &asset, &tampered, &key()).unwrap_err();
    assert!(format!("{err:#}").contains("sha256"), "{err:#}");
    assert_eq!(install::installed_versions(&root), vec!["9.9.1".to_owned()]);
}

#[test]
fn a_repeated_install_of_the_same_version_is_a_no_op() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rune");
    assert_eq!(install_good(&root, "9.9.1").unwrap(), Installed::New);
    let exe = root.join("9.9.1").join(install::rune_exe_name());
    let before = fs::metadata(&exe).unwrap().modified().unwrap();
    assert_eq!(install_good(&root, "9.9.1").unwrap(), Installed::Already);
    assert_eq!(fs::metadata(&exe).unwrap().modified().unwrap(), before);
    // Even bytes that would fail the checks are not looked at again.
    let (bytes, sig, ext) = archive();
    let asset = asset_for("9.9.1", bytes, sig, ext);
    assert_eq!(
        install::install(&root, "9.9.1", &asset, b"garbage", &key()).unwrap(),
        Installed::Already
    );
}

#[cfg(unix)]
#[test]
fn the_unpacker_refuses_traversal_and_links() {
    for fixture in [
        &include_bytes!("fixtures/traversal.tar.gz")[..],
        &include_bytes!("fixtures/symlink.tar.gz")[..],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let err = install::unpack(fixture, false, dir.path()).unwrap_err();
        assert!(
            format!("{err:#}").contains("outside its root")
                || format!("{err:#}").contains("not a regular file"),
            "{err:#}"
        );
        assert!(!dir.path().parent().unwrap().join("troupe-rune").exists());
    }
}

#[test]
fn versions_are_plain_semver() {
    for ok in ["0.6.117", "1.2.3-nightly.20261203.1.gabc", "10.0.0-rc.1"] {
        assert!(install::is_version(ok), "{ok}");
    }
    for bad in [
        "../1.2.3",
        "1.2",
        "1.2.3/..",
        "1.2.3-..",
        "1.2.3-a/b",
        "",
        "1.2.3-",
    ] {
        assert!(!install::is_version(bad), "{bad}");
    }
}

/// A spawner that plays back scripted starts: `Some(false)` ends at once with a failure,
/// `None` keeps running past the watch.
struct Script {
    starts: VecDeque<Option<bool>>,
    spawned: Rc<RefCell<Vec<PathBuf>>>,
}

struct Scripted(Option<bool>);

impl Running for Scripted {
    fn wait_for(&mut self, _limit: Duration) -> Option<bool> {
        self.0
    }
}

impl Spawner for Script {
    fn spawn(&mut self, exe: &Path) -> std::io::Result<Box<dyn Running>> {
        self.spawned.borrow_mut().push(exe.to_path_buf());
        let next = self.starts.pop_front().expect("an unexpected start");
        Ok(Box::new(Scripted(next)))
    }
}

fn script(starts: &[Option<bool>]) -> (Script, Rc<RefCell<Vec<PathBuf>>>) {
    let spawned = Rc::new(RefCell::new(Vec::new()));
    (
        Script {
            starts: starts.iter().copied().collect(),
            spawned: spawned.clone(),
        },
        spawned,
    )
}

fn choose_rune(data_dir: &Path, version: Option<&str>) {
    write_choice(
        data_dir,
        &UiChoice {
            client: Some(Client::Rune),
            rune_version: version.map(str::to_owned),
            ..UiChoice::default()
        },
    )
    .unwrap();
}

fn ok_install(version: &str) -> Install {
    Install {
        version: version.into(),
        failed: false,
    }
}

fn failed_install(version: &str) -> Install {
    Install {
        version: version.into(),
        failed: true,
    }
}

fn open_react(effective: Effective, fallback: Option<Fallback>) -> Outcome {
    Outcome::OpenReact {
        effective,
        fallback,
    }
}

#[test]
fn two_fast_exits_mark_the_version_failed_and_keep_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let (mut spawner, spawned) = script(&[Some(false), Some(false)]);
    let outcome = hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO);
    assert_eq!(
        outcome,
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    assert_eq!(spawned.borrow().len(), 2);
    let choice = read_choice(dir.path());
    assert_eq!(choice.client, Some(Client::Rune));
    assert_eq!(choice.failed_starts, 0);
    // The install stays, marked, for a later try.
    assert_eq!(install::installs(&root), [failed_install("9.9.1")]);
    // The next start opens the classic app without starting Rune, and without the toast.
    let (mut spawner, spawned) = script(&[]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicAfterFailure, None)
    );
    assert!(spawned.borrow().is_empty());
    // The next version runs by itself, and the failed older one goes.
    install_good(&root, "9.9.2").unwrap();
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.2"), &mut spawner, Duration::ZERO),
        Outcome::HandedOff {
            version: "9.9.2".into()
        }
    );
    assert!(spawned.borrow()[0].starts_with(root.join("9.9.2")));
    assert_eq!(install::installs(&root), [ok_install("9.9.2")]);
    assert_eq!(
        read_choice(dir.path()).rune_version.as_deref(),
        Some("9.9.2")
    );
}

#[test]
fn a_default_user_hands_off_and_the_file_gets_no_client() {
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    let (mut spawner, _) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO),
        Outcome::HandedOff {
            version: "9.9.1".into()
        }
    );
    let choice = read_choice(dir.path());
    assert_eq!(choice.client, None);
    assert_eq!(choice.rune_version.as_deref(), Some("9.9.1"));
}

#[test]
fn an_explicit_react_choice_from_0_7_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    fs::write(
        choice_path(dir.path()),
        r#"{"client":"react","runeVersion":"9.9.1","failedStarts":0}"#,
    )
    .unwrap();
    let (mut spawner, spawned) = script(&[]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::Classic, None)
    );
    assert!(spawned.borrow().is_empty());
}

#[test]
fn one_fast_exit_retries_and_a_run_clears_the_count() {
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let (mut spawner, spawned) = script(&[Some(false), None]);
    let outcome = hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO);
    assert_eq!(
        outcome,
        Outcome::HandedOff {
            version: "9.9.1".into()
        }
    );
    assert_eq!(spawned.borrow().len(), 2);
    let choice = read_choice(dir.path());
    assert_eq!(
        (choice.client, choice.failed_starts),
        (Some(Client::Rune), 0)
    );
}

#[test]
fn a_failed_start_waits_for_the_crashed_runes_server_to_release_the_data_dir() {
    // #2645: the server a crashed Rune spawned still holds the lock for a moment; the React
    // fallback must not open until it lets go, or it refuses to start.
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let mut server = crate::data_lock::DataLocks::new();
    server.lock_dir(dir.path()).unwrap();
    let hold = Duration::from_millis(400);
    let released = std::thread::spawn(move || {
        std::thread::sleep(hold);
        drop(server);
    });
    let started = std::time::Instant::now();
    let (mut spawner, _) = script(&[Some(false), Some(false)]);
    let outcome = hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO);
    assert_eq!(
        outcome,
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    assert!(started.elapsed() >= hold, "{:?}", started.elapsed());
    released.join().unwrap();
    // The fallback can take the lock now.
    crate::data_lock::DataLocks::new()
        .lock_dir(dir.path())
        .expect("the data dir is free for the React host");
    let log = fs::read_to_string(rune_root(dir.path()).join("handoff.log")).unwrap();
    assert!(log.contains("to release the data dir (released)"), "{log}");
}

/// A folder in the choice file's place: no start can read or write the failure count.
#[test]
fn two_failures_end_the_handoff_when_the_choice_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    fs::create_dir(choice_path(dir.path())).unwrap();
    let (mut spawner, spawned) = script(&[Some(false), Some(false)]);
    let outcome = hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO);
    assert_eq!(
        outcome,
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    assert_eq!(spawned.borrow().len(), 2);
}

#[test]
fn a_missing_install_opens_classic_to_fetch_it_and_keeps_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let before = fs::read(choice_path(dir.path())).unwrap();
    let (mut spawner, spawned) = script(&[]);
    let outcome = hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO);
    assert_eq!(
        outcome,
        open_react(Effective::ClassicFetchingRune("9.9.1".into()), None)
    );
    assert!(spawned.borrow().is_empty());
    assert_eq!(fs::read(choice_path(dir.path())).unwrap(), before);
    // A default user with no file gets no file.
    let fresh = tempfile::tempdir().unwrap();
    let (mut spawner, _) = script(&[]);
    assert_eq!(
        hand_off(fresh.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicFetchingRune("9.9.1".into()), None)
    );
    assert!(!choice_path(fresh.path()).exists());
}

fn handed_off(version: &str) -> Outcome {
    Outcome::HandedOff {
        version: version.into(),
    }
}

#[test]
fn on_nightly_runes_own_update_runs_next_and_replaces_the_shells_install() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    // Rune's updater in Classic mode installed 9.9.2 and restarted the 9.9.1 shell.
    install_good(&root, "9.9.2").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.2")
    );
    assert!(spawned.borrow()[0].starts_with(root.join("9.9.2")));
    assert_eq!(
        read_choice(dir.path()).rune_version.as_deref(),
        Some("9.9.2")
    );
    assert_eq!(install::installed_versions(&root), vec!["9.9.2".to_owned()]);
}

#[test]
fn on_stable_the_exact_install_runs_and_a_newer_one_stays() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    for version in ["9.9.0", "9.9.1", "9.9.2"] {
        install_good(&root, version).unwrap();
    }
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.1")
    );
    assert!(spawned.borrow()[0].starts_with(root.join("9.9.1")));
    assert_eq!(
        install::installed_versions(&root),
        vec!["9.9.2".to_owned(), "9.9.1".to_owned()]
    );
}

#[test]
fn a_newer_install_that_fails_twice_is_skipped_and_the_older_one_runs() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    install_good(&root, "9.9.2").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let (mut spawner, spawned) = script(&[Some(false), Some(false), None]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.1")
    );
    let started: Vec<_> = spawned
        .borrow()
        .iter()
        .map(|exe| exe.starts_with(root.join("9.9.2")))
        .collect();
    assert_eq!(started, [true, true, false]);
    // The failed newer install stays marked, so it is neither run nor fetched again.
    assert_eq!(
        install::installs(&root),
        [failed_install("9.9.2"), ok_install("9.9.1")]
    );
    assert!(!wants_archive(
        &nightly("9.9.1"),
        &install::installs(&root),
        "9.9.2"
    ));
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.1")
    );
    assert!(spawned.borrow()[0].starts_with(root.join("9.9.1")));
}

/// The versions of the scripted starts, in order.
fn started_versions(spawned: &RefCell<Vec<PathBuf>>, root: &Path) -> Vec<String> {
    spawned
        .borrow()
        .iter()
        .map(|exe| {
            let dir = exe.strip_prefix(root).unwrap();
            dir.components()
                .next()
                .unwrap()
                .as_os_str()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn a_computer_where_every_build_fails_stays_classic_until_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    install_good(&root, "9.9.2").unwrap();
    // First start: each install fails twice, then classic with the toast.
    let (mut spawner, spawned) = script(&[Some(false); 4]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    assert_eq!(
        started_versions(&spawned, &root),
        ["9.9.2", "9.9.2", "9.9.1", "9.9.1"]
    );
    // Only the newest failed install stays, so the fetch does not download it again.
    assert_eq!(install::installs(&root), [failed_install("9.9.2")]);
    assert!(!wants_archive(
        &nightly("9.9.1"),
        &install::installs(&root),
        "9.9.2"
    ));
    // Second start: no Rune launch, classic, no toast.
    let (mut spawner, spawned) = script(&[]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicAfterFailure, None)
    );
    assert!(spawned.borrow().is_empty());
    // A newly fetched 9.9.3 is tried on the next start.
    assert!(wants_archive(
        &nightly("9.9.1"),
        &install::installs(&root),
        "9.9.3"
    ));
    install_good(&root, "9.9.3").unwrap();
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.3")
    );
    assert_eq!(started_versions(&spawned, &root), ["9.9.3"]);
    assert_eq!(install::installs(&root), [ok_install("9.9.3")]);
}

#[test]
fn use_rune_after_a_nightly_failure_starts_the_newest_install() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    let (mut spawner, _) = script(&[Some(false), Some(false)]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    // "Use Rune" installs the latest version, then writes the choice and clears the marks.
    install_good(&root, "9.9.2").unwrap();
    assert_eq!(
        switch_to_rune(dir.path(), &nightly("9.9.1")),
        Ok("9.9.2".to_owned())
    );
    assert_eq!(read_choice(dir.path()).client, Some(Client::Rune));
    assert_eq!(
        install::installs(&root),
        [ok_install("9.9.2"), ok_install("9.9.1")]
    );
    let (mut spawner, spawned) = script(&[None]);
    assert_eq!(
        hand_off(dir.path(), &nightly("9.9.1"), &mut spawner, Duration::ZERO),
        handed_off("9.9.2")
    );
    assert!(spawned.borrow()[0].starts_with(root.join("9.9.2")));
    assert_eq!(install::installs(&root), [ok_install("9.9.2")]);
}

#[test]
fn use_rune_retries_a_failed_install() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    install::mark_failed(&root, "9.9.1").unwrap();
    assert_eq!(
        switch_to_rune(dir.path(), &shell("9.9.1")),
        Ok("9.9.1".to_owned())
    );
    assert_eq!(install::installs(&root), [ok_install("9.9.1")]);
}

#[test]
fn use_rune_writes_nothing_when_the_start_would_open_classic() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    // A stable shell with only another, failed version installed.
    install_good(&root, "9.9.2").unwrap();
    install::mark_failed(&root, "9.9.2").unwrap();
    assert_eq!(
        switch_to_rune(dir.path(), &shell("9.9.1")),
        Err("Rune is not installed yet".to_owned())
    );
    assert!(!choice_path(dir.path()).exists());
    assert_eq!(install::installs(&root), [failed_install("9.9.2")]);
    install_good(&root, "9.9.1").unwrap();
    assert_eq!(
        switch_to_rune(dir.path(), &shell("9.9.1")),
        Ok("9.9.1".to_owned())
    );
    assert_eq!(read_choice(dir.path()).client, Some(Client::Rune));
}

#[test]
fn the_cleanup_after_a_start_leaves_a_fresh_staging_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    install_good(&root, "9.9.2").unwrap();
    // The startup update thread may still be unpacking into this one.
    let fresh = root.join(".staging-9.9.3-1-1");
    fs::create_dir(&fresh).unwrap();
    fs::write(fresh.join("troupe-rune"), b"half").unwrap();
    let old = root.join(".staging-9.9.0-1-1");
    fs::create_dir(&old).unwrap();
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let aged = fs::File::open(&old).and_then(|f| f.set_modified(an_hour_ago));
    install::remove_older_versions(&root, "9.9.2");
    assert!(fresh.is_dir());
    assert_eq!(install::installs(&root), [ok_install("9.9.2")]);
    // Windows cannot open a folder as a file to age it; elsewhere the old folder goes.
    if aged.is_ok() {
        assert!(!old.exists());
    }
}

#[test]
fn an_exact_install_that_fails_stays_beside_an_older_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = rune_root(dir.path());
    install_good(&root, "9.9.1").unwrap();
    install_good(&root, "9.9.2").unwrap();
    choose_rune(dir.path(), Some("9.9.1"));
    let (mut spawner, _) = script(&[Some(false), Some(false)]);
    assert_eq!(
        hand_off(dir.path(), &shell("9.9.2"), &mut spawner, Duration::ZERO),
        open_react(Effective::ClassicAfterFailure, Some(Fallback::Failed))
    );
    assert!(install::is_installed(&root, "9.9.2"));
}

#[test]
fn a_build_without_rune_by_default_starts_nothing_for_a_default_user() {
    let dir = tempfile::tempdir().unwrap();
    install_good(&rune_root(dir.path()), "9.9.1").unwrap();
    let classic_build = Shell {
        default: Client::React,
        ..shell("9.9.1")
    };
    let (mut spawner, spawned) = script(&[]);
    assert_eq!(
        hand_off(dir.path(), &classic_build, &mut spawner, Duration::ZERO),
        open_react(Effective::Classic, None)
    );
    assert!(spawned.borrow().is_empty());
}

#[test]
fn a_local_manifest_installs_from_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let (bytes, sig, ext) = archive();
    let platform = install::platform_key().unwrap_or("linux-x64");
    let asset = asset_for("9.9.1", bytes, sig, ext);
    fs::write(dir.path().join(&asset.file), bytes).unwrap();
    let manifest = serde_json::json!({
        "schema": 1,
        "version": "9.9.1",
        "pub_date": "2026-12-03T00:00:00Z",
        "platforms": { platform: {
            "file": asset.file, "url": asset.url, "sha256": asset.sha256,
            "size": asset.size, "signature": asset.signature,
        }},
    });
    let manifest_path = dir.path().join("rune-nightly.json");
    fs::write(&manifest_path, manifest.to_string()).unwrap();
    let source = install::Source::File(manifest_path);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let parsed = rt.block_on(install::fetch_manifest(&source)).unwrap();
    let asset = parsed.asset(platform).unwrap().clone();
    let fetched = rt
        .block_on(install::fetch_archive(&source, &asset, false))
        .unwrap();
    let root = dir.path().join("rune");
    assert_eq!(
        install::install(&root, &parsed.version, &asset, &fetched, &key()).unwrap(),
        Installed::New
    );
}

#[test]
fn the_release_source_refuses_archives_off_the_project() {
    let (bytes, sig, ext) = archive();
    let mut asset = asset_for("9.9.1", bytes, sig, ext);
    asset.url = "https://example.com/troupe-rune.tar.gz".into();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(rt
        .block_on(install::fetch_archive(
            &install::Source::Release(install::rune_manifest_url(
                install::Channel::Stable,
                "9.9.1"
            )),
            &asset,
            false
        ))
        .is_err());
}

/// Held by every test that reads or moves the Settings row's progress numbers.
pub(super) static PROGRESS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn only_the_foreground_install_reports_progress_and_a_retry_starts_from_zero() {
    let _progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    // #2793: a background download leaves the Settings row's numbers alone.
    let body: &[u8] = b"rune archive bytes!!";
    let (_, sig, ext) = archive();
    let mut asset = asset_for("9.9.1", body, sig, ext);
    asset.url = drip(body, Duration::ZERO, usize::MAX, Duration::ZERO);
    install::report(7, 9);
    let source = install::Source::Url("http://127.0.0.1:9/rune-nightly.json".into());
    let got = rt
        .block_on(install::fetch_archive(&source, &asset, false))
        .unwrap();
    assert_eq!((got.as_slice(), install::progress()), (body, (7, 9)));
    // A retry that fails before its download shows 0, not the last attempt's 50%.
    install::report(50, 100);
    let missing = install::Source::File(tempfile::tempdir().unwrap().path().join("none.json"));
    let root = tempfile::tempdir().unwrap();
    let shell = shell("9.9.1");
    let retry = install::fetch_and_install(root.path(), &missing, &shell);
    assert!(rt.block_on(retry).is_err());
    assert_eq!(install::progress(), (0, 0));
}

/// Serves one HTTP response of `body` on loopback, one byte every `gap`, pausing `stall` after
/// `stall_at` bytes. Returns the URL.
fn drip(body: &'static [u8], gap: Duration, stall_at: usize, stall: Duration) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/rune.tar.gz", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = conn.read(&mut request);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = conn.write_all(head.as_bytes());
        for (i, byte) in body.iter().enumerate() {
            if i == stall_at {
                std::thread::sleep(stall);
            }
            if conn.write_all(&[*byte]).and_then(|_| conn.flush()).is_err() {
                return;
            }
            std::thread::sleep(gap);
        }
    });
    url
}

#[tokio::test]
async fn a_slow_download_that_keeps_arriving_finishes_and_reports_progress() {
    // #2731: 20 bytes over about a second, with a 300 ms stall limit, finishes; a limit on the
    // whole download would have cut it off.
    let body: &[u8] = b"rune archive bytes!!";
    let url = drip(body, Duration::from_millis(50), usize::MAX, Duration::ZERO);
    let mut seen = Vec::new();
    let got = install::get_with(
        &install::client(Duration::from_millis(300)),
        &url,
        1024,
        |got, len| seen.push((got, len)),
    )
    .await
    .expect("a steady download finishes");
    assert_eq!(got, body);
    assert_eq!(seen.last(), Some(&(20, 20)));
}

#[tokio::test]
async fn a_download_that_stops_arriving_is_cut_off() {
    let url = drip(
        b"rune archive bytes!!",
        Duration::ZERO,
        5,
        Duration::from_secs(2),
    );
    let err = install::get_with(
        &install::client(Duration::from_millis(300)),
        &url,
        1024,
        |_, _| {},
    )
    .await
    .expect_err("a stalled download fails");
    assert!(format!("{err:#}").contains("cut off"), "{err:#}");
}
