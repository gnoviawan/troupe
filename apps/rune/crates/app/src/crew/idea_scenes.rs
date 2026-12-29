//! Snapshot scenes of the crew's ideas on Today and of "Looking around" (mockups 73, 77).

use serde_json::{Value, json};

use super::initiative::Said;
use super::scenes::simple_scene;
use crate::State;

const MIN: i64 = 60_000;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

/// Ten minutes ago, but never yesterday.
fn lately() -> i64 {
    (now() - 10 * MIN).max(crate::ids::day_start(crate::ids::now_ms()) as i64)
}

fn idea(id: &str, member: &str, title: &str, text: &str, why: &str, app: &str) -> Value {
    json!({
        "id": id, "memberId": member, "title": title, "text": text, "why": why, "topic": "scene",
        "source": format!("{app} · list_items"), "createdAt": now() - 10 * MIN, "expiresAt": now() + 4_000 * MIN,
        "state": "new",
    })
}

fn looks(member: &str, app: &str, extra: &Value) -> Value {
    let mut out = json!({
        "memberId": member, "revision": 1, "level": "suggest", "everyMs": 30 * MIN, "stopAtPercent": 80,
        "maxLooksPerDay": 12, "maxActsPerDay": 10, "looksToday": 3, "lastLooks": [], "mutedTopics": [],
        "hours": {"days": ["mon"], "from": "08:00", "to": "20:00", "timezone": "UTC"},
        "looks": [{"id": format!("look-{member}"), "memberId": member, "revision": 1, "enabled": true,
            "label": format!("{app} · list_items"), "source": {}, "failing": false, "lastCheckedAt": lately()}],
    });
    let fields = out.as_object_mut().expect("scene member");
    fields.extend(extra.as_object().expect("scene fields").clone());
    out
}

/// Today of Leo, Raka and Bima with nothing to approve.
fn today(s: &mut State, members: &[Value], ideas: &[Value]) {
    super::today_waiting_scene(s);
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("scene requests");
    super::today_scenes::a_day(s);
    s.crew_initiative_watched(&json!({ "members": members, "ideas": ideas }));
}

/// `--scene crew-ideas`: three ideas, one whose title says it all.
pub fn ideas_scene(s: &mut State) {
    let story = "Post a \"last 30 bags\" story at 16:00?";
    today(
        s,
        &[looks("leo", "Mail", &json!({})), looks("bima", "Sheets", &json!({"holding": {"reason": "paused"}}))],
        &[
            idea("gayo", "raka", story, story, "Gayo Wine sold 49 of 80 bags since Monday", "Shop"),
            idea(
                "rasa",
                "bima",
                "Remind Toko Rasa on the 24th",
                "Write Toko Rasa a friendly reminder on the 24th that invoice 0412 is due the next day.",
                "They paid on the 25th in each of the last 6 months",
                "Sheets",
            ),
            idea(
                "budi",
                "leo",
                "Answer Pak Budi about the late order",
                "Look up Pak Budi's order and draft a reply that says when it arrives.",
                "He wrote twice this morning",
                "Mail",
            ),
        ],
    );
}

/// `--scene crew-ideas-starting`: one on its way, and one whose member is busy.
pub fn ideas_starting_scene(s: &mut State) {
    ideas_scene(s);
    let ui = &mut s.crew_ui.initiative;
    ui.list.set_state("gayo", model::crew_initiative::IdeaState::Starting);
    ui.errors.insert("rasa".into(), "Bima is busy. Try again in a moment.".into());
}

/// `--scene crew-ideas-notes`: the lines that take an answered idea's place.
pub fn ideas_notes_scene(s: &mut State) {
    ideas_scene(s);
    let ui = &mut s.crew_ui.initiative;
    ui.say("gayo", Said::OnIt, f64::INFINITY);
    ui.say("rasa", Said::Away { muted: false }, f64::INFINITY);
    ui.say("budi", Said::Elsewhere, f64::INFINITY);
}

/// `--scene crew-ideas-menu`: an idea's menu, with why it came up.
pub fn ideas_menu_scene(s: &mut State) {
    ideas_scene(s);
    s.crew_ui.initiative.menu = Some("rasa".into());
}

/// `--scene crew-ideas-edit`: "Edit before starting".
pub fn ideas_edit_scene(s: &mut State) {
    ideas_scene(s);
    s.edit_idea("rasa");
}

/// `--scene crew-ideas-hard`: a link and Markdown, one long word, and right-to-left text.
pub fn ideas_hard_scene(s: &mut State) {
    let word = "Rechtsschutzversicherungsgesellschaften".repeat(4);
    today(
        s,
        &[],
        &[
            idea(
                "link",
                "leo",
                "**Open** [the invoice](https://example.com/a)",
                "Open https://example.com/invoices/0412?from=mail and `pay` it, then tell @raka # now",
                "",
                "Mail",
            ),
            idea("word", "raka", &word[..78], &word, "", "Shop"),
            idea("rtl", "bima", "أرسل تذكيرًا إلى المورد", "اكتب رسالة قصيرة إلى المورد عن الفاتورة 0412 غدًا.", "", "Sheets"),
        ],
    );
}

/// `--scene crew-looking-around`: a member per thing the block can say, and no idea.
pub fn looking_around_scene(s: &mut State) {
    let held = |reason: &str| json!({"holding": {"reason": reason}, "looksToday": 12});
    let people = [
        ("leo", "Leo", "Mail", json!({"lastLooks": [{"runId": "r", "lookId": "look-leo", "at": lately(), "outcome": "ideas", "ideas": 1}]})),
        ("mia", "Mia", "Chat", json!({"lastLooks": [{"runId": "r", "lookId": "look-mia", "at": lately(), "outcome": "no_ideas"}]})),
        ("raka", "Raka", "Shop", held("paused")),
        ("bima", "Bima", "Sheets", json!({"holding": {"reason": "outside_hours", "until": now() + 600 * MIN}})),
        ("nina", "Nina", "Mail", held("plan_limit")),
        ("sari", "Sari", "Notes", held("daily_limit")),
        ("dodi", "Dodi", "Forms", held("ideas_waiting")),
        ("tara", "Tara", "Files", held("failing")),
        ("edo", "Edo", "Files", held("agent_not_supported")),
        ("quin", "Quin", "Files", json!({"level": "quiet"})),
    ];
    let members: Vec<Value> = people.iter().map(|(id, _, app, extra)| looks(id, app, extra)).collect();
    today(s, &members, &[]);
    let crew: Vec<Value> = people
        .iter()
        .enumerate()
        .map(|(n, (id, name, _, _))| {
            let face = format!("face2:{}.{}.0.1.{}", n % 5, n % 3, n % 5);
            json!({"id": id, "name": name, "avatar": face, "title": "", "brain": {"agentId": "assistant"}})
        })
        .collect();
    s.crew.apply_watch(json!({ "members": crew })).expect("scene crew");
}

/// `--scene crew-idea-marker`: the chat a started idea runs in.
pub fn idea_marker_scene(s: &mut State) {
    simple_scene(s);
    let message = json!({
        "id": "turn:idea-scene", "role": "user", "streaming": false, "timestamp": 0.0,
        "blocks": [{"type": "text",
            "text": "Idea · Answer Pak Budi about the late order\n\nLook up Pak Budi's order and draft a reply that says when it arrives."}],
    });
    let message = serde_json::from_value(message).expect("scene message");
    if let Some(messages) = s.session.chat.acp.messages.get_mut("crew-mia") {
        messages.insert(0, message);
    }
}
