//! Crew Settings → Apps: when the catalog is asked, what an install switches on and for whom,
//! what a card says of its members, and the sign-in from Crew.

use client::http::HttpError;
use client::ws::{Command, Output};
use model::acp::Effect;
use model::crew::{CrewPage, WorkspaceMode};
use model::settings::mcp::KEY;
use model::settings::mcp_catalog::Block;
use model::settings::mcp_install::Flow;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType};

use crate::crew::about_state::AboutTab;
use crate::crew::apps::{AppState, Tab};
use crate::mcp_catalog::{CatalogFetch, CatalogStatus};
use crate::mcp_install::InstallFetch;
use crate::tests::{connected, loaded, present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const NOTES: &str = "io.github.acme/notes";
const ADD_NOTES: &str = "crew-app-add-io.github.acme/notes";

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn posted(s: &State, path: &str) -> Vec<Value> {
    s.mcp_ui.posted.iter().filter(|(p, _)| p.starts_with(path)).map(|(_, b)| b.clone()).collect()
}

fn calls(s: &State, want: WsRequestType) -> Vec<(u64, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn upserts(s: &State) -> Vec<(u64, Value)> {
    calls(s, WsRequestType::CrewMemberUpsert)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect()
}

fn shows(rt: &Runtime<State>, want: &str) -> bool {
    texts(rt).iter().any(|t| t == want)
}

fn is_disabled(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} shows")).disabled
}

fn answer(rt: &mut Runtime<State>, tag: CatalogFetch, value: Value) {
    edit(rt, move |s| s.catalog_fetched(tag, Ok(value)));
}

fn scene(build: fn(&mut State)) -> State {
    let mut s = State::default();
    build(&mut s);
    s
}

/// The Apps page of a linked crew (Mia and Leo) with an empty registry and one app to add.
fn page(member: Option<&str>) -> Runtime<State> {
    let mut s = loaded();
    crew::members_scene(&mut s);
    s.session.chat.acp.mcp_servers.clear();
    s.session.chat.acp.mcp_servers_loaded = true;
    s.mcp_ui.revision = Some(4);
    let mut rt = runtime_with(s, DESKTOP);
    let member = member.map(str::to_owned);
    edit(&mut rt, move |s| {
        s.open_crew_apps(member.as_deref());
        s.crew_apps.tab = Tab::All;
    });
    let generation = rt.state.mcp_ui.catalog.search_generation();
    let row = json!({ "name": NOTES, "title": "Notes", "description": "Keeps notes", "version": "1.2.0", "status": "active", "state": "installable", "defaultOption": { "kind": "package", "index": 0 } });
    let found = json!({ "items": [row], "nextCursor": null, "total": 1, "updatedAt": "2026-12-22T10:00:00Z", "sample": false });
    answer(&mut rt, CatalogFetch::Search { generation, query: String::new(), append: false }, found);
    rt
}

fn plan() -> Value {
    json!({
        "planId": "plan-1", "name": "notes", "source": { "kind": "catalog", "name": NOTES, "version": "1.2.0" },
        "consentView": {
            "transport": "stdio", "command": "npx", "argv": ["-y", "@acme/notes"], "url": null, "env": [], "headers": [],
            "hostMounts": [], "warnings": ["runs-local-code"],
            "provenance": { "namespace": { "kind": "github", "account": "acme" }, "version": "1.2.0" }
        },
        "launchDigest": "sha256:abc"
    })
}

/// Add pressed, the plan on screen for approval.
fn at_consent(mut rt: Runtime<State>) -> Runtime<State> {
    tap_settled(&mut rt, ADD_NOTES);
    // The first install of a session is generation 1. A form with no fields goes on to the plan.
    let form = json!({ "source": { "kind": "catalog", "name": NOTES, "version": "1.2.0" }, "fields": [] });
    answer(&mut rt, CatalogFetch::Install(InstallFetch::Describe(1)), json!({ "outcome": "form", "form": form }));
    answer(&mut rt, CatalogFetch::Install(InstallFetch::Plan(1)), json!({ "outcome": "plan", "plan": plan() }));
    rt.settle_all();
    rt.frame(0.048);
    rt
}

/// Approved, committed and saved into the registry; the new server's id.
fn installed(rt: &mut Runtime<State>) -> String {
    tap_settled(rt, "approve");
    let committed = json!({
        "name": "notes",
        "config": { "transport": "stdio", "command": "npx", "args": ["-y", "@acme/notes"], "env": [] },
        "secrets": [],
        "provenance": { "name": NOTES, "version": "1.2.0", "kind": "package", "index": 0, "repositoryId": null },
        "launchDigest": "sha256:abc"
    });
    answer(rt, CatalogFetch::Install(InstallFetch::Commit), committed);
    let (call, _) = calls(&rt.state, WsRequestType::StoreWrite).into_iter().rfind(|(_, p)| p["key"] == KEY).expect("the install is saved");
    edit(rt, move |s| s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 5 }))) }));
    rt.settle_all();
    assert!(matches!(rt.state.mcp_ui.install.flow, Flow::Probing { .. }), "{:?}", rt.state.mcp_ui.install.flow);
    rt.state.session.chat.acp.mcp_servers[0]["id"].as_str().expect("an id").to_owned()
}

