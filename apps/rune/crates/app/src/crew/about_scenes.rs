//! Snapshot scenes of About a teammate: each tab with what it says when there is much to say, and
//! when there is nothing.

use model::crew::{CrewPage, MAX_ROLE_BYTES, MemberChat, MemoryNote, MemoryView, ONE_AT_A_TIME};
use serde_json::{Value, json};

use super::about_state::{AboutTab, MemoryStatus};
use super::apps::SettingsPage;
use super::routine_scenes::{routine, run, show, today};
use super::routines::RunsOf;
use crate::State;

pub(super) const HOME: &str = "/data/crew/mia";
const DAY: f64 = 86_400_000.0;
const MINUTE: i64 = 60_000;

/// Mia, whose chat was opened before, on `tab` of her page.
pub(super) fn mia(s: &mut State, tab: AboutTab) {
    super::apps_scene(s);
    s.crew_apps.page = SettingsPage::Approvals;
    s.session.composer.agents = ["Assistant", "Second assistant"]
        .map(|name| crate::composer::AgentConfig {
            id: name.to_lowercase().replace(' ', "-"),
            name: name.into(),
            raw: json!({"id": name.to_lowercase().replace(' ', "-"), "name": name}),
        })
        .into();
    s.session.composer.agents_read = true;
    s.crew.roles.insert("mia".into(), "Answers customers on WhatsApp. Asks before a refund, and never promises a delivery day.".into());
    let chat = json!({"sessionId": "crew-mia", "projectId": "__unassigned__", "title": "Mia", "lastActivityAt": 0.0, "cwd": HOME});
    s.session.chats.replace(vec![serde_json::from_value(chat).expect("scene chat")]);
    for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
        mia.rest.insert(ONE_AT_A_TIME.into(), json!(false));
    }
    s.crew.enter(CrewPage::Member { id: "mia".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "mia".into(), chat_id: "crew-mia".into() };
    s.open_crew_about("mia");
    s.select_about_tab(tab);
    s.show_folder(HOME, &files());
}

/// `--scene crew-let-go-since`: "Let Mia go?" where the record has the day Mia was hired, and Mia is
/// paused already.
pub fn let_go_since_scene(s: &mut State) {
    super::let_go_scene(s);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.paused = true;
        mia.rest.insert("createdAt".into(), json!(crate::ids::now_ms() - 20.0 * DAY));
    }
}

/// `--scene code-crew-about-from-home`: Mia's page in Code, opened from Crew's page and not from her chat.
pub fn from_code_home_scene(s: &mut State) {
    super::code_scenes::code_home_scene(s);
    s.open_about_here("mia");
}

fn files() -> Value {
    let now = crate::ids::now_ms();
    let file = |name: &str, ago: f64| {
        json!({"name": name, "path": format!("{HOME}/{name}"), "type": "file", "size": 2_048, "modifiedAt": now - ago * DAY})
    };
    json!([
        file("ROLE.md", 9.0),
        file("MEMORY.md", 0.0),
        file("Customers who asked for wholesale prices in December.csv", 0.0),
        file("December invoices.pdf", 0.0),
        file("Price list.xlsx", 1.0),
        file("Reply templates.md", 1.0),
        file("Storefront.png", 1.0),
        {"name": "Photos", "path": format!("{HOME}/Photos"), "type": "directory", "modifiedAt": now - 12.0 * DAY},
    ])
}

