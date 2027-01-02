//! Snapshot scenes of Crew's first run and of Today with nobody hired.

use model::crew::{OUTDATED, WorkspaceMode};
use model::crew_first_run::CREW_MASTER;
use model::crew_requests::APPROVE_NOT_ALLOWED;
use model::settings::accounts::Provider;
use model::settings::mcp_catalog::Search;
use model::setup::Decision;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::apps_scenes::{connect_from_first_run, from_the_shelf, shelf_is_here};
use super::first_run::{Hire, Path, Step};
use super::first_run_offers::Room;
use crate::State;
use crate::composer::AgentConfig;

const ANSWER: &str = "Kopi Arunika, we roast and sell coffee beans online and on WhatsApp. Emails, customer chats, Instagram and matching payments.";

/// Onboarding on a host with an empty crew.
fn first_run(s: &mut State) {
    super::shell_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.apply_watch(json!({"members": []})).expect("scene crew");
    s.first_run.latched = Some(Decision::Show);
}

/// `--scene crew-welcome`: Crew picked.
pub fn welcome_scene(s: &mut State) {
    first_run(s);
}

pub fn welcome_code_scene(s: &mut State) {
    first_run(s);
    s.first_run.crew.choice = Some(WorkspaceMode::Code);
}

/// A computer whose Troupe is from before Crew: its card says so, and Code is picked.
pub fn welcome_off_scene(s: &mut State) {
    first_run(s);
    s.crew.loaded = false;
    s.crew.watch_failed(OUTDATED);
}

/// The same computer, opened in Crew.
pub fn unavailable_scene(s: &mut State) {
    super::shell_scene(s);
    s.crew.loaded = false;
    s.crew.watch_failed(OUTDATED);
}

fn ai(s: &mut State, claude: Value) {
    first_run(s);
    s.first_run.crew.path = Path::Crew(Step::Ai);
    s.acp_catalog_fetched(Ok(json!({
        "host": { "os": "linux", "arch": "x86_64", "runtimes": {} },
        "agents": [
            { "id": "claude-acp", "name": "Claude Agent", "status": "ready",
              "installed": { "command": "/bin/claude", "args": [], "version": "0.9.0" },
              "distribution": { "npx": { "package": "@anthropic/claude-agent" } } },
            { "id": "codex-acp", "name": "Codex", "status": "install-required",
              "distribution": { "binary": { "linux-x86_64": { "archive": "https://example.com/codex.tar.gz", "cmd": "codex-acp" } } } },
            { "id": "gemini", "name": "Gemini CLI", "status": "needs-runtime",
              "distribution": { "npx": { "package": "@google/gemini-cli" } } },
            { "id": "cursor", "name": "Cursor", "status": "manual-install",
              "distribution": { "binary": { "linux-x86_64": { "cmd": "cursor-agent" } } } },
            { "id": "opencode", "name": "OpenCode", "status": "install-required",
              "distribution": { "binary": { "linux-x86_64": { "archive": "https://example.com/opencode.tar.gz", "cmd": "opencode" } } } },
        ],
    })));
    s.account_group_mut(Provider::Claude).snapshot = Some(claude);
}

/// Claude is signed in, so Continue is on.
pub fn ai_ready_scene(s: &mut State) {
    ai(s, json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "dina@kopiarunika.id", "signedIn": true }] }));
}

fn signed_out() -> Value {
    json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Default", "signedIn": false }] })
}

/// Nobody is ready, and an install failed.
pub fn ai_failed_scene(s: &mut State) {
    ai(s, signed_out());
    s.first_run.agents_step.failed.insert("codex-acp".into(), "The download stopped before it finished".into());
}

pub fn ai_installing_scene(s: &mut State) {
    ai(s, signed_out());
    s.first_run.agents_step.busy.insert("codex-acp".into(), "Installing…".into());
}

/// `--scene crew-first-ai-sign-in`: Claude is installed, and its sign-in is about to open.
pub fn ai_sign_in_scene(s: &mut State) {
    ai(s, signed_out());
    s.first_run.agents_step.sign_in_after_save = s.onboarding_account("claude-acp");
}

