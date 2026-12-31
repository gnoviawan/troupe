//! The channel table and the version card's literal text in every phase.

use serde_json::json;

use super::*;

fn phase(p: Phase) -> Updater {
    Updater { phase: p, ..Updater::default() }
}

#[test]
fn the_channel_reads_the_stored_value_and_nightly_when_unknown() {
    assert_eq!(Channel::from_setting(&json!(null)), Channel::Nightly);
    assert_eq!(Channel::from_setting(&json!("nightly")), Channel::Nightly);
    assert_eq!(Channel::from_setting(&json!("none")), Channel::Off);
    assert_eq!(Channel::from_setting(&json!("bogus")), Channel::Nightly);
    assert_eq!(Channel::from_setting(&json!("stable")), Channel::Stable);
}

#[test]
fn every_channel_but_off_has_a_rune_manifest() {
    assert_eq!(Channel::Stable.manifest(), Some("https://github.com/gnoviawan/troupe/releases/latest/download/rune-stable.json"));
    assert_eq!(Channel::Nightly.manifest(), Some("https://github.com/gnoviawan/troupe/releases/download/nightly/rune-nightly.json"));
    assert_eq!(Channel::Off.manifest(), None);
    let labels: Vec<_> = CHANNELS.iter().map(|r| r.label).collect();
    assert_eq!(labels, ["Stable", "Nightly", "Don't check for updates"]);
    assert_eq!(Channel::Off.value(), "none");
}

#[test]
fn classic_mode_checks_the_shells_own_feed() {
    // The stable feed is the updater endpoint in src-tauri/tauri.conf.json; nightly is the
    // signed channel endpoint (src-tauri/src/server_update.rs `manifest_url`).
    assert_eq!(Channel::Stable.shell_manifest(), Some("https://github.com/gnoviawan/troupe/releases/latest/download/latest.json"));
    assert_eq!(Channel::Nightly.shell_manifest(), Some("https://github.com/gnoviawan/troupe/releases/download/nightly/nightly.json"));
    assert_eq!(Channel::Off.shell_manifest(), None);
    let conf = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../src-tauri/tauri.conf.json")).unwrap();
    let conf: serde_json::Value = serde_json::from_str(&conf).unwrap();
    assert_eq!(conf["plugins"]["updater"]["endpoints"][0].as_str(), Channel::Stable.shell_manifest());
}

#[test]
fn the_shells_channel_is_stable_unless_it_says_nightly() {
    assert_eq!(Channel::from_shell(None), Channel::Stable);
    assert_eq!(Channel::from_shell(Some("stable")), Channel::Stable);
    assert_eq!(Channel::from_shell(Some("insider")), Channel::Stable);
    assert_eq!(Channel::from_shell(Some(" Nightly ")), Channel::Nightly);
    assert_eq!(Channel::from_shell(Some("none")), Channel::Stable);
    assert_eq!((SHELL_PREFERENCES_FILE, SHELL_CHANNEL_KEY), ("updater-preferences.json", "updater.updateChannel"));
}

#[test]
fn classic_mode_follows_the_shell_unless_rune_turned_checks_off() {
    assert_eq!(Channel::effective(Channel::Nightly, Some(Channel::Stable)), Channel::Stable);
    assert_eq!(Channel::effective(Channel::Stable, Some(Channel::Nightly)), Channel::Nightly);
    assert_eq!(Channel::effective(Channel::Off, Some(Channel::Stable)), Channel::Off);
    assert_eq!(Channel::effective(Channel::Stable, None), Channel::Stable);
    assert_eq!(Channel::effective(Channel::Off, None), Channel::Off);
}