/// The model Mia's chat is on, and what else her AI offers.
fn brain(s: &mut State) {
    let models = json!({"currentModelId": "large", "availableModels": [
        {"modelId": "large", "name": "Large"}, {"modelId": "small", "name": "Small"},
    ]});
    let levels = json!([{"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium",
        "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}, {"value": "high", "name": "High"}]}]);
    s.session.chat.acp.agent_options_cache.insert("assistant".into(), json!({"models": models, "configOptions": levels}));
    let session = json!({"id": "crew-mia", "agentId": "assistant", "status": "active", "title": null, "activeTurn": false,
        "openTurnId": null, "models": models, "configOptions": levels});
    s.session.chat.acp.sessions.insert("crew-mia".into(), serde_json::from_value(session).expect("scene session"));
    s.session.composer.namespaces.insert("crew-mia".into(), "config:assistant".into());
}

/// `--scene crew-about-brain`: the AI at its usual model, and one who does not wait for a yes.
pub fn brain_scene(s: &mut State) {
    mia(s, AboutTab::Brain);
    brain(s);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("approvals".into(), json!("allowAll"));
    }
    super::about_saved::saved_for_scene(s, "mia", false);
}

/// `--scene crew-about-brain-other-ai`: another AI was picked, and Mia's own chat is on the old one.
pub fn brain_other_ai_scene(s: &mut State) {
    mia(s, AboutTab::Brain);
    brain(s);
    s.session.composer.namespaces.insert("crew-mia".into(), "config:second-assistant".into());
}

/// `--scene crew-about-brain-go-on`: the same on a computer that lets that chat go on with it too.
pub fn brain_go_on_scene(s: &mut State) {
    brain_other_ai_scene(s);
    s.crew.takes.another_ai = true;
    // Only the chat that the record names as hers can go on.
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.chat_id = Some("crew-mia".into());
    }
}

/// `--scene crew-about-brain-signed-out`: the AI Mia thinks with needs a sign-in.
pub fn brain_signed_out_scene(s: &mut State) {
    mia(s, AboutTab::Brain);
    super::scenes::claude_signed_out(s);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("brain".into(), json!({"agentId": "acp-registry:claude-acp"}));
    }
}

/// `--scene crew-about-brain-account`: the sign-in of Mia's chat, on a computer that has two.
pub fn brain_account_scene(s: &mut State) {
    brain_signed_out_scene(s);
    s.session.composer.namespaces.insert("crew-mia".into(), "config:acp-registry:claude-acp".into());
    s.account_group_mut(model::settings::accounts::Provider::Claude).snapshot = Some(json!({"defaultAccountId": "shop", "accounts": [
        {"id": "shop", "name": "Kopi Arunika", "signedIn": true}, {"id": "home", "name": "Home", "signedIn": true},
    ]}));
}

/// `--scene crew-about-brain-account-used`: the same with how much of the plan is used, which has to
/// stand beside the name.
pub fn brain_account_used_scene(s: &mut State) {
    brain_account_scene(s);
    let window = |kind: &str, group: &str, percent: u32| {
        json!({"kind": kind, "group": group, "scope": null, "percent": percent, "resetsAt": null, "severity": null})
    };
    let windows = [window("session", "session", 84), window("weekly_all", "weekly", 91)];
    let used = json!({"accountId": "shop", "status": "ok", "subscriptionType": "max", "checkedAt": 0, "message": null, "windows": windows});
    s.account_group_mut(model::settings::accounts::Provider::Claude).usage.insert("shop".into(), used);
}

/// `--scene crew-about-brain-none`: no AI on this computer yet.
pub fn brain_none_scene(s: &mut State) {
    mia(s, AboutTab::Brain);
    s.session.composer.agents.clear();
}

/// `--scene crew-about-abilities`: apps in every state, one with a long name, three skills, the teammates, and one
/// thing at a time switched on.
pub fn abilities_scene(s: &mut State) {
    mia(s, AboutTab::Abilities);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert(ONE_AT_A_TIME.into(), json!(true));
    }
    let long = json!({"id": "long", "name": "Warehouse stock and wholesale price lists", "enabled": true,
        "description": "What is on the shelves of every shop, and what each customer pays for it", "transport": "http", "url": "https://stock.example.com/mcp"});
    s.session.chat.acp.mcp_servers.push(long.as_object().expect("scene app").clone());
    super::skill_scenes::three_of_mia(s);
}

/// `--scene crew-about-abilities-empty`: no apps on the computer, no skills, nobody else works here, and one
/// thing at a time is off.
pub fn abilities_empty_scene(s: &mut State) {
    mia(s, AboutTab::Abilities);
    s.session.chat.acp.mcp_servers.clear();
    s.crew.members.retain(|m| m.id == "mia");
    super::skill_scenes::of_mia(s, &[]);
}

/// `--scene crew-about-job-full`: a job as long as it can be, which was just saved.
pub fn job_full_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    let line = "Answers customers on WhatsApp, and asks before a refund. ";
    let mut job = line.repeat(MAX_ROLE_BYTES / line.len() + 1);
    job.truncate(MAX_ROLE_BYTES);
    s.crew.roles.insert("mia".into(), job.clone());
    s.crew_ui.role.opened.clone_from(&job);
    s.crew_ui.role.edit = rune::TextEdit::new(&job);
    super::about_saved::saved_for_scene(s, "mia", true);
}

