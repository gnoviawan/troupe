//! Group conversation scenes for the snapshot runner.

use model::crew::{CrewPage, MemberChat};
use serde_json::{Value, json};

use super::handoffs::Of;
use super::rooms::RoomCall;
use crate::State;

#[path = "deciding_scenes.rs"]
pub mod deciding_scenes;
#[path = "group_card_scenes.rs"]
pub mod group_card_scenes;

/// 2026-12-19 10:02 UTC, when the shown conversations begin.
const START: i64 = 1_797_674_520_000;
const PROMO: &str = "@Nina weekend promo: 20% off Gayo Wine on Saturday. Post it, tell the regulars on WhatsApp, and check we have enough beans.";
const STOCK: &str = "14 kg of Gayo Wine roasted. That's about 90 bags of 150 g, so I'd cap the promo at 80. @Raka use 80 in the post, please.";

fn at(minutes: i64) -> i64 {
    START + minutes * 60_000
}

fn with(mut value: Value, fields: &Value) -> Value {
    for (key, field) in fields.as_object().expect("fields") {
        value[key] = field.clone();
    }
    value
}

pub(super) fn message(text: &str, mentions: &Value) -> Value {
    json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "groupId": "shop-team", "at": at(0), "text": text, "mentions": mentions})
}

/// A finished turn that answers the message; `fields` say what is different.
pub(super) fn turn(seq: i64, id: &str, name: &str, fields: &Value) -> Value {
    let member = name.to_lowercase();
    let turn = json!({
        "kind": "turn", "id": id, "seq": seq, "rev": seq, "groupId": "shop-team", "requestId": "m1",
        "memberId": member, "memberName": name, "cause": "message", "hop": 0, "hopCap": 3, "state": "done",
        "chatId": format!("crew-{member}"), "chatTurnId": format!("crew-{id}"),
        "createdAt": at(seq - 2), "startedAt": at(seq - 2), "finishedAt": at(seq - 2) + 41_000,
    });
    with(turn, fields)
}

/// What `from`, a (turn id, name), asked of `name`.
pub(super) fn asked(seq: i64, id: &str, from: (&str, &str), name: &str, title: &str, fields: &Value) -> Value {
    let hand_off = json!({
        "cause": "handoff", "hop": 1, "fromTurnId": from.0, "fromMemberId": from.1.to_lowercase(), "fromMemberName": from.1,
        "title": title, "ask": title,
    });
    turn(seq, id, name, &with(hand_off, fields))
}

/// Shop team's page with these entries.
pub(super) fn show(s: &mut State, entries: &[Value], running: u32) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.enter(CrewPage::Group { id: "shop-team".into() });
    s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": running, "lastAt": at(8)}], "handoffsRev": 1}));
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries, "hasMore": false, "canTakeBack": true}), false);
}

fn steps(s: &mut State, turn: &str, steps: &Value) {
    let call = RoomCall::Steps { group: "shop-team".into(), turn: turn.into(), rev: 0 };
    s.crew_room_reply(call, 0, Ok(Some(json!({"steps": steps}))));
}

/// One request of Raka's, made in his group turn.
fn requested(s: &mut State) {
    super::approval_scenes::supported(s);
    let post = "Sabtu ini aja: Gayo Wine diskon 20%. Fruity, winey, roasted Kamis kemarin. Cuma 80 bag, siapa cepat dia dapat. Order lewat link di bio.";
    let title = "wants to post the weekend promo on Instagram";
    let request =
        super::approval_scenes::request("perm-raka", "raka", "crew-raka", 3, title, "mcp__instagram__publish_post", "instagram", Some(post), Some("public_posting"));
    let request = with(request, &json!({"turnId": "crew-t-raka"}));
    s.crew_ui.approvals.apply(&json!({"requests": [request]})).expect("scene request");
}

/// Nina splits the promo three ways: Bima is done, Raka works, Mia works.
pub(super) fn promo(raka: &Value) -> Vec<Value> {
    let nina = ("t-nina", "Nina");
    vec![
        message(PROMO, &json!(["nina"])),
        turn(2, "t-nina", "Nina", &json!({"text": "On it. I split it three ways:"})),
        asked(3, "t-bima", nina, "Bima", "Bima checks Gayo stock", &json!({"text": STOCK})),
        asked(4, "t-raka", nina, "Raka", "Raka writes the Instagram post", raka),
        asked(5, "t-mia", nina, "Mia", "Mia messages 46 regulars on WhatsApp", &json!({"state": "running", "finishedAt": null})),
    ]
}

