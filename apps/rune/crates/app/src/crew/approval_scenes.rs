//! Deterministic approval scenes for the snapshot runner (mockups 11, 14, 66).
use crate::State;
use model::crew_requests::Support;
use serde_json::{Value, json};

/// What the host keeps of a tool's arguments: field and text sizes, never the words.
const SHAPE: &str = r#"[{"fieldBytes":2,"value":"[text: 18 bytes]"},{"fieldBytes":7,"value":"[text: 16 bytes]"},{"fieldBytes":4,"value":"[text: 540 bytes]"},{"hidden":0}]"#;
const DRAFT: &str = "Halo Pak Budi,\n\nMaaf atas keterlambatannya. Pesanan sudah kami kirim ulang hari ini, dan ongkir untuk order berikutnya gratis.\n\nSalam,\nDina";

pub(super) fn request(id: &str, member: &str, session: &str, ago_min: u64, title: &str, tool: &str, server: &str, draft: Option<&str>, always: Option<&str>) -> Value {
    let now = crate::ids::now_ms() as u64;
    json!({
        "requestId": id, "agentId": "assistant", "sessionId": session, "memberId": member,
        "createdAt": now - ago_min * 60_000, "toolCallId": format!("call-{id}"), "kind": "other",
        "title": title, "toolName": tool, "mcpServer": server,
        "options": [
            {"optionId": "allow-always", "name": "Always allow", "kind": "allow_always"},
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
        ],
        "preview": SHAPE, "draft": draft, "alwaysAsks": always, "state": "pending", "answer": null
    })
}

pub(super) fn supported(s: &mut State) {
    let a = &mut s.crew_ui.approvals;
    a.rules = Support::Yes;
    a.edit = Support::Yes;
    a.set_always_asks(&json!([
        {"id":"payments","label":"Paying, refunding or making payment links"},
        {"id":"mass_messaging","label":"Messaging more than 10 people at once"},
        {"id":"delete","label":"Deleting email, chats or files"},
        {"id":"public_posting","label":"Posting publicly"}
    ]));
}

/// `--scene crew-today-waiting`: Today with three requests waiting on you.
pub fn today_waiting_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    s.crew.apply_watch(json!({
        "members": [
            {"id":"leo","name":"Leo","avatar":"leo","title":"Inbox","brain":{"agentId":"assistant"},"chatId":"crew-leo"},
            {"id":"raka","name":"Raka","avatar":"face2:2.1.0.1.3","title":"Instagram","brain":{"agentId":"assistant"},"chatId":"crew-raka"},
            {"id":"bima","name":"Bima","avatar":"face2:3.2.1.0.2","title":"Bookkeeping","brain":{"agentId":"assistant"},"chatId":"crew-bima"}
        ]
    })).expect("scene crew");
    supported(s);
    s.crew_ui.approvals.apply(&json!({"requests": [
        request("perm-bima", "bima", "crew-bima", 8, "Add 3 payments to the December sheet", "mcp__sheets__append_row", "sheets", None, None),
        request("perm-raka", "raka", "crew-raka", 20, "wants to post the weekend promo on Instagram", "mcp__instagram__publish_post", "instagram", None, Some("public_posting")),
        request("perm-leo", "leo", "crew-leo", 30, "Send the reply to Pak Budi from Toko Rasa", "mcp__gmail__send_reply", "gmail",
            Some("Halo Pak Budi, maaf atas keterlambatannya. Pesanan sudah kami kirim ulang hari ini. Salam, Dina"), None)
    ]})).expect("scene requests");
}

/// `--scene crew-approval-unseen`: Today's open card is one the host shows no words of, so its
/// first button opens the chat.
pub fn unseen_scene(s: &mut State) {
    today_waiting_scene(s);
    s.crew_ui.approval.expanded = Some("perm-raka".into());
}

/// Mia's chat, waiting on `entry`; `raw` is what the call carries, as the chat gets it.
pub(super) fn waiting(s: &mut State, entry: Value, raw: Option<Value>) {
    super::simple_scene(s);
    supported(s);
    pending(s, &entry, raw);
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
}

/// The same request as Mia's chat has it.
pub(super) fn pending(s: &mut State, entry: &Value, raw: Option<Value>) {
    let pending: model::acp::approvals::PendingPermission = serde_json::from_value(json!({
        "requestId": "perm-mia", "agentId": "assistant", "sessionId": "crew-mia",
        "options": entry["options"].clone(),
        "toolCall": {"toolCallId": "call-perm-mia", "title": entry["title"].clone(), "rawInput": raw}
    }))
    .expect("scene permission");
    s.session.chat.acp.pending_permissions.insert("perm-mia".into(), pending);
}

