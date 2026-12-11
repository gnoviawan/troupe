//! The channel table and the version card's literal text in every phase.

use serde_json::json;

use super::*;

fn phase(p: Phase) -> Updater {
    Updater { phase: p, ..Updater::default() }
}

#[test]
fn the_channel_reads_nightly_unless_it_is_off() {
    assert_eq!(Channel::from_setting(&json!(null)), Channel::Nightly);
    assert_eq!(Channel::from_setting(&json!("nightly")), Channel::Nightly);
    assert_eq!(Channel::from_setting(&json!("none")), Channel::Off);
    assert_eq!(Channel::from_setting(&json!("bogus")), Channel::Nightly);
    // No Stable Rune builds yet: a stored Stable keeps checking Nightly.
    assert_eq!(Channel::from_setting(&json!("stable")), Channel::Nightly);
}

#[test]
fn only_nightly_has_a_manifest_and_off_skips_the_check() {
    assert_eq!(Channel::Nightly.manifest(), Some(NIGHTLY_MANIFEST));
    assert_eq!(Channel::Off.manifest(), None);
    assert_eq!(Channel::Stable.manifest(), None);
    assert!(!Channel::Stable.selectable());
    assert!(Channel::Off.selectable());
    let labels: Vec<_> = CHANNELS.iter().map(|r| r.label).collect();
    assert_eq!(labels, ["Stable", "Nightly", "Don't check for updates"]);
    assert_eq!(Channel::Off.value(), "none");
    assert_eq!(STABLE_HINT, "Stable Rune builds are not published yet");
}

#[test]
fn the_card_words_each_phase_as_the_classic_card() {
    let n = Channel::Nightly;
    let c = card(&phase(Phase::Idle), n, None);
    assert_eq!((c.line.as_str(), c.button.unwrap().label, c.dot), ("Not checked yet", "Check for updates", None));

    let c = card(&phase(Phase::Checking), n, None);
    assert_eq!(c.button.unwrap(), Button { label: "Checking…", action: Action::Busy, primary: false });

    let c = card(&phase(Phase::UpToDate), n, Some("Thu, Dec 3, 10:42 PM"));
    assert_eq!(c.line, "Up to date · last checked Thu, Dec 3, 10:42 PM");
    assert_eq!(c.dot, Some(Dot::Success));

    let c = card(&phase(Phase::Available { version: "0.6.130".into() }), n, None);
    assert_eq!(c.line, "Version 0.6.130 is available.");
    assert_eq!(c.button.unwrap(), Button { label: "Download", action: Action::Download, primary: true });

    let c = card(&phase(Phase::Downloading { version: "0.6.130".into(), percent: 42 }), n, None);
    assert_eq!(c.line, "Version 0.6.130 · 42% complete");
    assert_eq!(c.button.unwrap().label, "Downloading…");
    assert_eq!(c.progress, Some(42));

    let c = card(&phase(Phase::Ready { version: "0.6.130".into() }), n, None);
    assert_eq!(c.line, "Version 0.6.130 is downloaded.");
    assert_eq!(c.button.unwrap(), Button { label: "Install and restart", action: Action::Install, primary: true });
    assert_eq!(c.band, ["Troupe restarts to install it, and running terminal sessions close."]);

    let c = card(&phase(Phase::Failed { step: Step::Download, message: "the download failed".into() }), n, None);
    assert_eq!(c.line, "Download failed");
    assert!(c.line_is_problem && c.danger);
    assert_eq!(c.button.unwrap(), Button { label: "Try again", action: Action::Retry(Step::Download), primary: false });
    assert_eq!(c.band[0], "Troupe could not download the update. Check your connection, then try again.");
}

#[test]
fn the_card_has_no_check_when_checks_are_off() {
    let c = card(&phase(Phase::Idle), Channel::Off, None);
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
fn the_menu_check_answers_in_a_toast() {
    assert_eq!(menu_answer(&Phase::UpToDate).unwrap().0, "Troupe is up to date");
    assert_eq!(menu_answer(&Phase::Available { version: "1.2.3".into() }).unwrap().1, "Version 1.2.3 is available. Download it in Settings, About.");
    assert!(menu_answer(&Phase::Checking).is_none());
}