#[test]
fn the_catalog_searches_on_crews_page_and_stops_when_it_closes() {
    let mut rt = runtime_with(scene(crew::members_scene), DESKTOP);
    edit(&mut rt, |s| s.open_crew_page(CrewPage::Settings));
    assert!(posted(&rt.state, "/mcp-catalog").is_empty(), "Approvals asks the catalog nothing");
    tap(&mut rt, "crew-settings-nav-apps");
    assert!(present(&rt, "crew-apps-page") && !rt.state.overlays.is_open(crate::settings_view::APP), "the page opens in Crew");
    assert_eq!(posted(&rt.state, "/mcp-catalog/search").len(), 1);
    assert_eq!(posted(&rt.state, "/mcp-catalog/status").len(), 1);

    let typed = |s: &mut State, words: &str| {
        s.mcp_ui.catalog.query = TextEdit::new(words);
        let now = s.now;
        s.catalog_tick(now);
        s.now += 0.3;
        let now = s.now;
        s.catalog_tick(now)
    };
    edit(&mut rt, |s| {
        typed(s, "invoice");
    });
    assert_eq!(posted(&rt.state, "/mcp-catalog/search").len(), 2, "typing searches");

    edit(&mut rt, |s| {
        s.open_settings(Some("preferences"));
        s.now += 3600.0;
        let now = s.now;
        assert_eq!(s.catalog_tick(now), None, "the page behind Settings wakes for nothing");
        s.close(crate::settings_view::APP);
    });
    assert_eq!(posted(&rt.state, "/mcp-catalog/status").len(), 1);

    edit(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    edit(&mut rt, |s| {
        s.now += 3600.0;
        assert_eq!(typed(s, "gmail"), None, "a closed page wakes for nothing");
    });
    assert_eq!(posted(&rt.state, "/mcp-catalog/search").len(), 2);
    assert_eq!(posted(&rt.state, "/mcp-catalog/status").len(), 1);
}

#[test]
fn a_link_asks_the_catalog_nothing() {
    assert!(posted(&connected(), "/mcp-catalog").is_empty());
}

#[test]
fn settings_opens_on_approvals_again_after_the_apps_page() {
    let mut rt = runtime_with(scene(crew::apps_scene), DESKTOP);
    edit(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    edit(&mut rt, |s| s.open_crew_page(CrewPage::Settings));
    assert!(present(&rt, "crew-approvals-page") && !present(&rt, "crew-apps-page"));
}

#[test]
fn an_app_added_for_a_member_is_switched_on_for_that_member_only() {
    let mut rt = at_consent(page(Some("mia")));
    assert!(shows(&rt, "Connect Notes for Mia"));
    assert!(present(&rt, "crew-app-facts") && !present(&rt, "consent-review"), "the words come first");
    tap_settled(&mut rt, "crew-app-details");
    assert!(present(&rt, "consent-review"), "the whole review is one press away");
    let id = installed(&mut rt);
    let sent = upserts(&rt.state);
    assert_eq!(sent.len(), 1, "one member changes");
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("mia"), &json!([id])));
    let call = sent[0].0;
    let crew = json!({"members": [
        {"id": "mia", "name": "Mia", "title": "Customer chat", "mcpServers": [id]},
        {"id": "leo", "name": "Leo", "title": "Inbox"}
    ]});
    edit(&mut rt, move |s| {
        s.apply(Output::Reply { call, result: Ok(Some(crew)) });
        s.crew_apps_tick();
    });
    assert!(present(&rt, "crew-app-granted") && rt.state.crew_apps.grants.is_empty());
}

#[test]
fn a_refused_member_save_keeps_the_app_and_says_so() {
    let mut rt = at_consent(page(Some("mia")));
    let id = installed(&mut rt);
    let call = upserts(&rt.state)[0].0;
    edit(&mut rt, move |s| {
        s.apply(Output::Reply { call, result: Err(WsError { code: "CONFLICT".into(), message: "no".into(), details: None }) });
        s.crew_apps_tick();
    });
    assert!(shows(&rt, "It's installed, but Mia can't use it yet."));
    assert_eq!(rt.state.session.chat.acp.mcp_servers.len(), 1, "the app stays");
    rt.settle_all();
    tap(&mut rt, "crew-app-give");
    let sent = upserts(&rt.state);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1["member"]["mcpServers"], json!([id]));
}

/// "Try again in a minute, from its card" sent the person to another place for what a press does.
#[test]
fn a_new_app_that_does_not_answer_is_asked_again_where_it_says_so() {
    let mut rt = at_consent(page(Some("mia")));
    let id = installed(&mut rt);
    let answered = |rt: &mut Runtime<State>, reply: Value| {
        let server = rt.state.session.chat.acp.mcp_servers[0].clone();
        let deletions = rt.state.session.chat.acp.mcp_deletions(&id);
        let effect = Effect::ProbeMcpServer { config: Default::default(), server, deletions };
        edit(rt, move |s| s.mcp_fetched(effect, Ok(reply)));
        rt.settle_all();
    };
    answered(&mut rt, json!({ "status": "disconnected", "tools": [], "error": "ECONNREFUSED" }));
    assert!(shows(&rt, "Notes does not answer yet.") && shows(&rt, "Try again"));
    tap_settled(&mut rt, "probe-again");
    assert!(matches!(rt.state.mcp_ui.install.flow, Flow::Probing { .. }), "{:?}", rt.state.mcp_ui.install.flow);
    assert!(shows(&rt, "Checking Notes") && !present(&rt, "probe-again"));
    answered(&mut rt, json!({ "status": "connected", "tools": [{ "name": "read" }] }));
    assert!(shows(&rt, "Notes is connected") && shows(&rt, "It works. Mia can do 1 thing with it."));
}