#[test]
fn the_card_words_each_phase_as_the_classic_card() {
    let n = Channel::Nightly;
    let c = card(&phase(Phase::Idle), n, None, false);
    assert_eq!((c.line.as_str(), c.button.unwrap().label, c.dot), ("Not checked yet", "Check for updates", None));

    let c = card(&phase(Phase::Checking), n, None, false);
    assert_eq!(c.button.unwrap(), Button { label: "Checking…", action: Action::Busy, primary: false });

    let c = card(&phase(Phase::UpToDate), n, Some("Thu, Dec 3, 10:42 PM"), false);
    assert_eq!(c.line, "Up to date · last checked Thu, Dec 3, 10:42 PM");
    assert_eq!(c.dot, Some(Dot::Success));

    let c = card(&phase(Phase::Available { version: "0.6.130".into() }), n, None, false);
    assert_eq!(c.line, "Version 0.6.130 is available.");
    assert_eq!(c.button.unwrap(), Button { label: "Download", action: Action::Download, primary: true });

    let c = card(&phase(Phase::Downloading { version: "0.6.130".into(), percent: 42 }), n, None, false);
    assert_eq!(c.line, "Version 0.6.130 · 42% complete");
    assert_eq!(c.button.unwrap().label, "Downloading…");
    assert_eq!(c.progress, Some(42));

    let c = card(&phase(Phase::Ready { version: "0.6.130".into() }), n, None, false);
    assert_eq!(c.line, "Version 0.6.130 is downloaded.");
    assert_eq!(c.button.unwrap(), Button { label: "Install and restart", action: Action::Install, primary: true });
    assert_eq!(c.band, ["Troupe restarts to install it, and running terminal sessions close."]);

    let c = card(&phase(Phase::Failed { step: Step::Download, message: "the download failed".into() }), n, None, false);
    assert_eq!(c.line, "Download failed");
    assert!(c.line_is_problem && c.danger);
    assert_eq!(c.button.unwrap(), Button { label: "Try again", action: Action::Retry(Step::Download), primary: false });
    assert_eq!(c.band[0], "Troupe could not download the update. Check your connection, then try again.");
}

#[test]
fn the_card_has_no_check_when_checks_are_off() {
    let c = card(&phase(Phase::Idle), Channel::Off, None, false);
    assert_eq!(c.line, "Update checks are off");
    assert!(c.button.is_none());
}

#[test]
fn percent_is_clamped_and_zero_without_a_size() {
    assert_eq!(percent(0, 0), 0);
    assert_eq!(percent(50, 200), 25);
    assert_eq!(percent(300, 200), 100);
}

#[test]
fn a_package_managed_classic_app_gets_the_aur_command_and_no_download() {
    let c = card(&phase(Phase::Available { version: "0.8.1".into() }), Channel::Stable, None, true);
    assert_eq!(c.line, "Version 0.8.1 is available.");
    assert_eq!(c.dot, Some(Dot::Primary));
    assert!(c.button.is_none(), "no Download, so no Install and restart");
    assert_eq!(c.band, ["Update through the AUR with:", "yay -S termul-manager"]);
    // Nothing else changes: the check button still shows when up to date.
    let c = card(&phase(Phase::Idle), Channel::Stable, None, true);
    assert_eq!(c.button.unwrap().label, "Check for updates");
}

#[test]
fn the_menu_check_answers_in_a_toast() {
    assert_eq!(
        menu_answer(&Phase::UpToDate, Channel::Stable).unwrap(),
        ("Troupe is up to date", "You have the newest Stable build.".to_owned())
    );
    assert_eq!(menu_answer(&Phase::UpToDate, Channel::Nightly).unwrap().1, "You have the newest Nightly build.");
    // A found update is answered by the update toast and its Download button.
    assert!(menu_answer(&Phase::Available { version: "1.2.3".into() }, Channel::Nightly).is_none());
    assert!(menu_answer(&Phase::Available { version: "1.2.3".into() }, Channel::Stable).is_none());
    assert!(menu_answer(&Phase::Checking, Channel::Nightly).is_none());
    assert_eq!(WEB_UPDATES, "Updates come with your Troupe server");
}

#[test]
fn a_release_without_a_feed_offers_its_page() {
    let manual = Phase::Manual { version: "0.9.0".into(), page: "https://github.com/gnoviawan/troupe/releases/tag/v0.9.0".into() };
    let c = card(&phase(manual.clone()), Channel::Stable, None, false);
    assert_eq!((c.line.as_str(), c.dot), ("Version 0.9.0 is available.", Some(Dot::Primary)));
    assert_eq!(c.button.unwrap(), Button { label: "Open download page", action: Action::OpenPage, primary: true });
    assert_eq!(c.band, ["Automatic update is not available. Download and install it from the release page."]);
    assert!(menu_answer(&manual, Channel::Stable).is_none(), "the update toast answers");
    // A package manager's build still updates through it.
    let c = card(&phase(manual), Channel::Stable, None, true);
    assert!(c.button.is_none());
    assert_eq!(c.band, ["Update through the AUR with:", "yay -S termul-manager"]);
}
