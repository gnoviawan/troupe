//! The choice file's round trip and the `effective()` resolver's rules (section 1a of the 0.8.0
//! plan): explicit choice, kill switch, build default, version lock, failed version.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn the_choice_round_trips_and_defaults_to_no_choice() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_choice(dir.path()), UiChoice::default());
    assert_eq!(read_choice(dir.path()).client, None);
    let choice = UiChoice {
        client: Some(Client::Rune),
        rune_version: Some("9.9.1".into()),
        failed_starts: 1,
        remote_default: Some(Client::React),
        ..UiChoice::default()
    };
    write_choice(dir.path(), &choice).unwrap();
    let text = fs::read_to_string(choice_path(dir.path())).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        serde_json::json!({
            "client": "rune",
            "runeVersion": "9.9.1",
            "failedStarts": 1,
            "remoteDefault": "react",
        })
    );
    assert_eq!(read_choice(dir.path()), choice);
    // No choice writes no client.
    write_choice(dir.path(), &UiChoice::default()).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(choice_path(dir.path())).unwrap())
            .unwrap(),
        serde_json::json!({"failedStarts": 0})
    );
    // A 0.7.x file keeps its explicit React choice.
    fs::write(
        choice_path(dir.path()),
        r#"{"client":"react","runeVersion":"0.7.172","failedStarts":0}"#,
    )
    .unwrap();
    assert_eq!(read_choice(dir.path()).client, Some(Client::React));
    // A file from a newer build with an unknown client reads as React; null is no choice.
    fs::write(
        choice_path(dir.path()),
        r#"{"client":"gpui","remoteDefault":"gpui","extra":true}"#,
    )
    .unwrap();
    let read = read_choice(dir.path());
    assert_eq!(
        (read.client, read.remote_default),
        (Some(Client::React), None)
    );
    fs::write(choice_path(dir.path()), r#"{"client":null}"#).unwrap();
    assert_eq!(read_choice(dir.path()).client, None);
    fs::write(choice_path(dir.path()), "not json").unwrap();
    assert_eq!(read_choice(dir.path()), UiChoice::default());
}

/// A stable shell of `version` whose build default is Rune.
pub(super) fn shell(version: &str) -> Shell {
    Shell {
        default: Client::Rune,
        version: version.to_owned(),
        newest_fallback: false,
        supported: true,
    }
}

/// A nightly shell: the newest install stands in when `version` has none.
pub(super) fn nightly(version: &str) -> Shell {
    Shell {
        newest_fallback: true,
        ..shell(version)
    }
}

/// Installs of these versions, newest first, none failed.
fn v(list: &[&str]) -> Vec<Install> {
    list.iter()
        .map(|s| Install {
            version: (*s).to_owned(),
            failed: false,
        })
        .collect()
}

/// `installs` with `version` marked failed.
fn failed(mut installs: Vec<Install>, version: &str) -> Vec<Install> {
    for i in &mut installs {
        i.failed |= i.version == version;
    }
    installs
}

#[test]
fn effective_follows_the_default_and_respects_an_explicit_choice() {
    let none = UiChoice::default();
    let installed = v(&["0.8.0"]);
    // No file: the build default, Rune, from the exact install.
    assert_eq!(
        effective(&none, &shell("0.8.0"), &installed),
        Effective::Rune("0.8.0".into())
    );
    // A build without `rune-web` defaults to classic.
    let classic_build = Shell {
        default: Client::React,
        ..shell("0.8.0")
    };
    assert_eq!(
        effective(&none, &classic_build, &installed),
        Effective::Classic
    );
    // An explicit react (a 0.7.x switch back) wins over the default.
    let react = UiChoice {
        client: Some(Client::React),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&react, &shell("0.8.0"), &installed),
        Effective::Classic
    );
    // An explicit rune wins on a classic-default build.
    let rune = UiChoice {
        client: Some(Client::Rune),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&rune, &classic_build, &installed),
        Effective::Rune("0.8.0".into())
    );
    // No Rune build for this computer: classic, whatever the choice.
    let unsupported = Shell {
        supported: false,
        ..shell("0.8.0")
    };
    assert_eq!(
        effective(&rune, &unsupported, &installed),
        Effective::Classic
    );
}