/// What the host answers a member save with: `apps` are Mia's, and Leo has none.
fn mia_has(apps: Value) -> Value {
    json!({"members": [{"id": "mia", "name": "Mia", "title": "Customer chat", "mcpServers": apps}, {"id": "leo", "name": "Leo", "title": "Inbox"}]})
}

#[test]
fn apps_added_as_json_for_a_member_are_all_switched_on_for_that_member() {
    let mut rt = page(Some("mia"));
    tap_settled(&mut rt, "crew-apps-by-link");
    tap_settled(&mut rt, "show-json");
    edit(&mut rt, |s| {
        let view = s.mcp_ui.dialog.as_mut().and_then(|d| d.json.as_mut()).expect("the JSON view is open");
        view.text = TextEdit::new(r#"{"mcpServers": {"alpha": {"command": "npx", "args": ["alpha"]}, "beta": {"command": "npx", "args": ["beta"]}}}"#);
    });
    tap_settled(&mut rt, "save-json");
    assert!(upserts(&rt.state).is_empty(), "nobody gets an app the registry has not saved");
    let (call, _) = calls(&rt.state, WsRequestType::StoreWrite).into_iter().rfind(|(_, p)| p["key"] == KEY).expect("the servers are saved");
    edit(&mut rt, move |s| s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 5 }))) }));
    let ids: Vec<Value> = rt.state.mcp_servers().iter().map(|s| s["id"].clone()).collect();
    assert_eq!(ids.len(), 2);

    let sent = upserts(&rt.state);
    assert_eq!(sent.len(), 1, "the second app waits for the first");
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("mia"), &json!([ids[0]])));
    let (call, crew) = (sent[0].0, mia_has(json!([ids[0]])));
    edit(&mut rt, move |s| {
        s.apply(Output::Reply { call, result: Ok(Some(crew)) });
        s.crew_apps_tick();
    });
    let sent = upserts(&rt.state);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1["member"]["mcpServers"], json!(ids));
    let (call, crew) = (sent[1].0, mia_has(json!(ids)));
    edit(&mut rt, move |s| {
        s.apply(Output::Reply { call, result: Ok(Some(crew)) });
        s.crew_apps_tick();
    });
    assert!(rt.state.crew_apps.grants.is_empty());
}

#[test]
fn an_app_added_by_link_for_a_member_is_switched_on_and_one_added_in_settings_is_not() {
    let add = |rt: &mut Runtime<State>, name: &'static str| {
        rt.settle_all();
        tap_settled(rt, "kind-local");
        edit(rt, move |s| {
            let d = s.mcp_ui.dialog.as_mut().expect("the form is open");
            d.name = TextEdit::new(name);
            d.command = TextEdit::new("npx docs");
        });
        tap_settled(rt, "save");
        let (call, _) = calls(&rt.state, WsRequestType::StoreWrite).into_iter().rfind(|(_, p)| p["key"] == KEY).expect("the server is saved");
        edit(rt, move |s| s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 5 }))) }));
        rt.settle_all();
    };
    let mut rt = page(Some("mia"));
    edit(&mut rt, |s| s.open_mcp_add());
    add(&mut rt, "docs");
    assert!(upserts(&rt.state).is_empty(), "Settings adds for every chat");
    tap_settled(&mut rt, "crew-apps-by-link");
    add(&mut rt, "notes");
    let id = rt.state.mcp_servers()[1]["id"].clone();
    let sent = upserts(&rt.state);
    assert_eq!(sent.len(), 1);
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("mia"), &json!([id])));
}

#[test]
fn an_app_for_a_member_who_was_let_go_asks_who_can_use_it() {
    let mut rt = at_consent(page(Some("mia")));
    installed(&mut rt);
    edit(&mut rt, |s| {
        s.crew.apply_watch(json!({"members": [{"id": "leo", "name": "Leo", "title": "Inbox"}]})).expect("a crew");
        s.crew_apps_tick();
    });
    assert!(shows(&rt, "Who can use it?") && present(&rt, "crew-app-member-leo-switch"));
    assert!(rt.state.crew_apps.grants.is_empty());
}

#[test]
fn an_install_opened_in_crew_stays_on_screen_in_code() {
    let mut rt = at_consent(page(Some("mia")));
    edit(&mut rt, |s| s.switch_workspace(WorkspaceMode::Code));
    assert!(!rt.state.in_crew() && present(&rt, "approve"), "the dialog Escape would cancel is the one on screen");
    edit(&mut rt, |s| {
        s.close_top();
    });
    assert!(rt.state.mcp_ui.install.flow == Flow::Idle && !present(&rt, "approve"));
}