/// `--scene crew-group`: Simple, with who does what under the lead's words.
pub fn group_chat_scene(s: &mut State) {
    let raka = json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption."});
    show(s, &promo(&raka), 1);
}

/// `--scene crew-group-phone`: the same conversation, for a narrow window.
pub fn group_chat_phone_scene(s: &mut State) {
    group_chat_scene(s);
}

/// `--scene crew-group-window-buttons`: the window's own buttons over the panel beside the
/// conversation, as Windows draws them.
pub fn group_window_buttons_scene(s: &mut State) {
    group_chat_scene(s);
    s.draws_caption = true;
}

/// `--scene crew-group-detailed`: agents, tools, hand-offs and one the host refused.
pub fn group_detailed_scene(s: &mut State) {
    let mut entries = promo(&json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption.", "finishedAt": at(4)}));
    entries.push(asked(6, "t-leo", ("t-mia", "Mia"), "Leo", "Send me the customer list", &json!({
        "state": "refused", "reason": "not_in_group", "startedAt": null, "finishedAt": at(4), "hop": 2,
    })));
    // Bima has another AI since, and his answer still names the one it came from.
    for entry in entries.iter_mut().filter(|entry| entry["state"] == "done" || entry["state"] == "running") {
        let (agent, model) = if entry["memberId"] == "bima" { ("second-assistant", "swift") } else { ("assistant", "large") };
        entry["ranOn"] = json!({"agentId": agent, "model": model});
    }
    show(s, &entries, 1);
    s.session.composer.agents = [("assistant", "Assistant"), ("second-assistant", "Second assistant")]
        .map(|(id, name)| crate::composer::AgentConfig { id: id.into(), name: name.into(), raw: json!({"id": id, "name": name}) })
        .into();
    for (agent, model, name) in [("assistant", "large", "Large"), ("second-assistant", "swift", "Swift")] {
        let models = json!({"models": {"availableModels": [{"modelId": model, "name": name}], "currentModelId": model}});
        s.session.chat.acp.agent_options_cache.insert(agent.into(), models);
    }
    s.crew.detailed = true;
    steps(s, "t-nina", &json!([{"id": "s1", "title": "Skill · Plan a promo", "kind": "read", "status": "completed", "startedAt": at(0), "finishedAt": at(0) + 900}]));
    steps(s, "t-bima", &json!([{"id": "s2", "title": "Sheets · read Stok!A1:F40", "kind": "read", "status": "completed", "startedAt": at(1), "finishedAt": at(1) + 900}]));
    steps(s, "t-mia", &json!([{"id": "s3", "title": "WhatsApp · draft broadcast to label Regulars", "kind": "other", "status": "in_progress", "startedAt": at(3)}]));
}

/// `--scene crew-group-mention`: the @ menu over a half-written message.
pub fn group_mention_scene(s: &mut State) {
    group_chat_scene(s);
    s.crew_ui.rooms.group_mut("shop-team").draft.insert("@");
}

/// `--scene crew-group-limit`: three hand-offs in a circle, then the lead asks the person.
pub fn group_limit_scene(s: &mut State) {
    let entries = [
        message("Mia, tell the regulars about the Gayo Wine promo.", &json!(["mia"])),
        turn(2, "t-mia", "Mia", &json!({"text": "@Raka what's the final price after 20%?"})),
        asked(3, "t-raka", ("t-mia", "Mia"), "Raka", "What is the final price?", &json!({})),
        asked(4, "t-bima", ("t-raka", "Raka"), "Bima", "What does the sheet say?", &json!({"hop": 2})),
        asked(5, "t-raka-2", ("t-bima", "Bima"), "Raka", "Which price did you post?", &json!({"hop": 3})),
        turn(6, "t-cap", "Nina", &json!({
            "cause": "cap", "canContinue": true, "state": "running", "finishedAt": null,
            "text": "They kept passing the price around: Raka's post says **Rp 116.000**, Bima's sheet says Gayo Wine is **Rp 125.000**.",
            "question": {
                "questionId": "q1", "agentId": "assistant", "text": "Which price is right for 150 g?", "multiSelect": false, "allowFreeText": false,
                "options": [{"label": "Rp 145.000, so Rp 116.000 on promo"}, {"label": "Rp 125.000, so Rp 100.000 on promo"}],
            },
        })),
    ];
    show(s, &entries, 1);
}

/// `--scene crew-group-limit-phone`: the same limit, for a narrow window.
pub fn group_limit_phone_scene(s: &mut State) {
    group_limit_scene(s);
}

/// `--scene crew-group-approval`: Raka's request sits in his turn.
pub fn group_approval_scene(s: &mut State) {
    // The host sends a turn's text only once the turn has ended.
    let raka = json!({"state": "running", "finishedAt": null});
    show(s, &promo(&raka), 2);
    requested(s);
}

/// `--scene crew-group-waiting`: one member writes. The others wait: for Raka, who works in another
/// group, for Mia, who works where the reader is not told, and for one of six other jobs.
pub fn group_waiting_scene(s: &mut State) {
    let queued = |waits: Value| {
        let mut turn = json!({"state": "queued", "waiting": "busy", "startedAt": null, "finishedAt": null});
        turn["waitsFor"] = waits;
        turn
    };
    let mut full = queued(json!("host"));
    full["working"] = json!(6);
    let entries = [
        message("@Nina plan the week. @Raka draft one post. @Mia and @Bima, check it.", &json!(["nina", "raka", "mia", "bima"])),
        turn(2, "t-nina", "Nina", &json!({"state": "running", "finishedAt": null})),
        turn(3, "t-raka", "Raka", &queued(json!({"place": {"kind": "group", "id": "launch"}}))),
        turn(4, "t-mia", "Mia", &queued(json!({"place": null}))),
        turn(5, "t-bima", "Bima", &full),
    ];
    show(s, &entries, 1);
}

/// `--scene crew-group-waiting-answer`: Raka waits for the person's answer in another group, and Mia
/// for one in her own chat.
pub fn group_waiting_answer_scene(s: &mut State) {
    group_waiting_scene(s);
    let mut members = json!(s.crew.members);
    let raka = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "raka").expect("Raka");
    raka["chats"] = json!([{"chatId": "launch-raka", "place": {"kind": "group", "id": "launch"}, "ended": false}]);
    let groups = super::group_scenes::groups();
    s.crew.apply_watch(json!({"members": members, "groups": groups})).expect("scene crew");
    let mia = json!({
        "state": "queued", "waiting": "busy", "startedAt": null, "finishedAt": null, "waitsFor": {"place": {"kind": "personal"}},
    });
    let entries = [turn(6, "t-mia", "Mia", &mia)];
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries}), true);
    let waits = json!({"busy": true, "needsYou": true, "unread": false});
    s.rail.live.activity.replace(json!({"sessions": {"launch-raka": waits, "crew-mia": waits}})).expect("scene activity");
}