#[test]
fn the_kill_switch_reaches_default_users_only() {
    let killed = UiChoice {
        remote_default: Some(Client::React),
        ..UiChoice::default()
    };
    let installed = v(&["0.8.0"]);
    assert_eq!(
        effective(&killed, &shell("0.8.0"), &installed),
        Effective::Classic
    );
    let explicit = UiChoice {
        client: Some(Client::Rune),
        ..killed.clone()
    };
    assert_eq!(
        effective(&explicit, &shell("0.8.0"), &installed),
        Effective::Rune("0.8.0".into())
    );
    // A remote rune default turns a classic-default build to Rune.
    let on = UiChoice {
        remote_default: Some(Client::Rune),
        ..UiChoice::default()
    };
    let classic_build = Shell {
        default: Client::React,
        ..shell("0.8.0")
    };
    assert_eq!(
        effective(&on, &classic_build, &installed),
        Effective::Rune("0.8.0".into())
    );
}

#[test]
fn effective_runs_only_the_shells_version_on_stable() {
    let none = UiChoice::default();
    // Only other versions installed: fetch this one.
    assert_eq!(
        effective(&none, &shell("0.8.0"), &v(&["0.9.0", "0.7.172"])),
        Effective::ClassicFetchingRune("0.8.0".into())
    );
    assert_eq!(
        effective(&none, &shell("0.8.0"), &[]),
        Effective::ClassicFetchingRune("0.8.0".into())
    );
    // The exact one among others.
    assert_eq!(
        effective(&none, &shell("0.8.0"), &v(&["0.9.0", "0.8.0"])),
        Effective::Rune("0.8.0".into())
    );
    assert_eq!(
        effective(&none, &shell("9.9.1"), &v(&["9.9.2", "9.9.1"])),
        Effective::Rune("9.9.1".into())
    );
}

#[test]
fn effective_on_nightly_runs_the_newest_install_that_has_not_failed() {
    let none = UiChoice::default();
    // Rune's own update installed 9.9.2 beside the shell's 9.9.1: the update runs.
    assert_eq!(
        effective(&none, &nightly("9.9.1"), &v(&["9.9.2", "9.9.1"])),
        Effective::Rune("9.9.2".into())
    );
    assert_eq!(
        effective(
            &none,
            &nightly("9.9.1"),
            &failed(v(&["9.9.2", "9.9.1"]), "9.9.2")
        ),
        Effective::Rune("9.9.1".into())
    );
    assert_eq!(
        effective(&none, &nightly("0.7.173"), &v(&["0.7.174", "0.7.172"])),
        Effective::Rune("0.7.174".into())
    );
    assert_eq!(
        effective(&none, &nightly("0.7.173"), &[]),
        Effective::ClassicFetchingRune("0.7.173".into())
    );
    assert_eq!(
        effective(
            &none,
            &nightly("0.7.173"),
            &failed(v(&["0.7.174"]), "0.7.174")
        ),
        Effective::ClassicAfterFailure
    );
}

#[test]
fn a_failed_install_stays_classic_until_a_new_version() {
    let rune = UiChoice {
        client: Some(Client::Rune),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&rune, &shell("0.8.0"), &failed(v(&["0.8.0"]), "0.8.0")),
        Effective::ClassicAfterFailure
    );
    assert_eq!(
        effective(
            &rune,
            &shell("0.9.0"),
            &failed(v(&["0.9.0", "0.8.0"]), "0.8.0")
        ),
        Effective::Rune("0.9.0".into())
    );
}

#[test]
fn the_effective_start_serializes_for_the_status() {
    assert_eq!(
        serde_json::to_value(Effective::ClassicFetchingRune("0.8.0".into())).unwrap(),
        serde_json::json!({"kind": "classicFetchingRune", "version": "0.8.0"})
    );
    assert_eq!(
        serde_json::to_value(Effective::Rune("0.8.0".into())).unwrap(),
        serde_json::json!({"kind": "rune", "version": "0.8.0"})
    );
    assert_eq!(
        serde_json::to_value(Effective::Classic).unwrap(),
        serde_json::json!({"kind": "classic"})
    );
    assert_eq!(
        serde_json::to_value(Effective::ClassicAfterFailure).unwrap(),
        serde_json::json!({"kind": "classicAfterFailure"})
    );
}

