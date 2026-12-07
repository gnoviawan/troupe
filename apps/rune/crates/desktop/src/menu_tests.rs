use super::{ITEMS, native_items};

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
    assert_eq!(native_items().len(), ITEMS.len());
}
