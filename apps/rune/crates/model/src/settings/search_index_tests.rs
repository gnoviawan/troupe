//! The Rust indexes hold React's entries, in React's order, with React's words.

use super::{APP, PROJECT, app, project};
use crate::settings::search::{Entry, Runtime, search};

fn react_page_id(file: &str, name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../src/renderer/components/settings").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let rest = text.split(&format!("export const {name} = '")).nth(1).unwrap_or_else(|| panic!("{name}"));
    rest.split('\'').next().unwrap_or_default().to_owned()
}

/// `(categoryId, label, description, keywords)` of each entry in the TS array after `marker`.
fn react_entries(file: &str, marker: &str) -> Vec<(String, String, String, Vec<String>)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../src/renderer/pages").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let list = text.split(marker).nth(1).expect("the index");
    let list = list.split("\n]").next().expect("its end");
    let quoted = |s: &str| -> Vec<String> { s.split('\'').skip(1).step_by(2).map(str::to_owned).collect() };
    // A value is a quoted string (on its line or the next), `C['key']` from
    // `remote-access-copy.ts` (mirrored as `remote_access::copy`), `PRIVACY_COPY['key']` from
    // `privacy-copy.ts` (mirrored as `privacy::copy`), or one of their page ids.
    let field = |block: &str, name: &str| -> String {
        let Some(at) = block.find(name) else { return String::new() };
        let rest = block[at + name.len()..].trim_start();
        if let Some(key) = rest.strip_prefix("C['") {
            return crate::remote_access::copy(key.split('\'').next().unwrap_or_default()).to_owned();
        }
        if let Some(key) = rest.strip_prefix("PRIVACY_COPY['") {
            return crate::privacy::copy(key.split('\'').next().unwrap_or_default()).to_owned();
        }
        if rest.starts_with("REMOTE_ACCESS_PAGE_ID") {
            return react_page_id("remote-access/remote-access-copy.ts", "REMOTE_ACCESS_PAGE_ID");
        }
        if rest.starts_with("PRIVACY_PAGE_ID") {
            return react_page_id("privacy/privacy-copy.ts", "PRIVACY_PAGE_ID");
        }
        if !rest.starts_with('\'') {
            return String::new();
        }
        quoted(rest).into_iter().next().unwrap_or_default()
    };
    list.split("categoryId:")
        .skip(1)
        .map(|block| {
            let block = format!("categoryId:{block}");
            let keywords = block
                .split("keywords: [")
                .nth(1)
                .map(|k| quoted(k.split(']').next().unwrap_or_default()))
                .unwrap_or_default();
            (field(&block, "categoryId:"), field(&block, "label:"), field(&block, "description:"), keywords)
        })
        .collect()
}

fn ours(index: &[Entry]) -> Vec<(String, String, String, Vec<String>)> {
    index
        .iter()
        .map(|e| (e.page.to_owned(), e.label.to_owned(), e.description.to_owned(), e.keywords.iter().map(|k| (*k).to_owned()).collect()))
        .collect()
}

#[test]
fn the_app_index_is_reacts() {
    // React's Remote access page (#2852) is in: every row, Remote access included, matches.
    // Glass (#4118), skills called with `$` (#4221) and prompt suggestions (#3010) are Rune's
    // alone, so their rows are the only ones React lacks.
    let (own, shared): (Vec<_>, Vec<_>) = ours(&APP).into_iter().partition(|e| e.1.starts_with("Glass") || e.1 == "Call skills with $" || e.1 == "Show prompt suggestions" || e.1 == "Steer with Enter");
    assert_eq!(own.iter().map(|e| (e.0.as_str(), e.1.as_str())).collect::<Vec<_>>(), [("preferences", "Show prompt suggestions"), ("preferences", "Steer with Enter"), ("experimental", "Glass"), ("experimental", "Glass opacity"), ("experimental", "Call skills with $")]);
    assert_eq!(shared, react_entries("app-preferences/search-index.ts", "APP_PREF_SEARCH_INDEX: SettingsSearchEntry[] = ["));
}

