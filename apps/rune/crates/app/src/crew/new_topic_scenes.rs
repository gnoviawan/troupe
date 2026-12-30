//! Scenes of a new topic for the snapshot runner: the strip over the words in the box, the line where a
//! topic began, a talk of several topics, and the offer in a talk that got long. In a teammate's own chat
//! and in a group, in Crew and in Code.

use model::crew::{CrewPage, MemberChat};
use serde_json::{Value, json};

use super::code_scenes::group_tab;
use super::room_scenes::{message, show, turn};
use super::routine_scenes::today;
use super::via_scenes::chat_tab;
use crate::State;
use crate::composer::Host;

const CHAT: &str = "crew-raka";
const GROUP: &str = "shop-team";
const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const NEXT: &str = "What do we say about the new Toraja beans?";

/// One message: whose it is, what it says, and when.
type Said = (&'static str, &'static str, i64);

const PHOTO: [Said; 4] = [
    ("user", "Which photo goes with the Saturday post?", 0),
    ("agent", "The one with the Gayo Wine bags on the counter. It shows the new label.", 1),
    ("user", "Good. Post it at ten.", 3),
    ("agent", "It goes out on Saturday at 10:00.", 4),
];
const BEANS: [Said; 2] = [
    ("user", NEXT, 0),
    ("agent", "That they are washed, from one farm, and taste of **dark chocolate and clove**. I'd post them next to the Gayo Wine, so people can compare.", 1),
];
const RAIN: [Said; 2] = [
    ("user", "It rains all week. Any idea for that?", 0),
    ("agent", "\"Rainy day, second cup free\" from 14:00 to 16:00. The shop is empty then, and a cup costs us Rp 4.000.", 1),
];

/// Raka's chat, where each topic is a chat of its own: what was said in it, and when it began.
fn chat(s: &mut State, topics: &[(&[Said], i64)], is_long: bool) {
    let id = |n: usize| if n + 1 == topics.len() { CHAT.to_owned() } else { format!("{CHAT}-{}", n + 1) };
    super::via_scenes::chat(s, &[]);
    let (mut messages, mut lines, mut seq) = (Vec::new(), Vec::new(), 0);
    for (n, (said, began)) in topics.iter().enumerate() {
        let own = id(n);
        let kept = |row: String| if own == CHAT { row } else { format!("switch-splice:{own}:{row}") };
        for (at, (role, words, minute)) in said.iter().enumerate() {
            seq += 1;
            let row = if *role == "user" { format!("turn:u{at}") } else { format!("a{at}") };
            let blocks = json!([{"type": "text", "text": words}]);
            let row = json!({"id": kept(row), "role": role, "blocks": blocks, "streaming": false, "timestamp": began + minute * MINUTE, "seq": seq});
            messages.push(serde_json::from_value(row).expect("scene message"));
        }
        if let Some((_, next)) = topics.get(n + 1) {
            seq += 1;
            lines.push(json!({
                "id": kept("switch:seq-9".to_owned()), "seq": seq, "timestamp": next, "newSessionId": id(n + 1),
                "fromConfigId": "assistant", "toConfigId": "assistant", "summaryText": "",
            }));
        }
    }
    s.session.chat.acp.messages.insert(CHAT.into(), messages);
    s.session.chat.acp.agent_switches.insert(CHAT.into(), lines);

    let place = json!({"kind": "personal"});
    let rows = (0..topics.len()).map(|n| {
        let is_now = n + 1 == topics.len();
        json!({"chatId": id(n), "place": place, "ended": !is_now, "newTopic": !is_now, "isLong": is_now && is_long})
    });
    let mut crew = json!({"members": s.crew.members, "groups": super::group_scenes::groups(), "takesNewTopic": true});
    let members = crew["members"].as_array_mut().expect("scene crew");
    members.iter_mut().find(|m| m["id"] == "raka").expect("Raka")["chats"] = rows.collect();
    s.crew.apply_watch(crew).expect("scene crew");
    s.crew.enter(CrewPage::Member { id: "raka".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "raka".into(), chat_id: CHAT.into() };
}

fn earlier_today() -> i64 {
    crate::ids::now_ms() as i64 - 12 * MINUTE
}

fn write(s: &mut State, words: &str) {
    let draft = s.draft_mut(&Host::Chat(CHAT.into()));
    draft.new_topic = true;
    draft.edit.insert(words);
}

/// `--scene crew-topic`: the next message in Raka's chat begins a new topic, and it is half written.
pub fn chat_scene(s: &mut State) {
    chat(s, &[(&PHOTO, earlier_today())], false);
    write(s, NEXT);
}

/// `--scene crew-topic-light`.
pub fn chat_light_scene(s: &mut State) {
    chat_scene(s);
    s.dark = false;
}

/// `--scene code-crew-topic`: the same chat as a tab in Code.
pub fn code_chat_scene(s: &mut State) {
    chat_tab(s, chat_scene);
}

/// `--scene crew-topic-waits`: Raka still answers, so Send is Stop and the strip says what helps.
pub fn waits_scene(s: &mut State) {
    chat(s, &[(&PHOTO[..3], earlier_today())], false);
    let raka = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn:u2"});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(raka).expect("scene session"));
    write(s, NEXT);
}

/// `--scene crew-topic-refused`: the computer could not begin it. The words stay, and Send tries again.
pub fn refused_scene(s: &mut State) {
    chat_scene(s);
    s.stays_here(CHAT, "Claude did not start. Try again.".to_owned(), true);
}

/// `--scene code-crew-topic-refused`.
pub fn code_refused_scene(s: &mut State) {
    code_chat_scene(s);
    s.stays_here(CHAT, "Claude did not start. Try again.".to_owned(), true);
}

/// `--scene code-crew-topic-away`: the link was made anew, and the crew is not read again yet.
pub fn code_away_scene(s: &mut State) {
    code_chat_scene(s);
    s.crew.relink("this computer");
}

/// `--scene crew-topic-reply`: the words begin a new topic and answer a message of the old one.
pub fn reply_scene(s: &mut State) {
    chat_scene(s);
    let to = s.said_by(CHAT, "a1").expect("Raka's message");
    s.draft_mut(&Host::Chat(CHAT.into())).reply = Some(to.quote);
}

/// `--scene code-crew-topic-reply`.
pub fn code_reply_scene(s: &mut State) {
    chat_tab(s, reply_scene);
}

/// `--scene crew-topic-add`: "New topic" in the "+" of the box.
pub fn add_scene(s: &mut State) {
    chat(s, &[(&PHOTO, earlier_today())], false);
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).add_open = true;
    s.open_add_sheet(&host);
}

