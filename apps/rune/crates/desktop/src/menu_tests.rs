use super::{Action, ITEMS, items, native_items};

#[test]
fn the_native_bar_adds_the_tauri_items_the_standard_menus_lack() {
    let ids: Vec<(&str, &str)> = ITEMS.iter().map(|&(menu, id, ..)| (menu, id)).collect();
    assert_eq!(
        ids,
        [
            ("View", "view-reload"),
            ("View", "view-zoom-reset"),
            ("View", "view-zoom-in"),
            ("View", "view-zoom-out"),
            ("View", "view-toggle-fullscreen"),
            ("Window", "maximize"),
            ("Window", "window-close-tab"),
            ("Help", "check-for-updates"),
            ("Help", "help-reveal-logs"),
            ("Help", "help-export-log-file"),
            ("Help", "help-copy-log-contents"),
            ("Help", "help-export-log-default"),
            ("Help", "help-learn-more"),
        ]
    );
    // The test binary sets no updater, so the bar leaves Check for Updates out.
    assert_eq!(native_items().len(), ITEMS.len() - 1);
}

#[test]
fn check_for_updates_shows_only_with_an_updater() {
    assert_eq!(items(true).count(), ITEMS.len());
    let without: Vec<&str> = items(false).map(|&(_, id, ..)| id).collect();
    assert_eq!(without.len(), ITEMS.len() - 1);
    assert!(!without.contains(&"check-for-updates"), "no placeholder entry: {without:?}");
    assert!(items(false).all(|item| item.3 != Action::CheckForUpdates));
}