#[test]
fn nightly_versions_have_a_patch() {
    for yes in [
        "0.7.172",
        "0.8.1",
        "1.2.3-nightly.20261203.1.gabc",
        "0.8.0-nightly.20261212.1.gabc1234",
    ] {
        assert!(is_nightly(yes), "{yes}");
    }
    for no in ["0.8.0", "1.0.0", "0.8.0-rc.1", "garbage", ""] {
        assert!(!is_nightly(no), "{no}");
    }
}

#[test]
fn the_background_fetch_wants_the_exact_version_on_stable_and_the_newest_on_nightly() {
    // Stable: only the shell's own version.
    assert!(wants_archive(&shell("0.8.0"), &[], "0.8.0"));
    assert!(!wants_archive(&shell("0.8.0"), &[], "0.7.172"));
    assert!(!wants_archive(&shell("0.8.0"), &[], "0.9.0"));
    assert!(!wants_archive(&shell("0.8.0"), &v(&["0.8.0"]), "0.8.0"));
    assert!(!wants_archive(&shell("0.8.0"), &v(&["0.8.0"]), "0.9.0"));
    // Nightly: anything newer than the newest install.
    assert!(wants_archive(
        &nightly("0.7.173"),
        &v(&["0.7.172"]),
        "0.7.173"
    ));
    assert!(wants_archive(
        &nightly("0.7.173"),
        &v(&["0.7.172"]),
        "0.7.174"
    ));
    assert!(wants_archive(&nightly("0.7.173"), &[], "0.7.174"));
    assert!(!wants_archive(
        &nightly("0.7.173"),
        &v(&["0.7.175"]),
        "0.7.174"
    ));
    // With the exact one installed, a newer one is still fetched: the next start runs it.
    assert!(wants_archive(
        &nightly("0.7.173"),
        &v(&["0.7.173"]),
        "0.7.174"
    ));
    // The shell's own version is not fetched below a newer install.
    assert!(!wants_archive(
        &nightly("0.7.173"),
        &v(&["0.7.174"]),
        "0.7.173"
    ));
    // A failed install counts as installed: not fetched again, while a newer one is.
    let broken = failed(v(&["0.7.174"]), "0.7.174");
    assert!(!wants_archive(&nightly("0.7.173"), &broken, "0.7.174"));
    assert!(wants_archive(&nightly("0.7.173"), &broken, "0.7.175"));
    assert!(!wants_archive(
        &shell("0.8.0"),
        &failed(v(&["0.8.0"]), "0.8.0"),
        "0.8.0"
    ));
}

fn write_prefs(data_dir: &Path, json: &str) {
    fs::write(data_dir.join(UPDATER_PREFERENCES_FILE), json).unwrap();
}

#[test]
fn the_channel_comes_from_the_shells_updater_preferences() {
    let dir = tempfile::tempdir().unwrap();
    // No file: stable, the classic updater's default.
    assert_eq!(update_channel(dir.path()), install::Channel::Stable);
    write_prefs(
        dir.path(),
        r#"{"updater.updateChannel":"nightly","updater.skippedVersion":"0.7.1"}"#,
    );
    assert_eq!(update_channel(dir.path()), install::Channel::Nightly);
    write_prefs(dir.path(), r#"{"updater.updateChannel":"stable"}"#);
    assert_eq!(update_channel(dir.path()), install::Channel::Stable);
    write_prefs(dir.path(), r#"{"updater.updateChannel":7}"#);
    assert_eq!(update_channel(dir.path()), install::Channel::Stable);
    write_prefs(dir.path(), "not json");
    assert_eq!(update_channel(dir.path()), install::Channel::Stable);
}

#[test]
fn a_build_reads_its_own_manifest_whatever_the_channel_setting_says() {
    let stable = install::Source::Release(
        "https://github.com/gnoviawan/troupe/releases/download/v0.8.0/rune-stable.json".into(),
    );
    let nightly_manifest = install::Source::Release(
        "https://github.com/gnoviawan/troupe/releases/download/nightly/rune-nightly.json".into(),
    );
    let source = |shell: &Shell| install::Source::release(shell, handoff_channel(shell));
    assert_eq!(source(&shell("0.8.0")), stable);
    assert_eq!(source(&nightly("0.8.3")), nightly_manifest);
}

/// A folder in the file's place: a read fails, and not because nothing is there.
#[test]
fn a_choice_that_cannot_be_read_is_not_written_over() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(choice_path(dir.path())).unwrap();
    let mut changed = false;
    assert!(update_choice(dir.path(), |_| changed = true).is_err());
    assert!(!changed, "nothing changes a choice that was not read");
    assert!(choice_path(dir.path()).is_dir());
    assert_eq!(read_choice(dir.path()), UiChoice::default());
}

#[test]
fn a_write_keeps_the_fields_of_a_newer_build() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        choice_path(dir.path()),
        r#"{"client":"react","theme":{"density":"compact"}}"#,
    )
    .unwrap();
    cache_remote_default(dir.path(), Some("rune")).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(choice_path(dir.path())).unwrap())
            .unwrap(),
        serde_json::json!({
            "client": "react",
            "failedStarts": 0,
            "remoteDefault": "rune",
            "theme": {"density": "compact"},
        })
    );
}

