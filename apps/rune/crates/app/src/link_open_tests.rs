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
}

#[test]
fn a_terminal_url_follows_open_links_in_and_does_not_ask() {
    let mut system = runtime_at((1280.0, 800.0));
    system.update(|s, tx| s.open_terminal_url("https://example.com/a", tx));
    assert!(system.state.chat.link_confirm.is_none(), "system mode does not ask");
    assert_eq!(system.take_url_requests(), vec!["https://example.com/a".to_owned()]);

    let mut troupe = runtime_at((1280.0, 800.0));
    troupe.update(|s, tx| {
        s.settings
            .settings
            .insert("linkOpenMode".into(), json!("troupe"));
        s.open_terminal_url("https://example.com/b", tx);
    });
    assert!(troupe.state.chat.link_confirm.is_none(), "troupe mode does not ask");
    assert!(troupe.take_url_requests().is_empty(), "troupe mode does not open the system browser");
    let url = troupe
        .state
        .browser
        .session
        .tabs
        .values()
        .next()
        .map(|tab| tab.url.clone());
    assert_eq!(url.as_deref(), Some("https://example.com/b"));
}

#[test]
fn open_in_troupe_browser_puts_the_url_on_a_new_tab() {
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
