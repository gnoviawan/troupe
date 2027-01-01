//! Snapshot scenes for a routine an app starts: each step of picking what to check, and an edit.

use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::about_state::AboutTab;
use super::app_source::{Picker, Place};
use super::routine_draft::{Draft, Start};
use super::routine_scenes::{routine, show};
use super::scenes::about_scene;
use crate::State;

pub(crate) fn apps() -> Value {
    json!({"apps": [
        {"serverId": "gmail", "name": "Gmail", "status": "ready", "notCheckable": 9, "tools": [
            {"name": "search_mail", "description": "Finds mail in a folder, newest first.", "inputSchema": {
                "type": "object", "required": ["folder"], "properties": {
                    "limit": {"type": "integer", "description": "The most mails to answer with."},
                    "folder": {"type": "string", "description": "The label or folder to look in, such as INBOX."},
                    "unread_only": {"type": "boolean"},
                    "category": {"enum": ["primary", "promotions", "updates"]},
                    "filter": {"type": "object", "description": "Anything else to match on."},
                },
            }},
            {"name": "list_labels", "description": "The labels of the mailbox.", "inputSchema": {"type": "object", "properties": {}}},
        ]},
        {"serverId": "shopee", "name": "Shopee Seller", "status": "sign_in_needed", "tools": [], "notCheckable": 0},
        {"serverId": "whatsapp", "name": "WhatsApp Business", "status": "unavailable", "tools": [], "notCheckable": 0},
        {"serverId": "xendit", "name": "Xendit", "status": "ready", "tools": [], "notCheckable": 6},
    ]})
}

pub(crate) fn sample() -> Value {
    let hour = 3_600_000;
    let now = crate::ids::day_start(crate::ids::now_ms()) as i64;
    let mail = |title: &str, hours: i64| json!({"title": title, "key": title, "at": now - hours * hour});
    json!({"lists": [{
        "items": "{{result.messages}}", "count": 12, "keys": ["{{item.id}}", "{{item.thread_id}}"],
        "times": ["{{item.received_at}}"],
        "preview": [
            mail("Is the Gayo back in stock?", 15), mail("Invoice for 12 kg of Toraja", 16),
            mail("Can you deliver on Saturday?", 18), mail("Order 1182: one bag arrived open", 39),
            mail("Wholesale prices for our café in Bandung, and a question about grind size", 40),
        ],
    }]})
}

/// Mia's Routines tab with a new routine open on "From an app".
fn open(s: &mut State, apps: Value) {
    about_scene(s);
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Routines);
    show(s, vec![]);
    s.new_routine("mia");
    let draft = dialog(s);
    draft.message = TextEdit::new("Sort the new mail, and tell me what needs an answer.");
    draft.message_changed();
    draft.set_start(Start::App);
    draft.event.picker.checks_read(Ok(apps));
}

fn dialog(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the scene opened it")
}

fn picker(s: &mut State) -> &mut Picker {
    &mut dialog(s).event.picker
}

/// The menu of apps: one ready, one to sign in to, one that did not answer, one with nothing safe.
pub fn pick_scene(s: &mut State) {
    open(s, apps());
    s.overlays.open("crew-source-app");
}

/// None of a member's apps has a tool that only reads.
pub fn none_scene(s: &mut State) {
    open(s, json!({"apps": [{"serverId": "xendit", "name": "Xendit", "status": "ready", "tools": [], "notCheckable": 6}]}));
}

/// The computer has an older Troupe, which lists no apps to look into.
pub fn older_scene(s: &mut State) {
    open(s, json!({"apps": []}));
    picker(s).checks_read(Err(WsError { code: "unsupported".into(), message: String::new(), details: None }));
}

pub fn sign_in_scene(s: &mut State) {
    open(s, apps());
    picker(s).pick_app("shopee");
}

/// More unfolded: what else the check can be told, with one value that does not fit.
pub fn details_scene(s: &mut State) {
    open(s, apps());
    let picker = picker(s);
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.more = true;
    picker.fill("folder", "INBOX");
    picker.fill("limit", "ten");
    if let Err(fault) = picker.source() {
        picker.refuse(fault);
    }
}

pub fn found_scene(s: &mut State) {
    open(s, apps());
    let picker = picker(s);
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    picker.sample_read(Ok(sample()));
}

/// A stored routine with More unfolded and another field for the arrival. It looks between two times in
/// another zone.
pub fn edit_scene(s: &mut State) {
    found_scene(s);
    let mut stored = routine("mail", "mia", "When a customer emails", "0 8 * * *", 0);
    stored["when"] = json!({
        "kind": "app_items", "server_id": "gmail", "tool": "search_mail",
        "arguments": [{"name": "folder", "value": "INBOX"}, {"name": "sort_order", "value": "newest"}],
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 420_000,
        "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jayapura"},
    });
    stored["whenLabel"] =
        json!("When Gmail has something new (search_mail), checked every 7m, 08:00 to 20:00 (Asia/Jayapura)");
    stored["upcoming"] = json!([]);
    show(s, vec![stored]);
    s.edit_routine("mail");
    let draft = dialog(s);
    draft.toggle_when();
    let picker = &mut draft.event.picker;
    picker.checks_read(Ok(apps()));
    picker.sample_read(Ok(sample()));
    picker.more = true;
    picker.pick_path(Place::Time, "{{item.received_at}}");
}
