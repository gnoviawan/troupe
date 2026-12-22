//! Deterministic approval scenes for the snapshot runner (mockups 11, 14, 66).
use crate::State;
use model::crew_requests::Support;
use serde_json::{Value, json};

fn request(id: &str, member: &str, session: &str, ago_min: u64, title: &str, tool: &str, server: &str, preview: &str) -> Value {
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
        "preview": preview, "state": "pending", "answer": null
    })
}

fn supported(s: &mut State) {
    let a = &mut s.crew_ui.approvals;
    a.rules = Support::Yes;
    a.edit = Support::Yes;
    a.set_always_asks(&json!([
        {"id":"payments","label":"Paying, refunding or making payment links"},
        {"id":"delete","label":"Deleting email, chats or files"}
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
        request("perm-bima", "bima", "crew-bima", 30, "found Rp 1.250.000 paid with no invoice", "mcp__sheets__append_row", "sheets", ""),
        request("perm-raka", "raka", "crew-raka", 20, "wants to post the weekend promo on Instagram", "mcp__instagram__publish_post", "instagram", ""),
        request("perm-leo", "leo", "crew-leo", 8, "Pak Budi from Toko Rasa asked why the order is late. I wrote him a reply.", "mcp__gmail__send_reply", "gmail",
            "Halo Pak Budi, maaf atas keterlambatannya. Pesanan sudah kami kirim ulang hari ini. Salam, Dina")
    ]})).expect("scene requests");
}

/// `--scene crew-approval-chat`: a member chat whose request waits in the approval card.
pub fn chat_scene(s: &mut State) {
    super::simple_scene(s);
    supported(s);
    s.crew_ui.approvals.apply(&json!({"requests": [
        request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail",
            "Halo Pak Budi,\n\nMaaf atas keterlambatannya. Pesanan sudah kami kirim ulang hari ini, dan ongkir untuk order berikutnya gratis.\n\nSalam,\nDina")
    ]})).expect("scene requests");
    let pending: model::acp::approvals::PendingPermission = serde_json::from_value(json!({
        "requestId": "perm-mia", "agentId": "assistant", "sessionId": "crew-mia",
        "options": [
            {"optionId": "allow-always", "name": "Always allow", "kind": "allow_always"},
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
        ],
        "toolCall": {"toolCallId": "call-perm-mia", "title": "Send the reply to Pak Budi"}
    }))
    .expect("scene permission");
    s.session.chat.acp.pending_permissions.insert("perm-mia".into(), pending);
}

/// `--scene crew-approval-edit`: the same card with Edit open (mockup 14).
pub fn edit_scene(s: &mut State) {
    chat_scene(s);
    s.crew_approval_edit_open("perm-mia");
}