/// "Other AI" and one "Why?" are open.
pub fn ai_other_scene(s: &mut State) {
    ai(s, signed_out());
    let step = &mut s.first_run.agents_step;
    step.show_all = true;
    step.guides.insert("gemini".into());
}

/// `--scene crew-first-ai-why`: Gemini needs Node.js on the computer, and "Why?" says so.
pub fn ai_why_scene(s: &mut State) {
    ai_ready_scene(s);
    s.first_run.agents_step.guides.insert("gemini".into());
}

/// Crew Master's question, nothing typed yet.
pub fn meet_scene(s: &mut State) {
    first_run(s);
    s.session.composer.agents.push(AgentConfig {
        id: "assistant".into(),
        name: "Assistant".into(),
        raw: json!({"id":"assistant","name":"Assistant"}),
    });
    s.first_run.crew.path = Path::Crew(Step::Meet);
}

pub fn suggested_scene(s: &mut State) {
    meet_scene(s);
    s.first_run.crew.answer = TextEdit::new(ANSWER);
    s.suggest_crew();
}

/// `--scene crew-first-suggested-light`: the same in light mode.
pub fn suggested_light_scene(s: &mut State) {
    suggested_scene(s);
    s.dark = false;
}

/// Two hired, one refused, one on the way and one in line.
pub fn hiring_scene(s: &mut State) {
    suggested_scene(s);
    s.first_run.crew.running = true;
    let states = [
        Hire::Hired,
        Hire::Hired,
        Hire::Failed("Mia could not join. Try again.".into()),
        Hire::Hiring,
        Hire::Waiting,
    ];
    for (person, state) in s.first_run.crew.people.iter_mut().zip(states) {
        person.hire = state;
    }
}

/// Two people were refused, and nobody is on the way.
pub fn refused_scene(s: &mut State) {
    suggested_scene(s);
    for (at, person) in s.first_run.crew.people.iter_mut().enumerate() {
        let name = person.name.text.clone();
        person.hire = if matches!(at, 1 | 2) { Hire::Failed(format!("{name} could not join. Try again.")) } else { Hire::Hired };
    }
}

/// `--scene crew-first-refused-all`: this device may not approve, so nobody could be hired from it.
pub fn refused_all_scene(s: &mut State) {
    suggested_scene(s);
    let refused = WsError { code: APPROVE_NOT_ALLOWED.into(), message: String::new(), details: None };
    for person in &mut s.first_run.crew.people {
        person.hire = super::first_run::refusal(person.name.text.trim(), &refused);
    }
}

/// Everyone hired, on a host with apps, in a browser that can push.
pub fn apps_step_scene(s: &mut State) {
    first_apps_empty_scene(s);
    let acp = &mut s.session.chat.acp;
    let app = |id: &str, name: &str| json!({ "id": id, "name": name, "url": "https://example.com/mcp", "enabled": true });
    acp.mcp_servers = [app("mail", "Gmail"), app("chat", "WhatsApp Business"), app("sheets", "Google Sheets")]
        .into_iter()
        .filter_map(|v| v.as_object().cloned())
        .collect();
    acp.mcp_probe_status.insert("mail".into(), json!("connected"));
    acp.mcp_probe_status.insert("chat".into(), json!("authRequired"));
    acp.mcp_probe_status.insert("sheets".into(), json!("connected"));
}

/// `--scene crew-first-apps-waiting`: one sign-in is open in the browser, another one did not work.
pub fn apps_waiting_scene(s: &mut State) {
    apps_step_scene(s);
    let acp = &mut s.session.chat.acp;
    acp.mcp_oauth_connecting.insert("chat".into(), json!(true));
    acp.mcp_probe_status.insert("sheets".into(), json!("authRequired"));
    s.mcp_ui.sign_in_errors.insert("sheets".into(), "Sign-in was cancelled or denied by the authorization server.".into());
}

