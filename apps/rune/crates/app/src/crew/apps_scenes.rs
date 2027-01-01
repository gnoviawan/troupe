//! Snapshot scenes for Crew Settings → Apps (mockups 44 and 07). Each is its own answer: nothing
//! is read from a host.

use model::crew::CrewPage;
use model::crew_apps::SHELF;
use model::settings::mcp::Object;
use model::settings::mcp_catalog::{More, Results, Row, Search, saved_name};
use model::settings::mcp_install::{Filling, Flow, Probe, Target};
use rune::TextEdit;
use serde_json::{Value, json};

use super::apps::{Asking, SettingsPage, Tab};
use super::routine_scenes::{routine, show};
use crate::State;
use crate::mcp_install::{For, INSTALL};

const UPDATED: &str = "2026-12-22T08:00:00Z";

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

/// An app that needs a program this computer does not have.
fn not_here(id: &str, title: &str, description: &str) -> Row {
    Row { state: "needs-runtime".into(), ..row(id, title, description) }
}

fn results(query: &str, rows: Vec<Row>, total: u64) -> Results {
    Results { query: query.into(), rows, total, next_cursor: None, updated_at: Some(UPDATED.into()), sample: false }
}

/// An app of the shelf as the catalog lists it, under its maker's own name.
fn shelf_row(listing: &str, title: &str, line: &str) -> Row {
    Row { name: listing.into(), ..row("", &format!("{title} MCP"), line) }
}