#[test]
fn the_project_index_is_reacts() {
    assert_eq!(ours(&PROJECT), react_entries("project-settings/categories.tsx", "PROJECT_SETTINGS_SEARCH_INDEX: SettingsSearchEntry[] = ["));
}

#[test]
fn each_runtime_lists_only_the_rows_it_draws() {
    let labels = |web| app(web).into_iter().map(|e| e.label).collect::<Vec<_>>();
    let desktop = labels(false);
    let web = labels(true);
    for only_desktop in ["Check for updates", "Release channel", "Open links in", "Check for updates automatically", "Same Wi-Fi"] {
        assert!(desktop.contains(&only_desktop) && !web.contains(&only_desktop), "{only_desktop}");
    }
    for only_web in ["Server", "Who can connect", "Server version"] {
        assert!(web.contains(&only_web) && !desktop.contains(&only_web), "{only_web}");
    }
    // The terminal renderer is not drawn. The translucent sidebar is macOS desktop only.
    assert!(!desktop.contains(&"Renderer") && !web.contains(&"Renderer"));
    // Remote access draws every row on both clients (`settings_remote_access_view.rs`, #2840):
    // Tunnel address, Connect another device and Paired devices left About.
    for here in [
        "Remote access status",
        "Troupe Connect account",
        "Computer name",
        "Share this computer",
        "Let my devices make changes",
        "Devices",
        "Ask before a new device joins",
        "Add a device",
        "Your computers",
        "End-to-end encrypted only",
        "Web address",
        "Troupe Connect server",
        "Sign in with a GitHub token",
        "Downloaded repositories folder",
    ] {
        assert!(desktop.contains(&here) && web.contains(&here), "{here}");
    }
    for gone in ["Paired devices", "Connect another device", "Tunnel address", "Include this computer in Troupe Connect"] {
        assert!(!APP.iter().any(|e| e.label == gone), "{gone} left the index");
    }
    assert!(APP.iter().all(|e| e.page != "troupe-connect"), "the old page id is only an alias");
    assert!(!web.contains(&"Translucent sidebar"));
    assert!(super::listed(false, true).iter().any(|e| e.label == "Translucent sidebar"));
    assert!(!super::listed(false, false).iter().any(|e| e.label == "Translucent sidebar"));
    assert_eq!(cfg!(target_os = "macos"), desktop.contains(&"Translucent sidebar"));
    let drawn = APP.iter().filter(|e| e.runtime != Runtime::Unported).count();
    let hidden_here = usize::from(!cfg!(target_os = "macos"));
    assert_eq!(desktop.len() + web.iter().filter(|l| !desktop.contains(l)).count(), drawn - hidden_here);
    assert_eq!(project().len(), PROJECT.len());
}

#[test]
fn rows_inside_a_closed_disclosure_name_it() {
    let reveal = |label: &str| APP.iter().find(|e| e.label == label).and_then(|e| e.reveal);
    assert_eq!(reveal("Scrollback"), Some("terminal-advanced"));
    assert_eq!(reveal("Longest one answer"), Some("agents-limits"));
    assert_eq!(reveal("Font size"), None);
    assert_eq!(reveal("Troupe Connect server"), Some("remote-access-advanced"));
    // How devices connect moved into Remote access > Advanced (build contract 2026-12-18).
    assert_eq!(reveal("Web address"), Some("remote-access-advanced"));
    assert_eq!(reveal("Same Wi-Fi"), Some("remote-access-advanced"));
    assert_eq!(reveal("Let my devices make changes"), Some("remote-access-advanced"));
    assert_eq!(reveal("Ask before a new device joins"), None);
}

#[test]
fn font_finds_the_terminal_font_size_first() {
    let hits = search("font size", &app(true));
    assert_eq!((hits[0].entry.page, hits[0].entry.label), ("terminal", "Font size"));
}
