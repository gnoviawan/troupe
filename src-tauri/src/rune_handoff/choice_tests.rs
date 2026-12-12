//! The choice file's round trip and the `effective()` resolver's rules (section 1a of the 0.8.0
//! plan): explicit choice, kill switch, build default, version lock, failed version.

use std::fs;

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
        failed_version: Some("9.9.0".into()),
        remote_default: Some(Client::React),
    };
    write_choice(dir.path(), &choice).unwrap();
    let text = fs::read_to_string(choice_path(dir.path())).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        serde_json::json!({
            "client": "rune",
            "runeVersion": "9.9.1",
            "failedStarts": 1,
            "failedVersion": "9.9.0",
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

fn v(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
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
    let failed = UiChoice {
        failed_version: Some("9.9.2".into()),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&failed, &nightly("9.9.1"), &v(&["9.9.2", "9.9.1"])),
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
    // The newest stand-in skips a failed version.
    let failed = UiChoice {
        failed_version: Some("0.7.174".into()),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&failed, &nightly("0.7.173"), &v(&["0.7.174", "0.7.172"])),
        Effective::Rune("0.7.172".into())
    );
    assert_eq!(
        effective(&failed, &nightly("0.7.173"), &v(&["0.7.174"])),
        Effective::ClassicAfterFailure
    );
}

#[test]
fn a_failed_version_stays_classic_until_a_new_version() {
    let failed = UiChoice {
        client: Some(Client::Rune),
        failed_version: Some("0.8.0".into()),
        ..UiChoice::default()
    };
    assert_eq!(
        effective(&failed, &shell("0.8.0"), &v(&["0.8.0"])),
        Effective::ClassicAfterFailure
    );
    assert_eq!(
        effective(&failed, &shell("0.9.0"), &v(&["0.9.0", "0.8.0"])),
        Effective::Rune("0.9.0".into())
    );
    // "Use Rune on this computer" tries the failed version again.
    let mut chosen = failed.clone();
    chosen.failed_starts = 1;
    choose_rune(&mut chosen);
    assert_eq!(
        chosen,
        UiChoice {
            client: Some(Client::Rune),
            ..UiChoice::default()
        }
    );
    assert_eq!(
        effective(&chosen, &shell("0.8.0"), &v(&["0.8.0"])),
        Effective::Rune("0.8.0".into())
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
}
