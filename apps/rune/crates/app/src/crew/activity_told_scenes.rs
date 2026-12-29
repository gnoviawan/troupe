//! Snapshot scenes of Activity with what a teammate remembered and learned, another AI, and a limit.

use model::crew::CrewPage;
use model::workspace::CrewTab;
use serde_json::{Value, json};

use super::group_scenes;
use super::routine_scenes::{run, show, today};
use super::routines::RunsOf;
use super::{learned_scenes as learned, remembered_scenes as remembered};
use crate::State;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const CLAUDE: &str = "acp-registry:claude-acp";
const CHATGPT: &str = "acp-registry:codex-acp";

/// Where a change came from: the chat of `member`, or theirs in Shop team.
fn from(member: &str, turn: &str, at: i64, in_group: bool) -> Value {
    let (chat, turn, place) = if in_group {
        (format!("shop-{member}"), format!("crew-{turn}"), json!({"kind": "group", "id": "shop-team"}))
    } else {
        (format!("crew-{member}"), turn.to_owned(), json!({"kind": "personal"}))
    };
    json!({"by": "member", "at": at, "chatId": chat, "turnId": turn, "place": place})
}

/// Leo thought with Claude until yesterday, and Raka and Bima also work in Shop team.
fn chats(s: &mut State) {
    let mut members = json!(s.crew.members);
    for member in members.as_array_mut().expect("members") {
        member["chats"] = match member["id"].as_str() {
            Some("leo") => json!([{"chatId": "leo-before", "place": {"kind": "personal"}, "ended": true}]),
            Some(id @ ("raka" | "bima")) => {
                json!([{"chatId": format!("shop-{id}"), "place": {"kind": "group", "id": "shop-team"}, "ended": false}])
            }
            _ => json!([]),
        };
    }
    s.crew.apply_watch(json!({"members": members, "groups": group_scenes::groups()})).expect("scene crew");
    let chat = |id: &str, from: Option<&str>, at: i64| {
        let chat = json!({
            "sessionId": id, "projectId": "__unassigned__", "title": "Leo", "createdAt": at, "lastActivityAt": at, "continuedFrom": from,
        });
        serde_json::from_value(chat).expect("scene chat")
    };
    s.session.chats.replace(vec![chat("leo-before", None, today(-20 * DAY)), chat("crew-leo", Some("leo-before"), today(-7 * HOUR))]);
    let agent = |id: &str, name: &str| crate::composer::AgentConfig { id: id.into(), name: name.into(), raw: json!({"id": id, "name": name}) };
    s.session.composer.agents = vec![agent(CLAUDE, "Claude Agent"), agent(CHATGPT, "Codex CLI")];
    for (chat, agent) in [("leo-before", CLAUDE), ("crew-leo", CHATGPT), ("crew-mia", CLAUDE)] {
        s.session.composer.namespaces.insert(chat.into(), format!("config:{agent}"));
    }
}

/// Mia's chat ended at the limit of Claude, and she goes on tomorrow.
fn mia_stops(s: &mut State) {
    let message = json!({
        "id": "u1", "role": "user", "blocks": [{"type": "text", "text": "Write to everybody who waits for a parcel."}],
        "streaming": false, "timestamp": today(9),
    });
    let session = json!({
        "id": "crew-mia", "agentId": "claude", "status": "active", "title": null, "activeTurn": false, "openTurnId": null,
        "lastError": "Internal error: usage limit",
    });
    s.session.chat.loaded.insert("crew-mia".into());
    s.session.chat.acp.messages.insert("crew-mia".into(), vec![serde_json::from_value(message).expect("scene message")]);
    s.session.chat.acp.sessions.insert("crew-mia".into(), serde_json::from_value(session).expect("scene session"));
    let resume = crate::limits::Resume { at: today(DAY + 8 * HOUR) as f64, turn: None };
    s.session.composer.limits.resume.insert("crew-mia".into(), resume);
}

fn notes(s: &mut State) {
    let of = |id: &str, member: &str, turn: &str, at: i64, fields: Value| {
        let mut fields = fields;
        fields["memberId"] = json!(member);
        fields["from"] = from(member, turn, at, false);
        remembered::change(id, 1, "", "", &fields)
    };
    let mut in_group = of("n5", "raka", "t-raka", today(-30 * HOUR), json!({"text": "We roast on Thursday"}));
    in_group["from"] = from("raka", "t-raka", today(-30 * HOUR), true);
    let changes = [
        in_group,
        of("n4", "nina", "u4", today(-9 * HOUR), json!({"text": "The market stall is closed in January", "undone": true})),
        of("n1", "leo", "u2", today(-6 * HOUR), json!({"text": "Pak Budi pays on the 25th"})),
        of("n2", "leo", "u2", today(-6 * HOUR), json!({"text": "Kopi Senja wants the invoice as a PDF"})),
        of("n3", "leo", "u2", today(-6 * HOUR), json!({"text": "Never write to Bu Sari on a Sunday"})),
        of("n6", "bima", "u3", today(-2 * HOUR), json!({"text": "The rent is due on the 5th"})),
    ];
    s.crew_remembered_watched(&json!({"changes": changes}), false);
}

/// Bima learned one by himself, and Raka got it from him.
fn skills(s: &mut State) {
    let given = json!({"id": "invoices-raka", "givenBy": "bima", "from": from("bima", "u1", today(-28 * HOUR), false)});
    let mut frame = learned::known(&[super::skill_scenes::invoices(&json!({}))], &[], &json!({}));
    let raka = json!({
        "memberId": "raka", "learns": true, "skills": [super::skill_scenes::invoices(&given)], "offers": [], "lastUses": [],
    });
    frame["members"].as_array_mut().expect("members").push(raka);
    let person = json!({
        "memberId": "raka", "skillId": "invoices-raka", "because": null, "from": {"by": "user", "at": today(-4 * HOUR)},
    });
    frame["changes"] = json!([
        learned::change("s1", "", "", &json!({"from": from("bima", "u1", today(-28 * HOUR), false)})),
        learned::change("s2", "", "", &person),
    ]);
    s.crew_skills_watched(&frame);
}

/// `--scene crew-activity-told`: beside a run, what was remembered in one answer, in a group, and taken
/// back, a skill learned and one given, Leo on another AI, and Mia at a limit.
pub fn activity_told_scene(s: &mut State) {
    super::today_waiting_scene(s);
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("scene requests");
    group_scenes::crew(s, group_scenes::groups());
    chats(s);
    mia_stops(s);
    notes(s);
    skills(s);
    show(s, vec![]);
    let sweep = run("r1", ("sweep", "Morning inbox sweep"), "leo", "succeeded", today(-5 * HOUR), json!("42 emails, 1 needs you"));
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": [sweep]}));
    s.crew.enter(CrewPage::Activity);
}

/// `--scene code-crew-activity-told`: the same rows in the Activity tab of Code.
pub fn code_activity_told_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, activity_told_scene);
    s.open_crew_home();
    s.open_code_page(CrewTab::Activity);
}