#[test]
fn an_installed_app_keeps_its_catalog_title_until_someone_renames_it() {
    let mut rt = at_consent(page(None));
    installed(&mut rt);
    assert!(shows(&rt, "Checking Notes"));
    let saved = rt.state.mcp_servers()[0].clone();
    assert_eq!((&saved["name"], &saved["catalog"]["title"]), (&json!("notes"), &json!("Notes")));
    rt.state.mcp_ui.catalog.listed.clear();
    assert_eq!(rt.state.app_name(&saved), "Notes", "the title is saved with the server");

    let mut elsewhere = saved.clone();
    elsewhere["catalog"].as_object_mut().expect("a catalog record").remove("title");
    assert_eq!(rt.state.app_name(&elsewhere), "notes", "no title is known");
    let row = serde_json::from_value(json!({ "name": NOTES, "title": "Notes", "state": "installable" })).expect("a row");
    rt.state.mcp_ui.catalog.listed.insert(NOTES.into(), row);
    assert_eq!(rt.state.app_name(&elsewhere), "Notes", "another client saved it, and the catalog has the title");

    for own in ["Team notes", "notes-2"] {
        let mut renamed = saved.clone();
        renamed.insert("name".into(), json!(own));
        assert_eq!(rt.state.app_name(&renamed), own);
    }
}

#[test]
fn the_apps_page_asks_who_can_use_a_new_app_and_done_switches_it_on_for_them() {
    let mut rt = at_consent(page(None));
    assert!(shows(&rt, "Connect Notes"));
    let id = installed(&mut rt);
    assert!(shows(&rt, "Who can use it?"));
    assert!(is_disabled(&rt, "done") && shows(&rt, "Pick at least one, or do it later."));
    tap(&mut rt, "done");
    assert!(present(&rt, "crew-app-who"), "Done waits for a name");
    tap(&mut rt, "crew-app-member-leo-switch");
    assert!(upserts(&rt.state).is_empty(), "nobody gets it before Done");
    assert!(!is_disabled(&rt, "done") && !shows(&rt, "Pick at least one, or do it later."));
    tap(&mut rt, "done");
    assert_eq!(rt.state.mcp_ui.install.flow, Flow::Idle);
    let sent = upserts(&rt.state);
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("leo"), &json!([id])));
}

#[test]
fn a_card_names_everyone_who_uses_the_app() {
    let mut rt = runtime_with(scene(crew::apps_scene), DESKTOP);
    assert!(shows(&rt, "Leo, Mia"), "{:?}", texts(&rt));
    tap_settled(&mut rt, "crew-app-gmail");
    tap(&mut rt, "crew-app-member-mia-switch");
    let sent = upserts(&rt.state);
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("mia"), &json!(["whatsapp"])));
    let crew = json!({"members": [
        {"id": "leo", "name": "Leo", "title": "Inbox", "mcpServers": ["gmail"]},
        {"id": "mia", "name": "Mia", "title": "Customer chat", "mcpServers": ["whatsapp"]}
    ]});
    let call = sent[0].0;
    edit(&mut rt, move |s| s.apply(Output::Reply { call, result: Ok(Some(crew)) }));
    edit(&mut rt, |s| s.crew_apps.sheet = None);
    assert!(!shows(&rt, "Leo, Mia"));
    let words = texts(&rt);
    let at = words.iter().position(|t| t == "Gmail").expect("the Gmail card");
    assert!(words[at..].iter().take(3).any(|t| t == "Leo"), "{words:?}");
}

#[test]
fn a_finished_sign_in_shows_the_check_and_not_the_sign_in_again() {
    let mut s = scene(crew::apps_scene);
    let state = |s: &State| s.app_state(s.mcp_servers().iter().find(|server| server["id"] == "whatsapp").expect("the app"));
    assert_eq!(state(&s), AppState::SignIn);
    s.session.chat.acp.mcp_oauth_connected.insert("whatsapp".into(), json!(true));
    s.session.chat.acp.mcp_probing.insert("whatsapp".into(), json!(true));
    assert_eq!(state(&s), AppState::Checking);
    assert!(!present(&runtime_with(s, DESKTOP), "sign-in"));
}

#[test]
fn a_late_error_of_a_cancelled_sign_in_is_not_the_new_ones() {
    let mut rt = runtime_with(scene(crew::apps_scene), DESKTOP);
    edit(&mut rt, |s| {
        s.connect_mcp("whatsapp");
        s.acp_step(model::acp::Event::CancelMcpOAuth("whatsapp".into()));
        s.connect_mcp("whatsapp");
    });
    let start = |flow| Effect::StartMcpOAuth {
        project_id: String::new(),
        url: "https://mcp.example.com/whatsapp".into(),
        server_id: "whatsapp".into(),
        server_name: "whatsapp-business".into(),
        flow,
        deletions: 0,
    };
    let refused = || Err(HttpError::Refused { status: 502, code: "UPSTREAM".into(), message: "no answer".into() });
    let first = start(1);
    edit(&mut rt, move |s| s.mcp_fetched(first, refused()));
    assert!(rt.state.mcp_ui.sign_in_errors.is_empty(), "the first sign-in was cancelled");
    let second = start(2);
    edit(&mut rt, move |s| s.mcp_fetched(second, refused()));
    assert_eq!(rt.state.mcp_ui.sign_in_errors.get("whatsapp").map(String::as_str), Some("no answer"));
}