/// `--scene crew-first-apps-empty`: no app is in, and the list of apps could not be read.
pub fn first_apps_empty_scene(s: &mut State) {
    first_run(s);
    s.mcp_ui.catalog.search = Search::Failed;
    s.crew
        .apply_watch(json!({"members": [
            {"id":"leo","name":"Leo","avatar":"face2:3.2.2.0.0","title":"Inbox","brain":{"agentId":"assistant"},"mcpServers":["mail"]},
            {"id":"mia","name":"Mia","avatar":"face2:0.1.0.1.1","title":"Customer chat","brain":{"agentId":"assistant"},"mcpServers":["mail","chat"]}
        ]}))
        .expect("scene crew");
    s.first_run.crew.path = Path::Crew(Step::Apps);
    s.session.chat.acp.mcp_servers_loaded = true;
    s.first_run.remote_policy = Some("unrestricted".into());
    let env = &mut s.push.env;
    env.is_web = true;
    env.secure_context = true;
    env.service_worker = true;
    env.push_manager = true;
    env.notification = true;
    env.permission = crate::push_state::PermissionState::Default;
}

/// `--scene crew-first-apps-loading`: the list of apps is on its way, and its place is kept.
pub fn first_apps_loading_scene(s: &mut State) {
    four_hired(s);
    s.mcp_ui.catalog.search = Search::Loading { previous: None };
    s.crew_apps.room = Room::Kept;
}

/// `--scene crew-first-apps-offer`: Leo and Mia are hired, and one app suits them.
pub fn first_apps_offer_scene(s: &mut State) {
    first_apps_empty_scene(s);
    offered(s);
}

/// `--scene crew-first-apps-offers`: no app is in, and four suit the crew.
pub fn first_apps_offers_scene(s: &mut State) {
    four_hired(s);
    offered(s);
}

pub fn first_apps_offers_light_scene(s: &mut State) {
    first_apps_offers_scene(s);
    s.dark = false;
}

/// `--scene crew-first-apps-connect`: Add was pressed, and Zapier asks over the page.
pub fn first_apps_connect_scene(s: &mut State) {
    first_apps_offers_scene(s);
    connect_from_first_run(s);
}

/// `--scene crew-first-apps-added`: Zapier is in, where its offer was.
pub fn first_apps_added_scene(s: &mut State) {
    first_apps_offers_scene(s);
    for m in s.crew.members.iter_mut().filter(|m| m.id == "leo" || m.id == "bima") {
        m.rest.insert("mcpServers".into(), json!(["zapier"]));
    }
    let acp = &mut s.session.chat.acp;
    acp.mcp_servers = vec![from_the_shelf("zapier", "com.zapier/mcp", "Zapier")];
    acp.mcp_probe_status.insert("zapier".into(), json!("connected"));
}

/// `--scene crew-group-master`: Shop team with the teammate first run begins with, whose name is long.
pub fn master_in_group_scene(s: &mut State) {
    let raka = json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption."});
    let named = |entry: &Value| entry.to_string().replace("Nina", CREW_MASTER.name);
    let entries: Vec<Value> = super::room_scenes::promo(&raka).iter().map(|entry| serde_json::from_str(&named(entry)).expect("scene entry")).collect();
    super::room_scenes::show(s, &entries, 1);
    for m in s.crew.members.iter_mut().filter(|m| m.job == CREW_MASTER.job) {
        m.name = CREW_MASTER.name.into();
    }
}

fn offered(s: &mut State) {
    shelf_is_here(s);
    s.crew_apps.room = Room::Taken;
}

fn four_hired(s: &mut State) {
    first_apps_empty_scene(s);
    s.crew
        .apply_watch(json!({"members": [
            {"id":"leo","name":"Leo","avatar":"face2:3.2.2.0.0","title":"Inbox","brain":{"agentId":"assistant"}},
            {"id":"mia","name":"Mia","avatar":"face2:0.1.0.1.1","title":"Customer chat","brain":{"agentId":"assistant"}},
            {"id":"raka","name":"Raka","avatar":"face2:2.6.0.0.3","title":"Instagram","brain":{"agentId":"assistant"}},
            {"id":"bima","name":"Bima","avatar":"face2:3.1.0.2.0","title":"Bookkeeping","brain":{"agentId":"assistant"}}
        ]}))
        .expect("scene crew");
}

/// `--scene crew-zero`: Today with nobody hired, ready to hire.
pub fn zero_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    s.crew.apply_watch(json!({"members": []})).expect("scene crew");
}