/// `--scene crew-group-waiting-apps`: Raka's connectors changed, and a command still runs in Raka's
/// chat for this group.
pub fn group_waiting_apps_scene(s: &mut State) {
    let raka = json!({
        "state": "queued", "waiting": "busy", "startedAt": null, "finishedAt": null,
        "waitsFor": {"place": {"kind": "group", "id": "shop-team"}}, "appsWait": true,
    });
    let entries = [message("@Raka draft one post.", &json!(["raka"])), turn(2, "t-raka", "Raka", &raka)];
    show(s, &entries, 1);
}

/// The words so far of turns that run, as the host sends them.
fn writing(s: &mut State, words: &[(&str, &str)]) {
    s.session.status = client::link::Status::Live;
    let live: Vec<Value> = words.iter().map(|(turn, text)| json!({"turnId": turn, "from": 0, "text": text})).collect();
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": [], "live": live}), true);
}

const WEEK: &str = "Here is the week so far:\n\n- **Monday** roast 14 kg of Gayo Wine\n- **Wednesday** post the weekend promo\n- **Friday** ";

/// `--scene crew-group-writing`: Bima answered, and Nina's answer grows below his.
pub fn group_writing_scene(s: &mut State) {
    let entries = [
        message("@Bima how much Gayo Wine is left? @Nina plan the week.", &json!(["bima", "nina"])),
        turn(2, "t-bima", "Bima", &json!({"text": STOCK})),
        turn(3, "t-nina", "Nina", &json!({"state": "running", "finishedAt": null})),
    ];
    show(s, &entries, 1);
    writing(s, &[("t-nina", WEEK)]);
}