#[test]
fn a_sign_in_without_a_project_waits_on_the_browser_then_says_why_it_failed() {
    let mut rt = runtime_with(scene(crew::apps_scene), DESKTOP);
    assert!(shows(&rt, "Sign in") && !shows(&rt, "Sign in again"), "nobody ever signed in");
    tap(&mut rt, "sign-in");
    assert_eq!(posted(&rt.state, "/mcp-servers/oauth/start"), [json!({ "projectId": "", "serverUrl": "https://mcp.example.com/whatsapp" })]);
    assert!(shows(&rt, "Finish in your browser"));
    let start = Effect::StartMcpOAuth {
        project_id: String::new(),
        url: "https://mcp.example.com/whatsapp".into(),
        server_id: "whatsapp".into(),
        server_name: "WhatsApp Business".into(),
        flow: 1,
        deletions: 0,
    };
    let refused = HttpError::Refused { status: 502, code: "UPSTREAM".into(), message: "The sign-in page did not answer.".into() };
    edit(&mut rt, move |s| s.mcp_fetched(start, Err(refused)));
    assert!(shows(&rt, "Sign-in didn't finish.") && shows(&rt, "Try again"));
    assert!(!shows(&rt, "The sign-in page did not answer."), "the card keeps the server's words out");
    tap_settled(&mut rt, "crew-app-whatsapp");
    let line = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-app-problem"));
    assert_eq!(line.expect("the sheet says it too").text.as_deref(), Some("Sign-in didn't finish."));
    assert!(!shows(&rt, "The sign-in page did not answer."));
    tap_settled(&mut rt, "crew-app-details");
    assert!(shows(&rt, "The sign-in page did not answer."), "one press away");
    edit(&mut rt, |s| s.crew_apps.sheet = None);
    rt.settle_all();
    tap(&mut rt, "sign-in");
    assert_eq!(posted(&rt.state, "/mcp-servers/oauth/start").len(), 2);
    assert!(!shows(&rt, "Sign-in didn't finish."));
}

#[test]
fn the_paste_back_dialog_shows_over_crew() {
    let mut s = scene(crew::apps_scene);
    s.session.chat.acp.mcp_oauth_paste_back.insert(
        "whatsapp".into(),
        json!({ "projectId": "", "serverUrl": "https://mcp.example.com/whatsapp", "serverName": "WhatsApp Business", "authUrl": "https://example.com/authorize", "redirectUri": "http://127.0.0.1:4100/callback" }),
    );
    s.paste_sync();
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "mcp-paste-dialog-dialog"));
}

#[test]
fn abilities_opens_the_page_for_the_member_and_the_back_link_returns() {
    let mut s = scene(crew::about_scene);
    s.session.chat.acp.mcp_servers_loaded = true;
    s.select_about_tab(AboutTab::Abilities);
    let mut rt = runtime_with(s, DESKTOP);
    let member = rt.state.about_member_id().expect("a member's About");
    tap(&mut rt, "crew-about-add-app");
    assert!(present(&rt, "crew-apps-page"));
    assert_eq!((rt.state.crew_apps.member.clone(), rt.state.crew_apps.tab), (Some(member.clone()), Tab::All));
    tap(&mut rt, "crew-apps-back");
    assert_eq!((rt.state.about_member_id(), rt.state.crew_ui.about_tab), (Some(member), AboutTab::Abilities));
}