#[test]
fn the_kill_switch_is_cached_and_an_explicit_choice_stays() {
    let dir = tempfile::tempdir().unwrap();
    write_choice(
        dir.path(),
        &UiChoice {
            client: Some(Client::React),
            rune_version: Some("0.8.0".into()),
            ..UiChoice::default()
        },
    )
    .unwrap();
    cache_remote_default(dir.path(), Some("react")).unwrap();
    let read = read_choice(dir.path());
    assert_eq!(
        (
            read.client,
            read.remote_default,
            read.rune_version.as_deref()
        ),
        (Some(Client::React), Some(Client::React), Some("0.8.0"))
    );
    cache_remote_default(dir.path(), Some("rune")).unwrap();
    assert_eq!(read_choice(dir.path()).remote_default, Some(Client::Rune));
    // A manifest without the field, or with an unknown client, clears it.
    cache_remote_default(dir.path(), Some("gpui")).unwrap();
    assert_eq!(read_choice(dir.path()).remote_default, None);
    cache_remote_default(dir.path(), Some("react")).unwrap();
    cache_remote_default(dir.path(), None).unwrap();
    assert_eq!(read_choice(dir.path()).remote_default, None);
    assert_eq!(read_choice(dir.path()).client, Some(Client::React));
}

/// A local Rune manifest of `version` (with `extra` fields) beside its archive in `dir`.
fn local_manifest(dir: &Path, version: &str, extra: serde_json::Value) -> install::Source {
    let (bytes, sig, ext) = super::tests::archive();
    let asset = super::tests::asset_for(version, bytes, sig, ext);
    fs::write(dir.join(&asset.file), bytes).unwrap();
    let platform = install::platform_key().unwrap_or("linux-x64");
    let mut manifest = serde_json::json!({
        "schema": 1,
        "version": version,
        "pub_date": "2026-12-12T00:00:00Z",
        "platforms": { platform: {
            "file": asset.file, "url": asset.url, "sha256": asset.sha256,
            "size": asset.size, "signature": asset.signature,
        }},
    });
    if let (Some(m), Some(e)) = (manifest.as_object_mut(), extra.as_object()) {
        m.extend(e.clone());
    }
    let path = dir.join("rune-stable.json");
    fs::write(&path, manifest.to_string()).unwrap();
    install::set_public_key(super::tests::TEST_PUBKEY);
    install::Source::File(path)
}

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn installed(data_dir: &Path) -> Vec<String> {
    install::installs(&rune_root(data_dir))
        .into_iter()
        .map(|i| i.version)
        .collect()
}

#[test]
fn the_background_fetch_installs_the_exact_version_and_clears_an_old_kill_switch() {
    let data = tempfile::tempdir().unwrap();
    let releases = tempfile::tempdir().unwrap();
    cache_remote_default(data.path(), Some("react")).unwrap();
    let source = local_manifest(releases.path(), "0.8.0", serde_json::json!({}));
    let got = run(background_fetch(data.path(), &shell("0.8.0"), &source)).unwrap();
    assert_eq!(got.as_deref(), Some("0.8.0"));
    assert_eq!(installed(data.path()), vec!["0.8.0"]);
    assert_eq!(read_choice(data.path()).remote_default, None);
    assert_eq!(read_choice(data.path()).client, None);
}