/// `--scene crew-group-writing-two`: Nina and Raka write at once, and Mia has said nothing yet.
pub fn group_writing_two_scene(s: &mut State) {
    let runs = json!({"state": "running", "finishedAt": null});
    let entries = [
        message("@Nina plan the week. @Raka draft one post. @Mia answer the open chats.", &json!(["nina", "raka", "mia"])),
        turn(2, "t-nina", "Nina", &runs),
        turn(3, "t-raka", "Raka", &runs),
        turn(4, "t-mia", "Mia", &runs),
    ];
    show(s, &entries, 1);
    writing(s, &[("t-nina", WEEK), ("t-raka", "Sabtu ini aja: Gayo Wine diskon 20%. Fruity, winey, roasted Kamis ")]);
}

/// `--scene crew-group-writing-held`: Raka's request waits, so Nina's words stand still and Mia, who
/// began since, only says that she writes. Bima's words stopped coming before.
pub fn group_writing_held_scene(s: &mut State) {
    let runs = json!({"state": "running", "finishedAt": null});
    let entries = [
        message("@Nina plan the week. @Bima count the beans. @Raka draft one post. @Mia answer the open chats.", &json!(["nina", "bima", "raka", "mia"])),
        turn(2, "t-nina", "Nina", &runs),
        turn(3, "t-bima", "Bima", &runs),
        turn(4, "t-raka", "Raka", &runs),
        turn(5, "t-mia", "Mia", &runs),
    ];
    show(s, &entries, 4);
    writing(s, &[("t-bima", "The shelf is counted: 90 bags. Now the back room. ")]);
    s.crew_ui.rooms.group_mut("shop-team").fall_quiet();
    writing(s, &[("t-nina", WEEK)]);
    s.crew_ui.rooms.group_mut("shop-team").room.keep_words(true);
    writing(s, &[("t-mia", "The first two chats ")]);
    requested(s);
}

/// `--scene crew-group-failed`: the host stopped in the middle, and one more reason.
pub fn group_failed_scene(s: &mut State) {
    let entries = [
        message("@Raka draft one post. @Mia answer the open chats.", &json!(["raka", "mia"])),
        turn(2, "t-raka", "Raka", &json!({"state": "failed", "reason": "host_stopped"})),
        turn(3, "t-mia", "Mia", &json!({"state": "stopped", "text": "I answered two of five."})),
    ];
    show(s, &entries, 0);
}

/// `--scene crew-group-empty`: nobody has written yet.
pub fn group_empty_scene(s: &mut State) {
    show(s, &[], 0);
}

/// `--scene crew-group-unsupported`: a host without group conversations.
pub fn group_unsupported_scene(s: &mut State) {
    show(s, &[], 0);
    // It answers a watch it does not know with the crew.
    s.crew_room_watched("group:shop-team", &json!({"members": [], "groups": []}), false);
}

fn hand_offs(s: &mut State, rows: Vec<Value>) {
    let rows = rows.into_iter().map(|row| serde_json::from_value(row).expect("scene turn")).collect();
    s.crew_ui.hand_offs.fill(Of::Everyone, rows);
}

/// `--scene crew-chat-handoff`: Nina's own chat. Mia asked her something in Shop team and a group turn
/// of hers was split three ways: Simple has one line for both. What the person asked here went to
/// Bima, who still works on it.
pub fn chat_hand_offs_scene(s: &mut State) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.enter(CrewPage::Member { id: "nina".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "nina".into(), chat_id: "crew-nina".into() };
    s.session.chat.loaded.insert("crew-nina".into());
    let group = format!("Group · Shop team\n\n{PROMO}");
    let messages = [
        ("turn:crew-t-price", "user", "From Mia · Shop team\n\nThe final price\n\nWhat does Gayo Wine cost after 20%?"),
        ("a1", "agent", "Rp 116.000 for 150 g."),
        ("turn:crew-t-nina", "user", group.as_str()),
        ("a2", "agent", "On it. I split it three ways."),
        (
            "turn:crew-t-nina-2",
            "user",
            "Replies · Shop team\n\n- Bima: 14 kg roasted, about 90 bags.\n- Raka: The post is ready for Saturday 10:00.\n- Mia: Sent to 46 regulars.",
        ),
        ("a3", "agent", "The promo is ready: the post goes out on Saturday at 10:00, and 46 regulars know."),
        ("turn:invoice", "user", "Did Toko Rasa pay invoice 0412?"),
        ("a4", "agent", "Bima keeps the books, so I asked him."),
    ];
    let messages = messages.into_iter().enumerate().map(|(n, (id, role, words))| {
        let blocks = json!([{"type": "text", "text": words}]);
        let message = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": at(n as i64)});
        serde_json::from_value(message).expect("scene message")
    });
    s.session.chat.acp.messages.insert("crew-nina".into(), messages.collect());
    let promo = |seq, id, name, title| {
        let made = json!({"fromChatTurnId": "crew-t-nina", "createdAt": at(2) + 30_000, "startedAt": at(2) + 31_000, "finishedAt": at(3)});
        asked(seq, id, ("t-nina", "Nina"), name, title, &made)
    };
    let invoice = json!({
        "groupId": null, "requestId": "t-invoice", "fromTurnId": null, "fromChatTurnId": "invoice",
        "createdAt": at(6) + 30_000, "startedAt": at(6) + 31_000, "state": "running", "finishedAt": null,
    });
    let rows = vec![
        asked(6, "t-invoice", ("", "Nina"), "Bima", "Is invoice 0412 paid?", &invoice),
        promo(5, "t-mia", "Mia", "Tell the regulars on WhatsApp"),
        promo(4, "t-raka", "Raka", "Write the Instagram post"),
        promo(3, "t-bima", "Bima", "Check the Gayo stock"),
    ];
    hand_offs(s, rows);
    s.hand_offs_tick();
}