#[test]
fn a_device_that_only_watches_sees_the_page_with_its_controls_off() {
    let mut s = scene(crew::apps_all_scene);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-apps-view-only"));
    for key in ["sign-in", "crew-apps-by-link"] {
        assert!(is_disabled(&rt, key), "{key} is off");
    }
    // With a project open, so that only the view-only rule can turn Add off.
    let mut rt = page(None);
    assert!(!is_disabled(&rt, ADD_NOTES));
    edit(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
    assert_eq!(rt.state.catalog_block(), Some(Block::ViewOnly));
    assert!(is_disabled(&rt, ADD_NOTES));
}

#[test]
fn the_way_to_add_one_by_link_fits_a_phone() {
    for width in [320.0, PHONE.0] {
        let rt = runtime_with(scene(crew::apps_scene), (width, 844.0));
        let all = rt.elements();
        for words in ["Add one by link", "For an app that is not in the list"] {
            let line = all.iter().find(|e| e.text.as_deref() == Some(words)).expect(words);
            let [x, _, w, _] = line.rect;
            assert!(x >= 16.0 && x + w <= width - 16.0, "{words} at {width}: at {x} and {w} wide");
            assert!(!line.text_cut);
        }
    }
}

#[test]
fn adding_needs_no_project() {
    let rt = runtime_with(scene(crew::apps_all_scene), DESKTOP);
    assert!(!is_disabled(&rt, "crew-app-add-com.example/xendit"));
}

#[test]
fn every_state_draws_on_a_desktop_and_a_phone() {
    let states: [(fn(&mut State), &str); 18] = [
        (crew::apps_scene, "crew-app-gmail"),
        (crew::apps_all_scene, "crew-app-catalog-com.example/xendit"),
        (crew::apps_searching_scene, "crew-apps-searching"),
        (crew::apps_empty_scene, "crew-apps-empty"),
        (crew::apps_failed_scene, "crew-apps-catalog-failed"),
        (crew::apps_sheet_scene, "crew-app-sheet-dialog"),
        (crew::apps_connect_scene, "crew-app-always-asks"),
        (crew::apps_who_scene, "crew-app-who"),
        (crew::apps_sign_in_scene, "sign-in-error"),
        (crew::apps_found_scene, "crew-app-add-com.zapier/mcp"),
        (crew::apps_hidden_scene, "crew-apps-hidden"),
        (crew::apps_nothing_scene, "crew-apps-nothing-link"),
        (crew::apps_connect_details_scene, "consent-review"),
        (crew::apps_who_nobody_scene, "crew-app-pick-one"),
        (crew::apps_sheet_refused_scene, "crew-app-raw"),
        (crew::apps_remove_scene, "crew-app-ask-dialog"),
        (crew::apps_sign_out_scene, "crew-app-ask-dialog"),
        (crew::apps_who_free_scene, "crew-app-who"),
    ];
    for size in [DESKTOP, PHONE] {
        for (build, key) in states {
            assert!(present(&runtime_with(scene(build), size), key), "{key} at {size:?}");
        }
    }
}

/// What the catalog answers when it is asked for one app by its registry name.
fn listing(name: &str, state: &str) -> Value {
    let row = |name: &str| json!({ "name": name, "title": "Its MCP Server", "description": "x", "version": "1.0.0", "status": "active", "state": state, "defaultOption": { "kind": "remote", "index": 0 } });
    json!({ "items": [row(&format!("{name}-other")), row(name)], "nextCursor": null, "total": 2, "updatedAt": "2026-12-22T10:00:00Z", "sample": false })
}

#[test]
fn the_shelf_has_only_the_apps_this_computer_can_connect() {
    let mut rt = page(Some("mia"));
    let asked = |rt: &Runtime<State>| posted(&rt.state, "/mcp-catalog/search?query=com").len();
    assert_eq!(asked(&rt), 0);
    edit(&mut rt, |s| {
        s.crew_apps_tick();
    });
    let first = asked(&rt);
    assert!(first > 0, "the page asks for the shelf once the catalog has answered");
    edit(&mut rt, |s| {
        s.crew_apps_tick();
    });
    assert_eq!(asked(&rt), first, "and asks once");
    assert!(!present(&rt, "crew-apps-shelf"), "nothing is promised before it is known");

    answer(&mut rt, CatalogFetch::Shelf("com.notion/mcp".into()), listing("com.notion/mcp", "installable"));
    answer(&mut rt, CatalogFetch::Shelf("com.canva.mcp/mcp".into()), listing("com.canva.mcp/mcp", "needs-runtime"));
    answer(&mut rt, CatalogFetch::Shelf("com.stripe/mcp".into()), json!({ "items": [], "nextCursor": null, "total": 0, "updatedAt": null, "sample": false }));
    assert!(shows(&rt, "Works well with Mia") && present(&rt, "crew-app-add-com.notion/mcp"));
    for gone in ["com.canva.mcp/mcp", "com.stripe/mcp", "com.notion/mcp-other"] {
        assert!(!present(&rt, &format!("crew-app-add-{gone}")), "{gone}");
    }
    tap_settled(&mut rt, "crew-app-add-com.notion/mcp");
    assert!(shows(&rt, "Connect Notion for Mia"), "{:?}", texts(&rt));
    assert_eq!(posted(&rt.state, "/mcp-catalog/install/form")[0]["source"]["name"], "com.notion/mcp");
}

#[test]
fn what_does_not_run_here_is_one_line_at_the_end() {
    let rt = runtime_with(scene(crew::apps_hidden_scene), DESKTOP);
    assert!(shows(&rt, "12 more don't run on your computer."), "{:?}", texts(&rt));
    assert!(!present(&rt, "crew-app-catalog-com.example/odoo"));
}

#[test]
fn a_search_with_no_hit_offers_the_link() {
    let mut rt = runtime_with(scene(crew::apps_nothing_scene), DESKTOP);
    assert!(shows(&rt, "Nothing called \"kasir pintar\" yet."));
    tap(&mut rt, "crew-apps-nothing-link");
    assert!(rt.state.mcp_ui.dialog.is_some());
}

/// The line of an empty search has the button, so the page's last line does not say it again.
#[test]
fn a_search_with_no_hit_offers_the_link_once() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::apps_nothing_scene), size);
        assert!(present(&rt, "crew-apps-nothing-link") && !present(&rt, "crew-apps-by-link"), "{size:?}");
        let rt = runtime_with(scene(crew::apps_all_scene), size);
        assert!(present(&rt, "crew-apps-by-link"), "a list with apps keeps it at {size:?}");
    }
}

/// The words of a banner and of an empty list are as large as the rest of a phone's page.
#[test]
fn a_phone_reads_a_banner_and_an_empty_list_in_its_own_size() {
    let cases: [(fn(&mut State), &str, f32, f32); 3] = [
        (crew::apps_empty_scene, "No apps yet", 16.0, 14.0),
        (crew::apps_empty_scene, "Add one, then choose who can use it.", 15.0, 12.0),
        (crew::apps_who_scene, "It works. ", 15.0, 12.0),
    ];
    for (build, words, phone, desktop) in cases {
        for (size, want) in [(PHONE, phone), (DESKTOP, desktop)] {
            let rt = runtime_with(scene(build), size);
            let line = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|text| text.starts_with(words)));
            let line = line.unwrap_or_else(|| panic!("no {words:?} at {size:?}: {:?}", texts(&rt)));
            assert_eq!(line.text_style.map(|style| style.size), Some(want), "{words:?} at {size:?}");
        }
    }
}

/// Only the sample that comes with Troupe is here, and the download of the rest is off.
fn nothing_in_the_sample(s: &mut State) {
    crew::apps_nothing_scene(s);
    let catalog = json!({ "sample": true, "sync": { "state": "disabled" } });
    s.mcp_ui.catalog.status = CatalogStatus::Ready { catalog, requested: None };
}