#[test]
fn the_kill_switch_stops_the_fetch_for_a_default_user_only() {
    let data = tempfile::tempdir().unwrap();
    let releases = tempfile::tempdir().unwrap();
    let source = local_manifest(
        releases.path(),
        "0.8.0",
        serde_json::json!({"defaultClient": "react"}),
    );
    assert_eq!(
        run(background_fetch(data.path(), &shell("0.8.0"), &source)).unwrap(),
        None
    );
    assert!(installed(data.path()).is_empty());
    let choice = read_choice(data.path());
    assert_eq!(
        (choice.client, choice.remote_default),
        (None, Some(Client::React))
    );
    assert_eq!(
        effective(&choice, &shell("0.8.0"), &v(&["0.8.0"])),
        Effective::Classic
    );
    assert!(under_kill_switch(&choice, &shell("0.8.0")));
    // An explicit Rune user still gets the archive and runs it.
    let mut chosen = choice.clone();
    chosen.client = Some(Client::Rune);
    write_choice(data.path(), &chosen).unwrap();
    assert!(!under_kill_switch(&chosen, &shell("0.8.0")));
    assert_eq!(
        run(background_fetch(data.path(), &shell("0.8.0"), &source))
            .unwrap()
            .as_deref(),
        Some("0.8.0")
    );
    assert_eq!(
        effective(&read_choice(data.path()), &shell("0.8.0"), &v(&["0.8.0"])),
        Effective::Rune("0.8.0".into())
    );
}

#[test]
fn a_stable_shell_takes_no_other_version_from_a_manifest() {
    let data = tempfile::tempdir().unwrap();
    let releases = tempfile::tempdir().unwrap();
    let source = local_manifest(
        releases.path(),
        "0.9.0",
        serde_json::json!({"defaultClient": "react"}),
    );
    // Background: nothing installed, and another release's kill switch is not cached.
    assert_eq!(
        run(background_fetch(data.path(), &shell("0.8.0"), &source)).unwrap(),
        None
    );
    assert!(installed(data.path()).is_empty());
    assert_eq!(read_choice(data.path()).remote_default, None);
    // "Use Rune": refused on stable, taken on nightly.
    let _progress = super::tests::PROGRESS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let root = rune_root(data.path());
    assert!(run(install::fetch_and_install(&root, &source, &shell("0.8.0"))).is_err());
    assert!(installed(data.path()).is_empty());
    let (version, done) = run(install::fetch_and_install(
        &root,
        &source,
        &nightly("0.8.3"),
    ))
    .unwrap();
    assert_eq!((version.as_str(), done), ("0.9.0", install::Installed::New));
}

/// A Rune that keeps running, started while the background fetch caches the kill switch.
struct CachesKillSwitch(PathBuf);

struct Runs;

impl Running for Runs {
    fn wait_for(&mut self, _limit: std::time::Duration) -> Option<bool> {
        None
    }
}

impl Spawner for CachesKillSwitch {
    fn spawn(&mut self, _exe: &Path) -> std::io::Result<Box<dyn Running>> {
        cache_remote_default(&self.0, Some("react")).unwrap();
        Ok(Box::new(Runs))
    }
}

#[test]
fn the_handoff_keeps_a_kill_switch_cached_during_the_start() {
    let data = tempfile::tempdir().unwrap();
    super::tests::install_good(&rune_root(data.path()), "0.8.0").unwrap();
    let mut spawner = CachesKillSwitch(data.path().to_path_buf());
    assert_eq!(
        hand_off(
            data.path(),
            &shell("0.8.0"),
            &mut spawner,
            std::time::Duration::ZERO
        ),
        Outcome::HandedOff {
            version: "0.8.0".into()
        }
    );
    let choice = read_choice(data.path());
    assert_eq!(
        (choice.rune_version.as_deref(), choice.remote_default),
        (Some("0.8.0"), Some(Client::React))
    );
}