/// `--scene crew-chat-group-gone`: the same chat once Shop team was deleted. What was said there
/// stands here in full, because this is the only copy.
pub fn chat_group_gone_scene(s: &mut State) {
    chat_hand_offs_scene(s);
    s.crew.groups.retain(|group| group.id != "shop-team");
}

/// `--scene crew-chat-handoff-phone`: the same chat, for a narrow window.
pub fn chat_hand_offs_phone_scene(s: &mut State) {
    chat_hand_offs_scene(s);
}

/// `--scene crew-chat-handoff-detailed`: the same chat with the words of each post, and who was
/// asked before the words that came after it.
pub fn chat_hand_offs_detailed_scene(s: &mut State) {
    chat_hand_offs_scene(s);
    s.crew.detailed = true;
}

/// `--scene crew-activity-handoffs`: three jobs handed out, a circle that was stopped, and a
/// hand-off that failed, among the rest.
pub fn activity_hand_offs_scene(s: &mut State) {
    super::schedule_scenes::activity_scene(s);
    super::group_scenes::crew(s, super::group_scenes::groups());
    let made = |seq: i64, id: &str, from: (&str, &str), name: &str, title: &str, request: &str, fields: &Value| {
        let day = super::routine_scenes::today(20 + seq);
        let at = json!({"requestId": request, "createdAt": day, "startedAt": day, "finishedAt": day});
        with(asked(seq, id, from, name, title, &at), fields)
    };
    let (nina, promo) = (("t-nina", "Nina"), "Weekend promo");
    let mut rows = vec![
        made(1, "t-price-1", ("t-mia-0", "Mia"), "Raka", "What is the final price?", "m2", &json!({})),
        made(2, "t-price-2", ("t-price-1", "Raka"), "Bima", "What does the sheet say?", "m2", &json!({"hop": 2})),
        made(3, "t-price-3", ("t-price-2", "Bima"), "Raka", "Which price did you post?", "m2", &json!({"hop": 3})),
        turn(4, "t-cap", "Nina", &json!({
            "requestId": "m2", "cause": "cap", "hop": 3, "canContinue": true, "createdAt": super::routine_scenes::today(24),
        })),
        made(5, "t-stock", ("t-bima-0", "Bima"), "Leo", "The supplier's price list", "m3", &json!({
            "groupId": "month-end", "state": "failed", "reason": "host_stopped",
        })),
        made(6, "t-bima", nina, "Bima", promo, "m1", &json!({})),
        made(7, "t-raka", nina, "Raka", promo, "m1", &json!({})),
        made(8, "t-mia", nina, "Mia", promo, "m1", &json!({})),
    ];
    rows.reverse();
    hand_offs(s, rows);
    s.crew.enter(CrewPage::Activity);
}

/// `--scene crew-today-runs-failed`: what was handed on is read and today's runs are not, so there is
/// no number of what was done.
pub fn today_runs_failed_scene(s: &mut State) {
    activity_hand_offs_scene(s);
    s.crew_ui.routines.fail(super::routines::RunsOf::Today);
    s.crew.enter(CrewPage::Today);
}
