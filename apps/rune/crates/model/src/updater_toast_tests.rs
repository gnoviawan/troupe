use super::*;

const DAY: f64 = REMINDER_MS;

#[test]
fn a_reminder_holds_the_toast_back_for_a_day() {
    assert!(reminder_due(None, 5.0), "no reminder: show it");
    assert!(!reminder_due(Some(1000.0), 1000.0 + DAY - 1.0));
    assert!(reminder_due(Some(1000.0), 1000.0 + DAY), "a full day later it shows again");
}

#[test]
fn the_available_toast_words_follow_the_channel_and_the_mode() {
    assert_eq!(available_title(Channel::Stable), "Update available");
    assert_eq!(available_title(Channel::Nightly), "Nightly update available");
    assert_eq!(available_description("0.7.1", false, false), "Version 0.7.1 is ready to download.");
    assert_eq!(available_description("0.7.1", true, false), "Version 0.7.1 is available. Update with yay.");
    assert_eq!(available_action(false, false), "Download");
    assert_eq!(available_action(true, false), "Use yay");
    assert_eq!(YAY_COMMAND, "yay -S termul-manager");
}

#[test]
fn the_ready_progress_and_confirm_words_are_reacts() {
    assert_eq!(ready_description("0.7.1"), "Version 0.7.1 is downloaded. Troupe restarts to install it, and running terminal sessions close.");
    assert_eq!(progress_title("0.7.1"), "Downloading update 0.7.1...");
    assert_eq!(progress_description(42), "42% complete");
    assert_eq!(install_confirm("0.7.1", false), "Troupe will install version 0.7.1 and restart now. Continue?");
    assert_eq!(install_confirm("0.7.1", true), "Troupe will install version 0.7.1 and restart. Your running terminal sessions will be closed. Continue?");
    assert_eq!(install_confirm("", false), "Troupe will install the new version and restart now. Continue?");
}