/// `--scene crew-about-job-saved`: a change of the job was just saved.
pub fn job_saved_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    super::about_saved::saved_for_scene(s, "mia", true);
}

/// `--scene crew-about-job-shared`: a job in a folder that was shared, beside Mia's own.
pub fn job_shared_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    let shop = json!({"id": "shop", "name": "Kopi Arunika website", "color": "blue", "isArchived": false, "path": "/data/kopi-arunika"});
    s.session.projects.store.projects = vec![serde_json::from_value(shop).expect("scene project")];
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("worksIn".into(), json!(["__unassigned__", "shop"]));
    }
}

fn remembers(s: &mut State, notes: &[(&str, f64)]) {
    let now = crate::ids::now_ms();
    let notes = notes.iter().enumerate().map(|(n, (text, ago))| MemoryNote {
        id: format!("note-{n}"),
        text: (*text).to_owned(),
        added_at: Some(now - ago * DAY),
        ..MemoryNote::default()
    });
    let memory = &mut s.crew_ui.memory;
    memory.member = Some("mia".into());
    memory.status = MemoryStatus::Ready(MemoryView { notes: notes.collect(), file: "MEMORY.md".into(), ..MemoryView::default() });
    // The page asked for them as it opened.
    memory.pending = None;
    memory.stale = false;
}

/// `--scene crew-about-memory`: three notes, and what Mia made: a file of each kind and a folder.
pub fn memory_scene(s: &mut State) {
    mia(s, AboutTab::Memory);
    remembers(
        s,
        &[
            ("The shop closes at 17:00 on Friday.", 0.0),
            ("Bu Sari orders two kilos of the light roast every other Monday and wants the invoice in her own name, not the cafe's.", 1.0),
            ("Refunds over 200 thousand rupiah are for you to decide.", 20.0),
        ],
    );
}

/// `--scene crew-about-memory-menu`: what there is to do with a file.
pub fn memory_menu_scene(s: &mut State) {
    memory_scene(s);
    s.overlays.open("crew-memory-file-menu-0");
}

/// `--scene crew-about-memory-light`: the same in the light theme.
pub fn memory_light_scene(s: &mut State) {
    memory_scene(s);
    s.dark = false;
}

/// `--scene crew-about-memory-detailed`: the same with the names of the files.
pub fn memory_detailed_scene(s: &mut State) {
    memory_scene(s);
    s.crew.detailed = true;
}

/// `--scene crew-about-memory-empty`: a first day.
pub fn memory_empty_scene(s: &mut State) {
    mia(s, AboutTab::Memory);
    remembers(s, &[]);
    s.show_folder(HOME, &json!([]));
}

/// `--scene crew-about-older`: a computer whose Troupe has no notes yet.
pub fn older_scene(s: &mut State) {
    mia(s, AboutTab::Memory);
    s.crew_ui.memory.member = Some("mia".into());
    s.crew_ui.memory.status = MemoryStatus::Unsupported;
    s.crew_ui.memory.stale = false;
}

/// `--scene crew-routines-runs`: a failure its routine's row says, one the person stopped, and one
/// still going.
pub fn runs_scene(s: &mut State) {
    mia(s, AboutTab::Routines);
    let (sweep, orders) = (("sweep", "Morning inbox sweep"), ("orders", "Check the shop inbox for wholesale orders"));
    let mut first = routine(sweep.0, "mia", sweep.1, "0 8 * * *", today(32 * 60 * MINUTE));
    first["lastRun"] = json!({"runId": "failed", "status": "failed", "finishedAt": today(5 * MINUTE)});
    first["unseenFailures"] = json!(1);
    let second = routine(orders.0, "mia", orders.1, "0 9 * * *", today(33 * 60 * MINUTE));
    show(s, vec![first, second]);
    let mut failed = run("failed", sweep, "mia", "failed", today(0), Value::Null);
    failed["stopReason"] = json!("turn_failed");
    s.crew_ui.routines.fill(
        RunsOf::Member("mia".into()),
        &json!({"runs": [
            run("going", orders, "mia", "running", today(MINUTE), Value::Null),
            failed,
            run("stopped", orders, "mia", "cancelled", today(-900 * MINUTE), Value::Null),
            run("done", sweep, "mia", "succeeded", today(-1_380 * MINUTE), json!("42 emails, 1 needs you")),
        ]}),
    );
}