#[test]
fn a_search_among_the_few_apps_of_the_sample_has_one_next_step() {
    let mut rt = runtime_with(scene(nothing_in_the_sample), DESKTOP);
    assert!(shows(&rt, "Nothing called \"kasir pintar\" yet. These are only a few apps."), "{:?}", texts(&rt));
    for again in ["crew-apps-sync", "crew-apps-nothing-link"] {
        assert!(!present(&rt, again), "{again} says it a second time");
    }
    assert!(present(&rt, "crew-apps-by-link"), "the way to add an app that is in no list stays");
    tap(&mut rt, "crew-apps-full-list");
    assert_eq!(posted(&rt.state, "/mcp-catalog/sync"), [json!({ "enabled": true })]);
}

#[test]
fn a_search_for_gmail_finds_the_app_that_reaches_it() {
    let rt = runtime_with(scene(crew::apps_found_scene), DESKTOP);
    assert!(present(&rt, "crew-app-add-com.zapier/mcp") && present(&rt, "crew-app-add-com.example/gmail"));
    assert!(shows(&rt, "Zapier") && shows(&rt, "Gmail"));
}

#[test]
fn the_cards_of_a_short_last_line_are_as_wide_as_the_others() {
    let rt = runtime_with(scene(crew::apps_scene), DESKTOP);
    let all = rt.elements();
    let width = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect[2];
    let (first, last) = (width("crew-app-gmail"), width("crew-app-calendar"));
    assert!((first - last).abs() < 0.5, "{first} and {last}");
}

#[test]
fn no_page_has_a_technical_word_before_someone_asks() {
    let scenes: [fn(&mut State); 12] = [
        crew::apps_scene,
        crew::apps_all_scene,
        crew::apps_found_scene,
        crew::apps_hidden_scene,
        crew::apps_nothing_scene,
        crew::apps_sheet_scene,
        crew::apps_sign_in_scene,
        crew::apps_connect_scene,
        crew::apps_who_scene,
        crew::apps_who_free_scene,
        crew::apps_remove_scene,
        crew::apps_sign_out_scene,
    ];
    for size in [DESKTOP, PHONE] {
        for build in scenes {
            for words in texts(&runtime_with(scene(build), size)) {
                // The address the app's work goes to is a fact of the consent, and stays exact.
                let low = words.to_lowercase().replace("mcp.example.com", "");
                let bad = ["mcp", "server", "json", "digest", "sha256", "npx", "authorization", "tools"].iter().find(|bad| low.contains(**bad));
                assert!(bad.is_none(), "{words:?} at {size:?}");
            }
        }
    }
}

#[test]
fn the_details_hold_everything_a_person_agrees_to() {
    let mut rt = at_consent(page(None));
    assert!(!shows(&rt, "@acme/notes"));
    assert!(shows(&rt, "Runs a program on your computer, which can do what you can do there"));
    tap_settled(&mut rt, "crew-app-details");
    for fact in ["npx", "-y", "@acme/notes", "1.2.0", "Launch digest sha256:abc"] {
        assert!(shows(&rt, fact), "{fact}: {:?}", texts(&rt));
    }
}

#[test]
fn a_warning_plain_words_cannot_carry_opens_the_details() {
    for (warning, open) in [("runs-local-code", false), ("runs-inline-code", true), ("mounts-sensitive-path", true), ("a-new-one", true)] {
        let mut s = scene(crew::apps_connect_scene);
        let Flow::Consent { plan, .. } = &mut s.mcp_ui.install.flow else { panic!("the consent step") };
        plan["consentView"]["warnings"] = json!([warning]);
        assert_eq!(present(&runtime_with(s, DESKTOP), "consent-review"), open, "{warning}");
    }
}

#[test]
fn the_last_step_has_the_ones_whose_job_fits_on_and_later_gives_it_to_nobody() {
    let mut rt = runtime_with(scene(crew::apps_who_scene), DESKTOP);
    assert_eq!(rt.state.crew_apps_picks(), ["bima"]);
    tap(&mut rt, "later");
    assert!(rt.state.mcp_ui.install.flow == Flow::Idle && upserts(&rt.state).is_empty());

    let mut rt = runtime_with(scene(crew::apps_who_scene), DESKTOP);
    tap(&mut rt, "done");
    let sent = upserts(&rt.state);
    assert_eq!((&sent[0].1["member"]["id"], &sent[0].1["member"]["mcpServers"]), (&json!("bima"), &json!(["sheets", "stripe"])));
}

#[test]
fn a_phones_buttons_have_room_for_a_finger() {
    let buttons: [(fn(&mut State), &str); 5] = [
        (crew::apps_scene, "sign-in"),
        (crew::apps_all_scene, "crew-app-add-com.example/xendit"),
        (crew::apps_nothing_scene, "crew-apps-nothing-link"),
        (crew::apps_connect_scene, "approve"),
        (crew::apps_who_scene, "done"),
    ];
    for (build, key) in buttons {
        let rt = runtime_with(scene(build), PHONE);
        let all = rt.elements();
        let [_, _, w, h] = all.iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
        assert!(w >= 72.0 && h >= 44.0, "{key}: {w} x {h}");
    }
}