fn catalog() -> Vec<Row> {
    vec![
        row("gmail", "Gmail", "Read, label and send email"),
        row("whatsapp", "WhatsApp Business", "Chats, labels, broadcasts"),
        row("sheets", "Google Sheets", "Read and update sheets"),
        row("instagram", "Instagram", "Posts, stories, comments"),
        row("shopee", "Shopee Seller", "Orders, stock, chats"),
        row("xendit", "Xendit", "Invoices and payment links"),
        row("mailchimp", "Mailchimp", "Newsletters and audiences"),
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
    s.crew.enter(CrewPage::Settings);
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
    shelf_is_here(s);
}

/// The whole catalog is on this computer, with every app of the shelf in it.
pub(super) fn shelf_is_here(s: &mut State) {
    s.mcp_ui.catalog.search = Search::Ready { results: results("", catalog(), 1240), more: More::Idle };
    let shelf = &mut s.crew_apps.shelf;
    shelf.rows = SHELF.iter().map(|app| (app.listing.to_owned(), shelf_row(app.listing, app.title, app.line))).collect();
    shelf.asked = Some(UPDATED.into());
}

pub fn all_scene(s: &mut State) {
    installed_scene(s);
    s.crew_apps.tab = Tab::All;
}

/// `--scene crew-apps-all-light`: the same in light mode.
pub fn all_light_scene(s: &mut State) {
    all_scene(s);
    s.dark = false;
}

/// The end of the list: what does not run here is one line.
pub fn hidden_scene(s: &mut State) {
    all_scene(s);
    let mut rows = catalog();
    rows.push(not_here("odoo", "Odoo", "Stock, invoices and orders"));
    s.mcp_ui.catalog.search = Search::Ready { results: results("", rows, 21), more: More::Idle };
}

/// A search that finds the app that reaches Gmail, and the one named like it.
pub fn found_scene(s: &mut State) {
    all_scene(s);
    s.session.chat.acp.mcp_servers.clear();
    s.mcp_ui.catalog.query = TextEdit::new("gmail");
    let rows = vec![row("gmail", "Gmail MCP Server", "Read, label and send email"), not_here("gmail-files", "Gmail Files", "Save attachments to a folder")];
    s.mcp_ui.catalog.search = Search::Ready { results: results("gmail", rows, 2), more: More::Idle };
}

pub fn nothing_scene(s: &mut State) {
    all_scene(s);
    s.mcp_ui.catalog.query = TextEdit::new("kasir pintar");
    s.mcp_ui.catalog.search = Search::Ready { results: results("kasir pintar", Vec::new(), 0), more: More::Idle };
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

/// Routines of Mia that check Gmail, and one that checks no app.
pub(crate) fn checks_gmail(s: &mut State, names: &[&str]) {
    let mut routines = vec![routine("sweep", "mia", "Morning inbox sweep", "0 8 * * *", 1)];
    for name in names {
        let mut checks = routine(name, "mia", name, "", 1);
        checks["when"] = json!({"kind": "app_items", "server_id": "gmail", "tool": "search", "arguments": [], "items": "{{result.items}}", "key": "{{item.id}}"});
        routines.push(checks);
    }
    show(s, routines);
}

/// What Remove asks, and what Sign out asks: both name who loses the app.
pub fn remove_scene(s: &mut State) {
    sheet_scene(s);
    checks_gmail(s, &["When a customer writes"]);
    s.crew_apps.asking = Some(Asking::Remove);
}

pub fn sign_out_scene(s: &mut State) {
    sheet_scene(s);
    checks_gmail(s, &["When a customer writes", "New orders"]);
    s.crew_apps.asking = Some(Asking::SignOut);
}

/// A sign-in that did not work, with the technical reason open under Details.
pub fn sheet_refused_scene(s: &mut State) {
    sign_in_scene(s);
    s.crew_apps.sheet = Some("calendar".into());
    s.set_details("problem calendar", true);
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

/// Zapier's consent over first run's last step.
pub(super) fn connect_from_first_run(s: &mut State) {
    let zapier = shelf_row("com.zapier/mcp", "Zapier", "");
    let mut target = Target::of(&zapier).expect("an installable row");
    target.title = "Zapier".into();
    let filling = Filling::new(target, json!({"fields": []})).expect("a form");
    let plan = json!({
        "planId": "plan-2", "name": "zapier", "launchDigest": "sha256:9f2e",
        "consentView": {
            "transport": "http", "url": "https://mcp.zapier.com/api/mcp", "argv": [], "env": [], "headers": [],
            "hostMounts": [], "warnings": ["sends-data-remote"],
            "provenance": {"namespace": {"kind": "domain", "domain": "zapier.com"}, "version": "1.0.0"}
        }
    });
    s.mcp_ui.install.who = For::Crew;
    s.mcp_ui.install.flow = Flow::Consent { filling, plan };
    s.overlays.open(INSTALL);
}

/// An app of the shelf as the computer keeps it once it is in.
pub(super) fn from_the_shelf(id: &str, listing: &str, title: &str) -> Object {
    let mut app = server(id, title, true);
    app.insert("catalog".into(), json!({"source": "mcp-registry", "name": listing, "title": title}));
    app
}

/// The same with the whole review open.
pub fn connect_details_scene(s: &mut State) {
    connect_scene(s);
    s.set_details("plan plan-1", true);
}

/// The last step from the Apps page: who can use it. Bima does the books, so he is on.
pub fn who_scene(s: &mut State) {
    all_scene(s);
    let listing = "com.stripe/mcp";
    let app = from_the_shelf("stripe", listing, "Stripe");
    s.session.chat.acp.mcp_servers.push(app.clone());
    let mut target = Target::of(&shelf_row(listing, "Stripe", "")).expect("an installable row");
    target.title = "Stripe".into();
    s.mcp_ui.install.who = For::Crew;
    s.mcp_ui.install.flow = Flow::Done { target, server: Value::Object(app), probe: Probe::Connected(6) };
    s.overlays.open(INSTALL);
}

/// The computer went away before it could ask the new app anything.
pub fn away_scene(s: &mut State) {
    who_scene(s);
    if let Flow::Done { probe, .. } = &mut s.mcp_ui.install.flow {
        *probe = Probe::Disconnected(Some("network error: failed to fetch".into()));
    }
    s.mcp_ui.unasked.insert("stripe".into());
}

pub fn away_light_scene(s: &mut State) {
    away_scene(s);
    s.dark = false;
}

/// The same with two on "Without asking": Bima, who is on, and Leo, who is not.
pub fn who_free_scene(s: &mut State) {
    who_scene(s);
    for m in s.crew.members.iter_mut().filter(|m| m.id == "bima" || m.id == "leo") {
        m.rest.insert("approvals".into(), json!("allowAll"));
    }
}

/// The same with nobody on: Done waits, and "Do it later" does not.
pub fn who_nobody_scene(s: &mut State) {
    who_scene(s);
    s.crew_apps.picks = Some(Default::default());
}

/// One app waits on the browser, another says why its sign-in failed.
pub fn sign_in_scene(s: &mut State) {
    installed_scene(s);
    let acp = &mut s.session.chat.acp;
    acp.mcp_oauth_connecting.insert("whatsapp".into(), json!(true));
    acp.mcp_probe_status.insert("calendar".into(), json!("authRequired"));
    s.mcp_ui.sign_in_errors.insert("calendar".into(), "Sign-in was cancelled or denied by the authorization server.".into());
}
