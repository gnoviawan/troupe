use super::link_open::browsable_url;
use crate::tests::{loaded, runtime_at};
use serde_json::json;

#[test]
fn a_link_keeps_its_http_url_and_a_bare_local_host() {
    assert_eq!(
        browsable_url("https://example.com/a"),
        Some("https://example.com/a".into())
    );
    assert_eq!(
        browsable_url("(http://localhost:3000)."),
        Some("http://localhost:3000/".into())
    );
    assert_eq!(
        browsable_url("localhost:4321/docs"),
        Some("http://localhost:4321/docs".into())
    );
    assert_eq!(
        browsable_url("127.0.0.1:8080"),
        Some("http://127.0.0.1:8080/".into())
    );
    assert_eq!(browsable_url("package.json"), None);
    assert_eq!(browsable_url("mailto:hi@example.com"), None);
    assert_eq!(browsable_url("v1.2"), None);
    assert_eq!(
        browsable_url("https://example.com/wiki/Function_(mathematics)"),
        Some("https://example.com/wiki/Function_(mathematics)".into())
    );
    assert_eq!(
        browsable_url("https://example.com/a;"),
        Some("https://example.com/a;".into())
    );
}

#[test]
fn a_troupe_setting_opens_a_tab_on_desktop_and_the_system_browser_on_web() {
    assert!(crate::link_open::troupe_browser_on(false));
    assert!(!crate::link_open::troupe_browser_on(true));
}

#[test]
fn a_terminal_url_follows_open_links_in_and_does_not_ask() {
    let mut system = runtime_at((1280.0, 800.0));
    system.update(|s, tx| s.open_terminal_url("https://example.com/a", tx));
    assert!(system.state.session.chat.link_confirm.is_none(), "system mode does not ask");
    assert_eq!(system.take_url_requests(), vec!["https://example.com/a".to_owned()]);

    let mut troupe = runtime_at((1280.0, 800.0));
    troupe.update(|s, tx| {
        s.settings
            .settings
            .insert("linkOpenMode".into(), json!("troupe"));
        s.open_terminal_url("https://example.com/b", tx);
    });
    assert!(troupe.state.session.chat.link_confirm.is_none(), "troupe mode does not ask");
    if crate::link_open::troupe_browser_here() {
        assert!(troupe.take_url_requests().is_empty(), "the desktop app does not open the system browser");
        let url = troupe
            .state
            .browser
            .session
            .tabs
            .values()
            .next()
            .map(|tab| tab.url.clone());
        assert_eq!(url.as_deref(), Some("https://example.com/b"));
        troupe.update(|s, tx| s.open_terminal_url("https://example.com/a;", tx));
        let kept = troupe
            .state
            .browser
            .session
            .tabs
            .values()
            .map(|tab| tab.url.clone())
            .find(|url| url.contains(';'));
        assert_eq!(kept.as_deref(), Some("https://example.com/a;"));
    } else {
        assert!(troupe.state.browser.session.tabs.is_empty(), "the web client has no Troupe browser");
        assert_eq!(troupe.take_url_requests(), vec!["https://example.com/b".to_owned()]);
    }
}

#[test]
fn the_troupe_browser_menu_is_desktop_only() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.open_link_menu(
            "https://example.com/a",
            rune::PointerPress { x: 10.0, y: 10.0 },
        );
    });
    if crate::link_open::troupe_browser_here() {
        assert!(rt.state.link_menu.is_some(), "the desktop app offers the menu");
        return;
    }
    assert!(rt.state.link_menu.is_none(), "the web client has no Troupe browser menu");
    assert!(!rt.state.open_in_troupe_browser("https://example.com/a"));
    assert!(rt.state.browser.session.tabs.is_empty());
}

#[test]
fn open_in_troupe_browser_puts_the_url_on_a_new_tab() {
    if !crate::link_open::troupe_browser_here() {
        return;
    }
    let mut s = loaded();
    assert!(s.open_in_troupe_browser("https://example.com/a"));
    let url = s
        .browser
        .session
        .tabs
        .values()
        .next()
        .map(|tab| tab.url.clone());
    assert_eq!(url.as_deref(), Some("https://example.com/a"));
}