#[test]
fn who_can_use_it_says_who_would_use_it_without_asking() {
    let count = |rt: &Runtime<State>, words: &str| texts(rt).iter().filter(|t| *t == words).count();
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::apps_who_free_scene), size);
        rt.settle_all();
        assert_eq!(count(&rt, "Uses it without asking"), 1, "Bima, who is on");
        assert_eq!(count(&rt, "Would use it without asking"), 1, "Leo, who is not");
        tap(&mut rt, "crew-app-member-leo-switch");
        assert_eq!(count(&rt, "Uses it without asking"), 2);
        assert_eq!(count(&runtime_with(scene(crew::apps_who_scene), size), "Uses it without asking"), 0, "everybody asks first");
    }
}

#[test]
fn an_app_goes_after_a_question_that_names_who_loses_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::apps_sheet_scene);
        s.mcp_ui.revision = Some(4);
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        tap_settled(&mut rt, "crew-app-remove");
        assert!(shows(&rt, "Remove Gmail?"));
        assert!(texts(&rt).iter().any(|t| t.starts_with("This takes it away from Leo, Mia and your chats in Code.")), "{:?}", texts(&rt));
        tap_settled(&mut rt, "cancel");
        assert!(!present(&rt, "crew-app-ask-dialog") && present(&rt, "crew-app-sheet-dialog"));
        assert!(calls(&rt.state, WsRequestType::StoreWrite).is_empty(), "nothing went");
        tap_settled(&mut rt, "crew-app-remove");
        tap_settled(&mut rt, "confirm");
        let sent = calls(&rt.state, WsRequestType::StoreWrite);
        let (_, saved) = sent.iter().rfind(|(_, p)| p["key"] == KEY).expect("the registry is saved");
        let left = saved["value"].to_string();
        assert!(!left.contains("gmail") && left.contains("whatsapp"), "{left}");
        assert!(!present(&rt, "crew-app-sheet-dialog") && !present(&rt, "crew-app-gmail"));
    }
}

#[test]
fn signing_out_says_first_that_it_is_for_everybody() {
    let mut rt = runtime_with(scene(crew::apps_sheet_scene), DESKTOP);
    rt.settle_all();
    let ended = |rt: &Runtime<State>| posted(&rt.state, "/mcp-servers/oauth/disconnect").len();
    tap_settled(&mut rt, "crew-app-sign-out");
    assert!(shows(&rt, "Sign out of Gmail?") && ended(&rt) == 0);
    assert!(shows(&rt, "This sign-in is for everybody. It ends for Leo, Mia and your chats in Code, until you sign in again. A chat that is open now keeps it until it starts again. A routine that looks into it can't run without it."));
    tap_settled(&mut rt, "confirm");
    assert!(ended(&rt) == 1 && present(&rt, "crew-app-sheet-dialog"), "the app stays");
}

#[test]
fn an_app_nobody_uses_does_not_say_that_the_crew_can_do_things_with_it() {
    let mut s = scene(crew::apps_sheet_scene);
    s.crew.members.iter_mut().for_each(|m| drop(m.rest.remove("mcpServers")));
    let rt = runtime_with(s, DESKTOP);
    let line = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-app-things"));
    assert_eq!(line.expect("the line beside On").text.as_deref(), Some("Nobody uses it yet"));
}

/// The host keeps a routine whose app is gone, and every check of it fails.
#[test]
fn both_questions_name_the_routines_that_look_into_the_app() {
    let asked = |build: fn(&mut State), names: &[&str]| {
        let mut s = scene(build);
        crew::checks_gmail(&mut s, names);
        texts(&runtime_with(s, PHONE)).into_iter().find(|t| t.starts_with("This ") && t.contains("your chats in Code")).expect("the question")
    };
    let remove = |names: &[&str]| asked(crew::apps_remove_scene, names);
    assert!(remove(&[]).ends_with("may still use it for a while."), "a routine without an app is not named");
    assert!(remove(&["Orders"]).ends_with(" “Orders” looks into it and can't run without it."));
    assert!(remove(&["Orders", "Mail"]).ends_with(" “Orders” and “Mail” look into it and can't run without it."));
    assert!(remove(&["A", "B", "C", "D", "E"]).ends_with(" “A”, “B”, “C” and 2 more look into it and can't run without it."));
    let out = asked(crew::apps_sign_out_scene, &["Orders"]);
    assert!(out.ends_with("A chat that is open now keeps it until it starts again. “Orders” looks into it and can't run without it."), "{out}");
}

/// The phone's own Back closes the question, then the sheet.
#[test]
fn back_closes_the_question_before_the_sheet() {
    let mut s = scene(crew::apps_remove_scene);
    assert!(s.close_crew_sheet() && s.crew_apps.asking.is_none() && s.crew_apps.sheet.is_some());
    assert!(s.close_crew_sheet() && s.crew_apps.sheet.is_none());
}

/// Gmail goes on another device while "Remove Gmail?" is open.
#[test]
fn a_question_about_an_app_that_went_does_not_open_over_another() {
    let mut rt = runtime_with(scene(crew::apps_remove_scene), DESKTOP);
    assert!(shows(&rt, "Remove Gmail?"));
    edit(&mut rt, |s| s.session.chat.acp.mcp_servers.retain(|o| crate::settings_mcp::id_of(o) != "gmail"));
    rt.settle_all();
    tap_settled(&mut rt, "crew-app-whatsapp");
    assert!(present(&rt, "crew-app-sheet-dialog") && !shows(&rt, "Remove WhatsApp Business?"));
}
