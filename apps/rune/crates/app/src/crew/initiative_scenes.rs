//! Snapshot scenes of About → Initiative and Settings → Initiative (mockups 74 and 75). Each is
//! its own answer: nothing is read from a host.

use model::crew::CrewPage;
use model::crew_asks::AsksView;
use serde_json::{Value, json};

use super::about_state::AboutTab;
use super::app_source::Picker;
use super::apps::SettingsPage;
use super::routine_event_scenes::{apps, sample};
use crate::State;

const MIN: i64 = 60_000;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

fn look(id: &str, member: &str, app: &str, tool: &str, extra: &Value) -> Value {
    let mut out = json!({
        "id": id, "memberId": member, "revision": 1, "enabled": true, "label": format!("{app} · {tool}"),
        "failing": false, "lastCheckedAt": now() - 10 * MIN,
        "source": {"kind": "app_items", "server_id": app.to_lowercase(), "tool": tool, "arguments": [],
            "items": "{{result.items}}", "key": "{{item.id}}"},
    });
    out.as_object_mut().expect("scene look").extend(extra.as_object().expect("scene fields").clone());
    out
}

fn settings(member: &str, extra: &Value) -> Value {
    let mut out = json!({
        "memberId": member, "revision": 1, "level": "suggest", "everyMs": 30 * MIN, "stopAtPercent": 80,
        "maxLooksPerDay": 12, "maxActsPerDay": 10, "looksToday": 3, "lastLooks": [], "mutedTopics": [], "looks": [],
        "hours": {"days": ["mon", "tue", "wed", "thu", "fri", "sat"], "from": "08:00", "to": "20:00",
            "timezone": super::routine_parts::device_zone()},
    });
    out.as_object_mut().expect("scene member").extend(extra.as_object().expect("scene fields").clone());
    out
}

fn ended(id: &str, look: &str, ago: i64, outcome: &str, extra: &Value) -> Value {
    let mut out = json!({"runId": id, "lookId": look, "at": now() - ago * MIN, "outcome": outcome, "ideas": 0});
    out.as_object_mut().expect("scene end").extend(extra.as_object().expect("scene fields").clone());
    out
}

/// Leo's Initiative tab with `extra` in his settings.
fn leo(s: &mut State, extra: &Value) {
    super::apps_scene(s);
    s.crew_apps.page = SettingsPage::Approvals;
    s.crew.roles.insert("leo".into(), "keeps the shop inbox clean, answers customers, chases late payments".into());
    s.crew.enter(CrewPage::Member { id: "leo".into() });
    s.open_crew_about("leo");
    s.select_about_tab(AboutTab::Initiative);
    s.crew_initiative_watched(&json!({ "members": [settings("leo", extra)], "ideas": [] }));
    s.crew_rules_learned(&json!({ "rules": [] }));
}

fn two_looks() -> Value {
    json!([
        look("mail", "leo", "Gmail", "search_mail", &json!({})),
        look("calendar", "leo", "Google Calendar", "list_events", &json!({})),
    ])
}

/// `--scene crew-initiative-quiet`: nobody asked them to look at anything yet.
pub fn quiet_scene(s: &mut State) {
    leo(s, &json!({"level": "quiet", "revision": 0}));
}

/// `--scene crew-initiative`: two looks, and how the last ones ended.
pub fn suggest_scene(s: &mut State) {
    let last = json!([
        ended("a", "mail", 10, "ideas", &json!({"ideas": 2})),
        ended("b", "calendar", 40, "no_ideas", &json!({})),
        ended("c", "mail", 70, "skipped", &json!({"reason": "paused"})),
        ended("d", "mail", 100, "failed", &json!({"reason": "agent_timeout"})),
    ]);
    leo(s, &json!({"looks": two_looks(), "lastLooks": last}));
}

/// `--scene crew-initiative-light`: the same in the light theme.
pub fn light_scene(s: &mut State) {
    suggest_scene(s);
    s.dark = false;
}

/// `--scene crew-initiative-unasked`: the computer says that Leo's AI does some things unasked.
pub fn unasked_scene(s: &mut State) {
    suggest_scene(s);
    s.crew.asks = AsksView::read(Some(&json!({"members": {"leo": {"level": "some", "mode": "auto"}}, "agents": {}})));
}

/// `--scene crew-initiative-hours`: the days and times, unfolded.
pub fn hours_scene(s: &mut State) {
    suggest_scene(s);
    s.toggle_hours("leo");
}

/// `--scene crew-initiative-limits`: where looking around stops, unfolded.
pub fn limits_scene(s: &mut State) {
    suggest_scene(s);
    s.crew_ui.initiative.settings.limits = true;
}

/// `--scene crew-initiative-limit`: the plan is above the limit.
pub fn limit_scene(s: &mut State) {
    leo(s, &json!({"looks": two_looks(), "holding": {"reason": "plan_limit"}}));
}

/// `--scene crew-initiative-plan-unknown`: the host can't read the plan.
pub fn unknown_scene(s: &mut State) {
    leo(s, &json!({"looks": two_looks(), "planUnknown": true}));
    s.crew_ui.initiative.settings.limits = true;
}

/// `--scene crew-initiative-failing`: an app that doesn't answer, and three failed looks.
pub fn failing_scene(s: &mut State) {
    let looks = json!([look("mail", "leo", "Gmail", "search_mail", &json!({"failing": true}))]);
    let last = json!([
        ended("a", "mail", 10, "failed", &json!({"reason": "agent_sign_in_needed"})),
        ended("b", "mail", 40, "failed", &json!({"reason": "app_unavailable: Gmail"})),
        ended("c", "mail", 70, "failed", &json!({"reason": "agent_did_not_start"})),
    ]);
    leo(s, &json!({"looks": looks, "lastLooks": last, "holding": {"reason": "failing"}}));
}

/// `--scene crew-initiative-muted`: two kinds they won't suggest.
pub fn muted_scene(s: &mut State) {
    leo(s, &json!({"looks": two_looks(), "mutedTopics": ["newsletters", "late orders"]}));
}

/// `--scene crew-initiative-look`: the first thing to look at, with what the app has now.
pub fn look_scene(s: &mut State) {
    quiet_scene(s);
    s.session.status = client::link::Status::Live;
    s.open_look_dialog("leo", None, true);
    let picker: &mut Picker = &mut s.crew_ui.initiative.settings.dialog.as_mut().expect("the scene's dialog").picker;
    picker.checks_read(Ok(apps()));
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    picker.sample_read(Ok(sample()));
}

/// `--scene crew-settings-initiative`: the crew, each with their level (75).
pub fn settings_scene(s: &mut State) {
    super::apps_scene(s);
    s.crew_apps.page = SettingsPage::Initiative;
    let idea = |id: &str, member: &str| {
        json!({"id": id, "memberId": member, "title": id, "text": id, "createdAt": now() - 60 * MIN,
            "expiresAt": now() + 600 * MIN, "state": "started"})
    };
    let one = |member: &str, app: &str, tool: &str| json!({"looks": [look(member, member, app, tool, &json!({}))]});
    s.crew_initiative_watched(&json!({
        "members": [
            settings("leo", &json!({"looks": two_looks()})),
            settings("mia", &one("mia", "WhatsApp Business", "list_chats")),
            settings("raka", &one("raka", "Instagram", "list_comments")),
            settings("bima", &json!({"level": "quiet", "revision": 0})),
        ],
        "ideas": [idea("a", "leo"), idea("b", "raka"), idea("c", "raka")],
    }));
}
