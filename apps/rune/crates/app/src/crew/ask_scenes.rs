//! Requests that the crew's card can't answer, one beside a question, and one whose answer was lost,
//! for the snapshot runner.

use model::crew_requests::Act;
use serde_json::{json, Value};
use troupe_protocol::ws::WsError;

use super::approval_scenes::{chat_scene, request};
use super::approvals::ApprovalCall;
use crate::sync::CLOSED;
use crate::State;

/// `entry` with only the answers that its AI keeps for good, so the crew's card has no button for it.
pub(super) fn for_good(mut entry: Value) -> Value {
    entry["options"] = json!([
        {"optionId": "always", "name": "Allow in this chat", "kind": "allow_always"},
        {"optionId": "never", "name": "Never allow", "kind": "reject_always"}
    ]);
    entry
}

/// The chat brings `entry` itself, with the call and the AI's own answers.
pub(super) fn brought(s: &mut State, entry: &Value, raw: &Value) {
    let id = entry["requestId"].as_str().expect("an id");
    let prompt = json!({
        "requestId": id, "agentId": "assistant", "sessionId": entry["sessionId"], "options": entry["options"],
        "toolCall": {"toolCallId": format!("call-{id}"), "title": entry["title"], "rawInput": raw}
    });
    let prompt = serde_json::from_value(prompt).expect("scene permission");
    let prompts = &mut s.session.chat.acp.pending_permissions;
    prompts.insert(id.to_owned(), prompt);
}

/// `--scene crew-approval-own-answers`: Mia waits for two answers. The older one has only answers of
/// her AI's own, so the chat's prompt asks it first, and the card comes after it.
pub fn own_answers_scene(s: &mut State) {
    chat_scene(s);
    let sheet = "Read the order sheet of December";
    let sheet = request(
        "perm-sheet",
        "mia",
        "crew-mia",
        4,
        sheet,
        "mcp__sheets__read_range",
        "sheets",
        None,
        None,
    );
    let sheet = for_good(sheet);
    brought(s, &sheet, &json!({"range": "Orders!A1:F40"}));
    let reply = "Send the reply to Pak Budi";
    let reply = request(
        "perm-mia",
        "mia",
        "crew-mia",
        1,
        reply,
        "mcp__gmail__send_reply",
        "gmail",
        None,
        None,
    );
    let list = json!({"requests": [reply, sheet]});
    s.crew_ui.approvals.apply(&list).expect("scene requests");
}

/// `--scene code-crew-approval-own-answers`: the same in her chat in Code.
pub fn code_own_answers_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, own_answers_scene);
    s.show_home_chat_in_code("crew-mia");
}

/// A question that `chat` asks.
pub(super) fn questioned(s: &mut State, chat: &str) {
    let question = json!({
        "questionId": "q-asked", "agentId": "assistant", "sessionId": chat, "allowFreeText": true,
        "question": "Which photo goes with the post?",
        "options": [
            {"value": "bag", "label": "The bag on the counter"},
            {"value": "cup", "label": "The cup with the beans"}
        ]
    });
    let question = serde_json::from_value(question).expect("scene question");
    let questions = &mut s.session.chat.acp.pending_questions;
    questions.insert("q-asked".into(), question);
}

/// `--scene crew-work-question`: Raka's work in a group waits for an answer and for a yes. The
/// question stands where the message box would be, and the card over it.
pub fn work_question_scene(s: &mut State) {
    super::work_scenes::work_asked_scene(s);
    questioned(s, "shop-raka");
}

/// `--scene crew-approval-lost`: Mia may send without asking, and the link dropped on the press.
pub fn lost_scene(s: &mut State) {
    chat_scene(s);
    s.crew_approval_rule_toggle("perm-mia");
    s.crew_approval_act("perm-mia", Act::AllowAndRule);
    let error = WsError {
        code: CLOSED.into(),
        message: String::new(),
        details: None,
    };
    s.crew_approval_reply(ApprovalCall::Rule("perm-mia".into()), Err(error));
}
