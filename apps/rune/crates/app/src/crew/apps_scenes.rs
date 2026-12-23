//! Snapshot scenes for Crew Settings → Apps (mockups 44 and 07). Each is its own answer: nothing
//! is read from a host.

use model::crew::CrewPage;
use model::settings::mcp::Object;
use model::settings::mcp_catalog::{More, Results, Row, Search, saved_name};
use model::settings::mcp_install::{Filling, Flow, Probe, Target};
use rune::TextEdit;
use serde_json::{Value, json};

use super::apps::{SettingsPage, Tab};
use crate::State;
use crate::mcp_install::{For, INSTALL};

fn object(value: Value) -> Object {
    value.as_object().cloned().expect("a server object")
}

/// A server the catalog installed: the host saved it under a slug of its title.
fn server(id: &str, title: &str, enabled: bool) -> Object {
    let listed = format!("com.example/{id}");
    object(json!({"id": id, "name": saved_name(title, &listed), "type": "http", "url": format!("https://mcp.example.com/{id}"), "enabled": enabled,
        "catalog": {"source": "mcp-registry", "name": listed}}))
}

fn row(id: &str, title: &str, description: &str) -> Row {
    serde_json::from_value(json!({
        "name": format!("com.example/{id}"), "title": title, "description": description, "version": "1.0.0",
        "status": "active", "state": "installable", "defaultOption": {"kind": "remote", "index": 0}
    }))
    .expect("scene row")
}

fn results(query: &str, rows: Vec<Row>, total: u64) -> Results {
    Results { query: query.into(), rows, total, next_cursor: None, updated_at: Some("2026-12-22T08:00:00Z".into()), sample: false }
}

fn catalog() -> Vec<Row> {
    vec![
        row("gmail", "Gmail", "Read, label and send email"),
        row("whatsapp", "WhatsApp Business", "Chats, labels, broadcasts"),
        row("sheets", "Google Sheets", "Read and update sheets"),
        row("instagram", "Instagram", "Posts, stories, comments"),
        row("shopee", "Shopee Seller", "Orders, stock, chats"),
        row("xendit", "Xendit", "Invoices and payment links"),
        row("notion", "Notion", "Pages and databases"),
        row("calendar", "Google Calendar", "Events and reminders"),
        row("gobiz", "GoBiz", "GoFood orders and menu"),
    ]
}

/// Five apps, each with who uses it: the Installed list.
pub fn installed_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    s.crew.apply_watch(json!({
        "members": [
            {"id":"leo","name":"Leo","avatar":"face2:0.0.1.1.1","title":"Inbox","brain":{"agentId":"assistant"},"mcpServers":["gmail","calendar"]},
            {"id":"mia","name":"Mia","avatar":"face2:1.3.0.0.4","title":"Customer chat","brain":{"agentId":"assistant"},"mcpServers":["whatsapp","gmail"]},
            {"id":"raka","name":"Raka","avatar":"face2:2.6.0.0.3","title":"Instagram","brain":{"agentId":"assistant"},"mcpServers":["instagram"]},
            {"id":"bima","name":"Bima","avatar":"face2:3.1.0.2.0","title":"Bookkeeping","brain":{"agentId":"assistant"},"mcpServers":["sheets"]}
        ]
    })).expect("scene crew");
    s.crew.open_page(CrewPage::Settings);
    s.crew_apps.page = SettingsPage::Apps;
    let acp = &mut s.session.chat.acp;
    acp.mcp_servers = vec![
        server("gmail", "Gmail", true),
        server("whatsapp", "WhatsApp Business", true),
        server("sheets", "Google Sheets", true),
        server("instagram", "Instagram", false),
        server("calendar", "Google Calendar", true),
    ];
    acp.mcp_servers_loaded = true;
    for (id, status) in [("gmail", "connected"), ("whatsapp", "authRequired"), ("sheets", "connected"), ("calendar", "connected")] {
        acp.mcp_probe_status.insert(id.into(), json!(status));
    }
    acp.mcp_oauth_connected.insert("gmail".into(), json!(true));
    acp.mcp_tools.insert("gmail".into(), json!([{"name": "search"}, {"name": "send"}]));
    s.mcp_ui.probed = Some("gmail|whatsapp|sheets|instagram|calendar".into());
    s.mcp_ui.catalog.listed = catalog().into_iter().map(|r| (r.name.clone(), r)).collect();
    s.mcp_ui.catalog.search = Search::Ready { results: results("", catalog(), 1240), more: More::Idle };
}

pub fn all_scene(s: &mut State) {
    installed_scene(s);
    s.crew_apps.tab = Tab::All;
}

pub fn searching_scene(s: &mut State) {
    all_scene(s);
    s.mcp_ui.catalog.query = TextEdit::new("invoice");
    s.mcp_ui.catalog.search.search();
}

pub fn empty_scene(s: &mut State) {
    installed_scene(s);
    s.session.chat.acp.mcp_servers.clear();
}

pub fn failed_scene(s: &mut State) {
    all_scene(s);
    s.mcp_ui.catalog.search = Search::Failed;
}

pub fn sheet_scene(s: &mut State) {
    installed_scene(s);
    s.crew_apps.sheet = Some("gmail".into());
}

fn target() -> Target {
    Target::of(&row("xendit", "Xendit", "")).expect("an installable row")
}

/// The consent step, opened from Mia's Abilities.
pub fn connect_scene(s: &mut State) {
    all_scene(s);
    s.crew_apps.member = Some("mia".into());
    let filling = Filling::new(target(), json!({"fields": []})).expect("a form");
    let plan = json!({
        "planId": "plan-1", "name": "xendit", "launchDigest": "sha256:0c1d",
        "consentView": {
            "transport": "http", "url": "https://mcp.example.com/xendit", "argv": [], "env": [], "headers": [],
            "hostMounts": [], "warnings": ["sends-data-remote"],
            "provenance": {"namespace": {"kind": "domain", "domain": "example.com"}, "version": "1.0.0"}
        }
    });
    s.mcp_ui.install.who = For::Member("mia".into());
    s.mcp_ui.install.flow = Flow::Consent { filling, plan };
    s.overlays.open(INSTALL);
}

/// The last step from the Apps page: who can use it, nobody yet.
pub fn who_scene(s: &mut State) {
    all_scene(s);
    let app = server("xendit", "Xendit", true);
    s.session.chat.acp.mcp_servers.push(app.clone());
    s.mcp_ui.install.who = For::Crew;
    s.mcp_ui.install.flow = Flow::Done { target: target(), server: Value::Object(app), probe: Probe::Connected(6) };
    s.overlays.open(INSTALL);
}

/// One app waits on the browser, another says why its sign-in failed.
pub fn sign_in_scene(s: &mut State) {
    installed_scene(s);
    let acp = &mut s.session.chat.acp;
    acp.mcp_oauth_connecting.insert("whatsapp".into(), json!(true));
    acp.mcp_probe_status.insert("calendar".into(), json!("authRequired"));
    s.mcp_ui.sign_in_errors.insert("calendar".into(), "Sign-in was cancelled or denied by the authorization server.".into());
}
