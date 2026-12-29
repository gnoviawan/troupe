//! Requests as they are when something is missing, waiting or gone, for the snapshot runner.
use serde_json::{Value, json};

use super::approval_scenes::{chat_scene, many_scene, question_scene, request, today_waiting_scene, waiting};
use crate::State;

/// A letter longer than a card shows at once.
pub(super) const LETTER: &str = "Halo Pak Budi,\n\n\
    Maaf atas keterlambatan pesanan 1204. Paketnya tertahan dua hari di gudang kurir karena label alamatnya basah dan tidak terbaca.\n\n\
    Kami sudah mengirim ulang hari ini dengan layanan satu hari. Isinya empat kantong Gayo Wine dan dua kantong Toraja, disangrai kemarin sore.\n\n\
    Ongkir untuk order berikutnya kami tanggung. Pak Budi tidak perlu memasukkan kode apa pun, potongannya langsung muncul di invoice.\n\n\
    Kalau paketnya belum sampai besok siang, balas saja email ini. Saya yang akan menelepon kurirnya.\n\n\
    Salam,\nDina";

/// A command as the list has it: its first words, and how much there was.
fn command(id: &str, member: &str, session: &str) -> Value {
    let mut entry = request(id, member, session, 30, "python3 …", "Bash", "", None, None);
    entry["mcpServer"] = Value::Null;
    entry["kind"] = json!("execute");
    entry["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 96 bytes]"},{"fieldBytes":11,"value":"[text: 34 bytes]"},{"hidden":0}]"#);
    entry
}

/// `--scene crew-approval-command-today`: a command away from the chat that has all of it.
pub fn command_today_scene(s: &mut State) {
    today_waiting_scene(s);
    let entry = command("perm-bima", "bima", "crew-bima");
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
}

/// `--scene crew-group-command`: the same in a group's turn.
pub fn command_group_scene(s: &mut State) {
    super::room_scenes::group_approval_scene(s);
    let mut entry = command("perm-raka", "raka", "crew-raka");
    entry["turnId"] = json!("crew-t-raka");
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
}

/// `--scene crew-approval-two`: Mia waits for two answers in one chat. The older one is asked first.
pub fn two_scene(s: &mut State) {
    chat_scene(s);
    // Its id sorts before the other's.
    let newer = request("perm-invoice", "mia", "crew-mia", 0, "Send invoice 0412 to Bu Sari", "mcp__gmail__send_reply", "gmail", None, None);
    let older = request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", None, None);
    s.crew_ui.approvals.apply(&json!({"requests": [newer, older]})).expect("scene requests");
    let mut pending = s.session.chat.acp.pending_permissions["perm-mia"].clone();
    pending.request_id = "perm-invoice".into();
    let raw = json!({"toolCallId": "call-perm-invoice", "rawInput": {"to": "sari@tokosari.example", "subject": "Invoice 0412", "body": "Halo Bu Sari, berikut invoice 0412."}});
    pending.tool_call = raw.as_object().cloned();
    s.session.chat.acp.pending_permissions.insert("perm-invoice".into(), pending);
}

/// `--scene crew-approval-unread`: Leo sends mail without asking, but not before the person saw what
/// was written to him in Telegram.
pub fn unread_scene(s: &mut State) {
    today_waiting_scene(s);
    let mut entry = request("perm-leo", "leo", "crew-leo", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", Some("Halo Pak Budi, pesanan 1204 sudah dikirim ulang hari ini."), None);
    entry["unseen"] = json!({"memberId": "leo"});
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
    s.crew_ui.rooms.looks.told(&json!({"unseen": [{"memberId": "leo", "rev": 1}]}));
}

/// `--scene crew-approval-long`: the letter that is folded.
pub fn long_scene(s: &mut State) {
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", Some(LETTER), None);
    entry["preview"] = json!(r#"[{"fieldBytes":2,"value":"[text: 21 bytes]"},{"fieldBytes":7,"value":"[text: 31 bytes]"},{"fieldBytes":4,"value":"[text: 640 bytes]"},{"hidden":0}]"#);
    waiting(s, entry, Some(json!({"to": "budi@tokorasa.example", "subject": "Pesanan 1204 sudah dikirim ulang", "body": LETTER})));
}

/// `--scene crew-approval-comment`: the words of a comment, which stand on the card once.
pub fn comment_scene(s: &mut State) {
    let words = "Sudah dikirim ulang hari ini. Ongkir untuk order berikutnya gratis.";
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Comment on order 1204", "mcp__shop__add_comment", "shop", Some(words), None);
    entry["preview"] = json!(r#"[{"fieldBytes":5,"value":"[scalar]"},{"fieldBytes":7,"value":"[text: 67 bytes]"},{"hidden":0}]"#);
    waiting(s, entry, Some(json!({"order": 1204, "comment": words})));
}

/// `--scene crew-approval-gone`: the request ended while the person wrote their own version.
pub fn gone_scene(s: &mut State) {
    chat_scene(s);
    s.crew_approval_edit_open("perm-mia");
    let edit = s.crew_ui.approval.edits.get_mut("perm-mia").expect("the field");
    *edit = rune::TextEdit::new("Halo Pak Budi, pesanan sudah kami kirim ulang. Ongkir berikutnya gratis ya.");
    let host = crate::composer::Host::Chat("crew-mia".into());
    s.session.composer.saved.by_host.insert(host, Default::default());
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Send the reply to Pak Budi", "mcp__gmail__send_reply", "gmail", None, None);
    entry["state"] = json!("expired");
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    // With the request goes what the host said of the chat: nothing waits on the person now.
    s.rail.live.activity.replace(json!({"sessions": {}})).expect("scene activity");
    s.crew_requests_watched(&json!({"requests": [entry]}));
}

/// `--scene crew-question-explained`: a question whose answers each say what they mean.
pub fn question_explained_scene(s: &mut State) {
    super::simple_scene(s);
    let question = json!({
        "questionId": "q-mia", "agentId": "assistant", "sessionId": "crew-mia", "allowFreeText": true,
        "question": "How do we make it up to Pak Budi?",
        "options": [
            {"value": "a", "label": "Plan A", "description": "Free shipping on his next order. It costs about Rp 35.000."},
            {"value": "b", "label": "Plan B", "description": "Give back the shipping of the late order today, and send him nothing else."},
            {"value": "c", "label": "Only the apology"}
        ]
    });
    let question = serde_json::from_value(question).expect("scene question");
    s.session.chat.acp.pending_questions.insert("q-mia".into(), question);
}

/// `--scene crew-approval-many-light`: the light theme.
pub fn many_light_scene(s: &mut State) {
    many_scene(s);
    s.dark = false;
}

/// `--scene crew-question-light`: the light theme.
pub fn question_light_scene(s: &mut State) {
    question_scene(s);
    s.dark = false;
}