/// `--scene code-crew-topic-add`: Code's "+", which has more.
pub fn code_add_scene(s: &mut State) {
    chat_tab(s, add_scene);
}

/// `--scene crew-topics`: three topics in Raka's chat, the last one of now.
pub fn topics_scene(s: &mut State) {
    let yesterday = today(-9 * 60 * MINUTE);
    chat(s, &[(&PHOTO, yesterday), (&BEANS, yesterday + 95 * MINUTE), (&RAIN, earlier_today())], false);
}

/// `--scene crew-topics-light`.
pub fn topics_light_scene(s: &mut State) {
    topics_scene(s);
    s.dark = false;
}

/// `--scene code-crew-topics`.
pub fn code_topics_scene(s: &mut State) {
    chat_tab(s, topics_scene);
}

/// `--scene crew-topic-new`: the topic just began, and nobody answered yet.
pub fn new_scene(s: &mut State) {
    let now = crate::ids::now_ms() as i64;
    chat(s, &[(&PHOTO, earlier_today()), (&BEANS[..1], now - 4_000)], false);
    let raka = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn:u0"});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(raka).expect("scene session"));
}

/// `--scene crew-topic-left`: Raka's chat had crashed with a message waiting, and then a new topic began.
/// That message stays for the person to decide, and another one waits for the answer.
pub fn left_scene(s: &mut State) {
    new_scene(s);
    let waits = |id: &str, words: &str| json!({"id": id, "blocks": [{"type": "text", "text": words}]});
    let acp = &mut s.session.chat.acp;
    acp.prompt_queues.insert(CHAT.into(), vec![waits("q1", "And use the photo with Rina for Sunday.")]);
    acp.leave_queue_to_person(CHAT);
    acp.prompt_queues.entry(CHAT.into()).or_default().push(waits("q2", "Keep it under fifty words."));
    s.draft_mut(&Host::Chat(CHAT.into())).queue_toggled = false;
}

/// `--scene code-crew-topic-left`.
pub fn code_left_scene(s: &mut State) {
    chat_tab(s, left_scene);
}

/// `--scene crew-long-talk`: the talk got long, and nobody wrote for two days.
pub fn long_scene(s: &mut State) {
    chat(s, &[(&PHOTO, today(-2 * DAY + 10 * 60 * MINUTE))], true);
}

/// `--scene crew-long-talk-light`.
pub fn long_light_scene(s: &mut State) {
    long_scene(s);
    s.dark = false;
}

/// `--scene code-crew-long-talk`.
pub fn code_long_scene(s: &mut State) {
    chat_tab(s, long_scene);
}

/// Shop team after Saturday is settled, and with the topic that came after it when `next`.
fn group(s: &mut State, next: bool) {
    let mut entries = vec![
        message("@Nina what is still open for Saturday?", &json!(["nina"])),
        turn(2, "t-open", "Nina", &json!({"text": "Only the hour of the post. @Raka, ten or eleven?"})),
        turn(3, "t-post", "Raka", &json!({"text": "Ten. Most of our regulars look at Instagram before noon."})),
    ];
    if next {
        let mut began = message("@Bima what did the rain cost us this week?", &json!(["bima"]));
        let at = began["at"].as_i64().expect("scene time") + 6 * MINUTE;
        for (field, value) in [("id", json!("m2")), ("seq", json!(4)), ("rev", json!(4)), ("at", json!(at)), ("newTopic", json!(true))] {
            began[field] = value;
        }
        entries.push(began);
        entries.push(turn(8, "t-rain", "Bima", &json!({"requestId": "m2", "text": "About Rp 1.900.000. Tuesday and Wednesday were a third under a normal day."})));
    }
    show(s, &entries, 0);
    s.crew_ui.rooms.group_mut(GROUP).room.takes_new_topic = true;
}

