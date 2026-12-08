//! Unit tests for the sign-in prompt's small parsing rules.

#[test]
fn splits_only_a_trailing_code() {
    assert_eq!(
        super::agent_auth::split_code("Enter this code: ABCD-1234"),
        Some(("Enter this code".into(), "ABCD-1234".into()))
    );
    assert_eq!(
        super::agent_auth::split_code("Sign in with your account"),
        None
    );
    assert_eq!(
        super::agent_auth::split_code("Enter this code: AB--1234"),
        None
    );
    assert_eq!(
        super::agent_auth::split_code("Enter this code: abcd-1234"),
        None
    );
    assert_eq!(super::agent_auth::split_code(": ABCD-1234"), None);
}

#[test]
fn loopback_redirects_include_browser_ipv4_shorthand_only() {
    for url in [
        "http://127.0.0.1:8080/callback?code=x",
        "http://127.1/callback",
        "http://0x7f.1/callback",
        "http://0177.1/callback",
        "https://127.200.3.4/callback",
        "http://localhost:3000/callback",
        "http://foo.localhost/callback",
        "http://[::1]:9000/callback",
    ] {
        assert!(
            super::agent_auth::loopback(url),
            "{url} is a loopback redirect"
        );
    }
    for url in [
        "http://127.999.1.1/callback",
        "http://128.0.0.1/callback",
        "http://0127.1/callback",
        "https://example.com/callback",
        "http://127.0.0.1:bad/callback",
        "file:///etc/passwd",
    ] {
        assert!(
            !super::agent_auth::loopback(url),
            "{url} is not a loopback redirect"
        );
    }
}

use serde_json::json;

use super::agent_auth::{BrowserFlags, browser_description, browser_flags};
use crate::tests::{loaded, present, runtime_with};

const URL: &str = "https://login.example/a";

#[test]
fn an_agent_opened_url_hides_paste_back_on_desktop_only() {
    let opened = json!({ "kind": "browser", "url": URL, "agentOpened": true });
    assert_eq!(
        browser_flags(&opened, None, true, "Codex"),
        BrowserFlags {
            auto_open: false,
            agent_opened: true
        }
    );
    assert_eq!(
        browser_flags(&opened, None, false, "Codex"),
        BrowserFlags {
            auto_open: false,
            agent_opened: false
        },
        "the web keeps paste-back"
    );
}

#[test]
fn the_auto_open_grant_opens_on_desktop_or_for_factory_droid_on_the_web() {
    let prompt = json!({ "kind": "browser", "url": URL });
    let granted = json!(URL);
    assert!(browser_flags(&prompt, Some(&granted), true, "Codex").auto_open);
    assert!(!browser_flags(&prompt, Some(&granted), false, "Codex").auto_open);
    assert!(browser_flags(&prompt, Some(&granted), false, "Factory Droid").auto_open);
    assert!(
        !browser_flags(
            &prompt,
            Some(&json!("https://other.example")),
            true,
            "Codex"
        )
        .auto_open,
        "only the granted URL"
    );
    assert!(!browser_flags(&prompt, None, true, "Codex").auto_open);
}

#[test]
fn the_description_matches_whether_the_browser_opens_here() {
    let here = browser_description(
        "Codex",
        BrowserFlags {
            auto_open: false,
            agent_opened: true,
        },
    );
    assert!(here.starts_with("Waiting for sign-in in your browser."));
    let headless = browser_description(
        "Codex",
        BrowserFlags {
            auto_open: false,
            agent_opened: false,
        },
    );
    assert!(headless.starts_with(
        "Codex tried to open a sign-in page, but this machine cannot open a browser."
    ));
}

#[test]
fn a_granted_prompt_auto_opens_once_per_url() {
    let mut s = loaded();
    s.chat
        .acp
        .pending_sign_in
        .insert("agent-1".into(), json!({ "kind": "browser", "url": URL }));
    s.chat
        .acp
        .auto_open_browser_url
        .insert("agent-1".into(), json!(URL));
    assert_eq!(s.agent_auth_due_opens(), vec![URL.to_owned()]);
    assert!(
        s.agent_auth_due_opens().is_empty(),
        "never twice for the same URL"
    );
    s.chat.acp.pending_sign_in.insert(
        "agent-1".into(),
        json!({ "kind": "browser", "url": "https://login.example/b" }),
    );
    s.chat
        .acp
        .auto_open_browser_url
        .insert("agent-1".into(), json!("https://login.example/b"));
    assert_eq!(
        s.agent_auth_due_opens(),
        vec!["https://login.example/b".to_owned()]
    );
    s.chat
        .acp
        .pending_sign_in
        .insert("agent-2".into(), json!({ "kind": "browser", "url": URL }));
    assert!(
        s.agent_auth_due_opens().is_empty(),
        "no grant, no auto-open"
    );
    // A device-code prompt in between forgets the mark, so the same URL opens again later.
    s.chat.acp.pending_sign_in.insert(
        "agent-1".into(),
        json!({ "kind": "elicitation", "requestId": "r", "url": URL, "message": "Sign in" }),
    );
    assert!(s.agent_auth_due_opens().is_empty());
    s.chat.acp.pending_sign_in.insert(
        "agent-1".into(),
        json!({ "kind": "browser", "url": "https://login.example/b" }),
    );
    assert_eq!(
        s.agent_auth_due_opens(),
        vec!["https://login.example/b".to_owned()]
    );
}

#[test]
fn the_desktop_dialog_drops_paste_back_for_an_agent_opened_url() {
    let mut s = loaded();
    s.chat
        .acp
        .agents
        .insert("agent-1".into(), json!({ "id": "agent-1" }));
    s.chat.acp.pending_sign_in.insert(
        "agent-1".into(),
        json!({ "kind": "browser", "url": URL, "agentOpened": true, "agentName": "Codex" }),
    );
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "open"), "Open stays as the fallback");
    assert!(!present(&rt, "redirect"), "no paste-back field");
    assert!(!present(&rt, "complete"), "no Complete sign-in");
    let mut s = loaded();
    s.chat
        .acp
        .pending_sign_in
        .insert("agent-1".into(), json!({ "kind": "browser", "url": URL }));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(
        present(&rt, "redirect") && present(&rt, "complete"),
        "a shim capture keeps paste-back"
    );
}