/// Mia's reply from her inbox.
fn reply(s: &mut State, title: &str, draft: Option<&str>, always: Option<&str>, raw: Option<Value>) {
    let entry = request("perm-mia", "mia", "crew-mia", 1, title, "mcp__gmail__send_reply", "gmail", draft, always);
    waiting(s, entry, raw);
}

/// `--scene crew-approval-chat`: the card in the transcript, with the draft it will send.
pub fn chat_scene(s: &mut State) {
    let raw = json!({"to": "budi@tokorasa.example", "subject": "Pesanan 1204 sudah dikirim ulang", "body": DRAFT});
    reply(s, "Send the reply to Pak Budi", Some(DRAFT), None, Some(raw));
}

/// `--scene crew-approval-sent`: the moment after Allow, before the host's list says so: the same
/// card in the same place, and it takes no second answer.
pub fn sent_scene(s: &mut State) {
    chat_scene(s);
    s.crew_approval_act("perm-mia", model::crew_requests::Act::Allow);
}

/// `--scene crew-approval-went`: the host has the yes, and Mia goes on. The card was higher than a
/// phone's view, and what came of it is in view.
pub fn went_scene(s: &mut State) {
    super::working_scene(s);
    let session = s.session.chat.acp.sessions.remove("crew-mia");
    chat_scene(s);
    s.session.chat.acp.sessions.extend(session.map(|session| ("crew-mia".to_owned(), session)));
    s.session.chat.acp.pending_permissions.clear();
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", Some(DRAFT), None);
    entry["state"] = json!("answered");
    entry["answer"] = json!({"optionId": "allow", "at": crate::ids::now_ms() as u64, "edited": false});
    s.crew_requests_watched(&json!({"requests": [entry]}));
    s.crew_ui.talk.steady.answered("crew-mia", 700.0);
}

/// `--scene crew-approval-shape`: the same request from an AI that does not say what is in it.
pub fn shape_scene(s: &mut State) {
    reply(s, "Send the reply to Pak Budi", None, None, None);
}

/// `--scene crew-approval-payment`: a request the host always asks about.
pub fn payment_scene(s: &mut State) {
    let raw = json!({"to": "budi@tokorasa.example", "subject": "Invoice 0412", "body": "Halo Pak Budi, berikut invoice 0412 sebesar Rp 1.250.000."});
    reply(s, "Send invoice 0412 to Pak Budi", None, Some("payments"), Some(raw));
}

/// `--scene crew-approval-edit`: the card with Edit open (mockup 14).
pub fn edit_scene(s: &mut State) {
    chat_scene(s);
    s.crew_approval_edit_open("perm-mia");
}

/// `--scene crew-approval-command`: a command with a long path in it.
pub fn command_scene(s: &mut State) {
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "python3 …", "Bash", "", None, None);
    entry["mcpServer"] = Value::Null;
    entry["kind"] = json!("execute");
    entry["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 96 bytes]"},{"fieldBytes":11,"value":"[text: 34 bytes]"},{"hidden":0}]"#);
    let command = "python3 scripts/export_orders.py --month 2026-12 --out exports/pesanan-desember-2026/toko-rasa-lengkap.csv";
    waiting(s, entry, Some(json!({"command": command, "description": "Export December's orders to a sheet"})));
}

/// `--scene crew-approval-many`: a message to more people than a card shows at once.
pub fn many_scene(s: &mut State) {
    let to: Vec<String> = (1..=46).map(|n| format!("pelanggan{n:02}@tokokita.example")).collect();
    let raw = json!({"to": to, "subject": "Diskon Gayo Wine hari Sabtu", "body": "Halo! Sabtu ini Gayo Wine diskon 20%, cuma 80 bag."});
    reply(s, "Send the newsletter to 46 regulars", None, Some("mass_messaging"), Some(raw));
}

/// `--scene crew-question`: a question in a teammate's chat that takes several answers, one longer
/// than a phone is wide.
pub fn question_scene(s: &mut State) {
    super::simple_scene(s);
    let question = json!({
        "questionId": "q-mia", "agentId": "assistant", "sessionId": "crew-mia", "multiSelect": true, "allowFreeText": true,
        "question": "Which of these may I promise Pak Budi?",
        "options": [
            {"value": "free", "label": "Free shipping on his next order"},
            {"value": "refund", "label": "A refund of the shipping he paid for the order that came too late"},
            {"value": "none", "label": "Only the apology"}
        ]
    });
    let question = serde_json::from_value(question).expect("scene question");
    s.session.chat.acp.pending_questions.insert("q-mia".into(), question);
    s.session.chat.reader.picks.toggle("q-mia", "free", true);
}