/// `--scene crew-group-topic`: the next message to Shop team begins a new topic.
pub fn group_scene(s: &mut State) {
    group(s, false);
    let room = s.crew_ui.rooms.group_mut(GROUP);
    room.new_topic = true;
    room.draft.insert("What did the rain cost us this week?");
}

/// `--scene code-crew-group-topic`.
pub fn code_group_scene(s: &mut State) {
    group_tab(s, group_scene);
}

/// `--scene crew-group-topics`: it went out, and Bima answered.
pub fn group_topics_scene(s: &mut State) {
    group(s, true);
}

/// `--scene crew-group-topics-light`.
pub fn group_topics_light_scene(s: &mut State) {
    group_topics_scene(s);
    s.dark = false;
}

/// `--scene code-crew-group-topics`.
pub fn code_group_topics_scene(s: &mut State) {
    group_tab(s, group_topics_scene);
}

/// The new topic is for Raka, whose turn before it is not over: `old` says what it still does.
fn group_waits(s: &mut State, old: &Value) {
    let mut ends = json!({"state": "running", "finishedAt": null, "chatId": "crew-shop-raka"});
    ends.as_object_mut().expect("scene turn").extend(old.as_object().expect("scene turn").clone());
    let mut began = message("@Raka what do we post when it rains?", &json!(["raka"]));
    let at = began["at"].as_i64().expect("scene time") + 6 * MINUTE;
    for (field, value) in [("id", json!("m2")), ("seq", json!(3)), ("rev", json!(3)), ("at", json!(at)), ("newTopic", json!(true))] {
        began[field] = value;
    }
    let waits = json!({
        "requestId": "m2", "state": "queued", "waiting": "busy", "waitsFor": {"place": {"kind": "group", "id": GROUP}},
        "startedAt": null, "chatId": null, "chatTurnId": null, "finishedAt": null,
    });
    let entries = [message("@Raka which photo goes with the Saturday post?", &json!(["raka"])), turn(2, "t-photo", "Raka", &ends), began, turn(4, "t-rain", "Raka", &waits)];
    show(s, &entries, 1);
    s.crew_ui.rooms.group_mut(GROUP).room.takes_new_topic = true;
}

/// `--scene crew-group-topic-waits`: Raka still works on what came before the new topic.
pub fn group_waits_scene(s: &mut State) {
    group_waits(s, &json!({}));
}

/// `--scene code-crew-group-topic-waits`.
pub fn code_group_waits_scene(s: &mut State) {
    group_tab(s, group_waits_scene);
}

/// `--scene crew-group-topic-asks`: Raka asked something before the new topic, and that is still open.
pub fn group_asks_scene(s: &mut State) {
    let question = json!({
        "questionId": "q1", "agentId": "assistant", "text": "Which one do you like better?", "multiSelect": false, "allowFreeText": false,
        "options": [{"label": "The bags on the counter"}, {"label": "Rina at the roaster"}],
    });
    group_waits(s, &json!({"question": question}));
    let mut members = json!(s.crew.members);
    let raka = members.as_array_mut().expect("scene crew").iter_mut().find(|m| m["id"] == "raka").expect("Raka");
    raka["chats"] = json!([{"chatId": "crew-shop-raka", "place": {"kind": "group", "id": GROUP}, "ended": false}]);
    s.crew.apply_watch(json!({"members": members, "groups": super::group_scenes::groups(), "takesNewTopic": true})).expect("scene crew");
    let open = json!({"sessions": {"crew-shop-raka": {"busy": true, "needsYou": true, "unread": false}}});
    s.rail.live.activity.replace(open).expect("scene activity");
}

/// `--scene crew-group-topic-stopped`: Bima had left a command running in the talk before.
pub fn group_stopped_scene(s: &mut State) {
    group(s, true);
    let bima = turn(8, "t-rain", "Bima", &json!({"rev": 9, "requestId": "m2", "text": "About Rp 1.900.000. Tuesday and Wednesday were a third under a normal day.", "commandsStopped": true}));
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [bima]}), true);
}

/// `--scene code-crew-group-topic-stopped`.
pub fn code_group_stopped_scene(s: &mut State) {
    group_tab(s, group_stopped_scene);
}

/// `--scene crew-group-topic-add`: "New topic" in the "+" of the group's box.
pub fn group_add_scene(s: &mut State) {
    group(s, false);
    let host = Host::Group(GROUP.into());
    s.draft_mut(&host).add_open = true;
    s.open_add_sheet(&host);
}

/// `--scene crew-group-long-talk`: the offer in a group.
pub fn group_long_scene(s: &mut State) {
    group(s, false);
    let told: Value = json!({"groups": [{"groupId": GROUP, "running": 0, "lastAt": today(-2 * DAY), "isLong": true}], "handoffsRev": 1});
    s.crew_rooms_activity(&told);
}

/// `--scene code-crew-group-long-talk`.
pub fn code_group_long_scene(s: &mut State) {
    group_tab(s, group_long_scene);
}
