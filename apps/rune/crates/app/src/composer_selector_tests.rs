//! The selector's persistence at work: favorites keep React's key and shape with one write in
//! flight, and a saved model list whose read failed is asked again.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::{NavKey, SelectorAct};

use crate::composer::Host;
use crate::tests::loaded;

/// The store calls sent since `from`, as (call, key, value).
pub(super) fn store_calls(s: &crate::State, kind: WsRequestType, from: usize) -> Vec<(u64, String, Value)> {
    s.session.sync.sent[from..]
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((
                *call,
                payload["key"].as_str().unwrap_or_default().to_owned(),
                payload.get("value").map(|v| v.get("data").cloned().unwrap_or_else(|| v.clone())).unwrap_or(Value::Null),
            )),
            _ => None,
        })
        .collect()
}

fn ok(s: &mut crate::State, call: u64) {
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 1 }))) });
}

#[test]
fn composer_loads_the_catalog_on_the_control_socket_and_can_retry() {
    let mut s = loaded();
    s.connect(crate::host::Host::quiet());
    let catalog_calls = |s: &crate::State| store_calls(s, WsRequestType::ListAcpCatalog, 0);
    s.fetch_acp_catalog();
    let calls = catalog_calls(&s);
    assert_eq!(calls.len(), 1, "the agent picker works without relay HTTP");

    s.apply(Output::Status(client::link::Status::Live));
    s.fetch_acp_catalog();
    assert_eq!(catalog_calls(&s).len(), 1, "the read queued before sign-in is sent once");

    s.apply(Output::Reply { call: calls[0].0, result: Ok(None) });
    s.fetch_acp_catalog();
    let calls = catalog_calls(&s);
    assert_eq!(calls.len(), 2, "a missing catalog can be read again");

    s.apply(Output::Reply {
        call: calls[1].0,
        result: Err(WsError {
            code: "closed".into(),
            message: "The control socket closed.".into(),
            details: None,
        }),
    });
    let calls = catalog_calls(&s);
    assert_eq!(calls.len(), 3, "a dropped connection queues another read");

    let catalog = json!({ "agents": [{ "id": "opencode", "status": "ready" }] });
    s.apply(Output::Reply { call: calls[2].0, result: Ok(Some(catalog.clone())) });
    assert_eq!(s.session.composer.selector.acp_catalog, Some(catalog));
    s.fetch_acp_catalog();
    assert_eq!(catalog_calls(&s).len(), 3, "a successful read stays cached");
}

#[test]
fn a_host_switch_while_the_catalog_read_is_out_asks_the_next_host() {
    let mut s = loaded();
    s.connect(crate::host::Host::quiet());
    s.fetch_acp_catalog();
    assert_eq!(store_calls(&s, WsRequestType::ListAcpCatalog, 0).len(), 1);

    s.reset_for_host_switch();
    s.connect(crate::host::Host::quiet());
    assert_eq!(
        store_calls(&s, WsRequestType::ListAcpCatalog, 0).len(),
        1,
        "the next computer is asked for its catalog after the switch drops the first read"
    );
}

/// Answers the pending favorites read with `stored` (`None`: nothing stored yet).
fn answer_favorites_read(s: &mut crate::State, stored: Option<Value>) {
    let key = s.device_key("termul.favoriteModels.v1");
    let call = store_calls(s, WsRequestType::StoreRead, 0)
        .into_iter()
        .rev()
        .find(|(_, k, _)| *k == key)
        .map(|(c, _, _)| c)
        .expect("the favorites were read");
    let reply = match stored {
        Some(list) => json!({ "revision": 2, "value": { "_version": 1, "data": list } }),
        None => json!({ "revision": 0 }),
    };
    s.apply(Output::Reply { call, result: Ok(Some(reply)) });
}

fn star(model: &str) -> SelectorAct {
    SelectorAct::ToggleFavorite {
        config_id: "agent-1".into(),
        model_id: model.into(),
        options: None,
        in_favorites: false,
    }
}

#[test]
fn favorites_save_one_write_at_a_time_under_reacts_key() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(&host, star("opus"), &mut tx);
    assert!(store_calls(&s, WsRequestType::StoreWrite, from).is_empty(), "held until the stored list is read");
    answer_favorites_read(&mut s, None);
    let key = s.device_key("termul.favoriteModels.v1");
    let writes = store_calls(&s, WsRequestType::StoreWrite, from);
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].1, key);
    let first = &writes[0].2;
    assert_eq!(first.as_array().map(Vec::len), Some(1));
    assert_eq!(first[0]["configId"], "agent-1");
    assert_eq!(first[0]["modelId"], "opus");
    assert!(first[0]["addedAt"].as_str().is_some_and(|t| t.ends_with('Z')), "an ISO time");

    s.selector_act(&host, star("sonnet"), &mut tx);
    assert_eq!(store_calls(&s, WsRequestType::StoreWrite, from).len(), 1, "the second toggle waits for the first write");
    ok(&mut s, writes[0].0);
    let writes = store_calls(&s, WsRequestType::StoreWrite, from);
    assert_eq!(writes.len(), 2, "the queued toggle goes out after the reply");
    let models: Vec<&str> = writes[1].2.as_array().unwrap().iter().filter_map(|f| f["modelId"].as_str()).collect();
    assert_eq!(models, ["opus", "sonnet"], "the whole list, both starred");
    ok(&mut s, writes[1].0);
    assert_eq!(s.session.composer.selector.favorites.list().len(), 2);
}

#[test]
fn a_refused_favorite_write_rolls_the_star_back() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(&host, star("opus"), &mut tx);
    answer_favorites_read(&mut s, None);
    let writes = store_calls(&s, WsRequestType::StoreWrite, from);
    let error = WsError { code: "store_error".into(), message: "disk full".into(), details: None };
    s.apply(Output::Reply { call: writes[0].0, result: Err(error) });
    assert!(s.session.composer.selector.favorites.list().is_empty(), "the optimistic star is undone");
}

#[test]
fn a_saved_model_list_whose_read_failed_is_read_again() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([{ "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} }])));
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let catalog_key = s.device_key("agents/model-catalog/agent-1");
    let catalog_reads = |s: &crate::State, from: usize| -> Vec<u64> {
        store_calls(s, WsRequestType::StoreRead, from).into_iter().filter(|(_, k, _)| *k == catalog_key).map(|(c, _, _)| c).collect()
    };

    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    let reads = catalog_reads(&s, from);
    assert_eq!(reads.len(), 1, "opening the panel reads the agent's saved list");
    let error = WsError { code: "store_error".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: reads[0], result: Err(error) });
    assert!(!s.session.composer.selector.catalogs.is_read("agent-1"), "a failed read records nothing");

    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    let reads = catalog_reads(&s, from);
    assert_eq!(reads.len(), 1, "the next opening asks again");
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "revision": 0 }))) });
    assert!(s.session.composer.selector.catalogs.is_read("agent-1"), "an empty read is a result");

    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert!(catalog_reads(&s, from).is_empty(), "a resolved read is not repeated");
}

/// Answers the `acp/agents` read with `list`, as the host does.
fn read_agents(s: &mut crate::State, list: Value) {
    let call = store_calls(s, WsRequestType::StoreRead, 0)
        .into_iter()
        .rev()
        .find(|(_, k, _)| k == "shared/lww/acp/agents")
        .map(|(c, _, _)| c);
    match call {
        Some(call) => s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 3, "value": { "_version": 1, "data": list } }))) }),
        None => panic!("the agent configs were never read"),
    }
}

/// Agent 1 is saved; the host's catalog offers Gemini, not set up yet.
const SAVED: &str = r#"[{ "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} }]"#;
const GEMINI: &str = "acp-registry:gemini";

fn with_catalog() -> (crate::State, Host) {
    let mut s = loaded();
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    read_agents(&mut s, serde_json::from_str(SAVED).unwrap());
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": [
        { "id": "gemini", "name": "Gemini", "status": "ready", "installed": { "command": "gemini", "args": ["--acp"] } }
    ]}));
    (s, Host::Launcher("p-a".into()))
}

fn agents_writes(s: &crate::State, from: usize) -> Vec<(u64, Value)> {
    s.session.sync.sent[from..]
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == "shared/lww/acp/agents" => {
                Some((*call, payload.clone()))
            }
            _ => None,
        })
        .collect()
}

fn raw_agents(s: &crate::State) -> Vec<Value> {
    s.session.composer.agents.iter().map(|a| a.raw.clone()).collect()
}

fn seed_cached_catalog(s: &mut crate::State, updated_at: f64) {
    seed_cached_catalog_for(s, "agent-1", Some(updated_at));
}

fn seed_cached_catalog_at(s: &mut crate::State, updated_at: Option<f64>) {
    seed_cached_catalog_for(s, "agent-1", updated_at);
}

fn seed_cached_catalog_for(s: &mut crate::State, config_id: &str, updated_at: Option<f64>) {
    let mut cached = json!({
        "models": {
            "currentModelId": "old",
            "availableModels": [{ "modelId": "old", "name": "Old model" }]
        },
        "configOptions": [],
    });
    if let Some(updated_at) = updated_at {
        cached["updatedAt"] = json!(updated_at);
    }
    s.session.chat.acp.agent_options_cache.insert(config_id.to_owned(), cached);
}

fn prepare_key(config_id: &str) -> String {
    model::acp::State::prepare_key(config_id, "/w/alpha")
}

#[test]
fn a_stale_cached_catalog_stays_visible_while_it_refreshes() {
    let (mut s, host) = with_catalog();
    seed_cached_catalog(&mut s, 1.0);
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);

    let key = prepare_key("agent-1");
    assert!(
        s.session.chat.acp.preparing_chat_keys.contains_key(&key),
        "the stale provider is silently read again"
    );
    let ctx = s.selector_ctx(&host);
    let projection = s.selector_projection(&host, &ctx);
    match projection.view {
        model::selector::PanelView::Effective { catalog: Some(catalog), .. } => {
            assert_eq!(catalog.options.iter().map(|m| m.value.as_str()).collect::<Vec<_>>(), ["old"]);
        }
        other => panic!("the cached rows stay on screen: {other:?}"),
    }
    assert!(
        s.session.composer.selector.catalog_refreshes.contains(&key),
        "the automatic check runs once per warm key"
    );
}

#[test]
fn a_cached_catalog_without_a_timestamp_is_stale() {
    let (mut s, host) = with_catalog();
    seed_cached_catalog_at(&mut s, None);
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert!(
        s.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")),
        "a catalog saved before timestamps counts as stale"
    );
}

#[test]
fn a_fresh_cached_catalog_is_not_read_again() {
    let (mut s, host) = with_catalog();
    seed_cached_catalog(&mut s, crate::ids::now_ms());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert!(
        !s.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")),
        "a catalog newer than five minutes is enough"
    );
}

#[test]
fn the_refresh_button_forces_the_viewed_provider_to_read_its_models_again() {
    let (mut s, host) = with_catalog();
    seed_cached_catalog(&mut s, crate::ids::now_ms());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert!(!s.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")));

    s.selector_act(&host, SelectorAct::RefreshModels, &mut tx);
    assert!(
        s.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")),
        "manual refresh starts a fresh warm prepare"
    );
    let ctx = s.selector_ctx(&host);
    let projection = s.selector_projection(&host, &ctx);
    assert!(
        s.selector_refresh_target(&ctx, &projection).as_deref() == Some("agent-1"),
        "the launcher's viewed provider is refreshable"
    );
}

#[test]
fn a_manual_refresh_toasts_a_non_spawn_failure_once() {
    let (mut s, host) = with_catalog();
    seed_cached_catalog(&mut s, crate::ids::now_ms());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::RefreshModels, &mut tx);

    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the refresh starts the agent");
    s.apply(Output::Reply { call: spawn.0, result: Ok(Some(json!({ "agentId": "agent-a", "capabilities": {} }))) });
    s.flush_chat();
    let create = store_calls_of(&s, WsRequestType::CreateSession).pop().expect("the refresh opens its warm session");
    let error = WsError { code: "provider_quota_exceeded".into(), message: "quota exceeded".into(), details: None };
    s.apply(Output::Reply { call: create.0, result: Err(error) });
    s.flush_chat();

    let key = prepare_key("agent-1");
    assert!(!s.session.chat.acp.preparing_chat_keys.contains_key(&key), "the failed refresh settled");
    assert!(s.session.composer.selector.manual_catalog_refreshes.is_empty(), "the manual watch is done");
    let titles: Vec<&str> = s.toasts.visible().iter().map(|toast| toast.title.as_str()).collect();
    assert_eq!(titles.len(), 1, "the refresh failure is heard once: {titles:?}");
    assert!(!titles[0].is_empty());
}

#[test]
fn a_live_chats_own_catalog_is_not_refreshed() {
    let (mut rt, host) = live_chat_panel();
    rt.state
        .session
        .chat
        .acp
        .config_to_live_agent
        .insert("agent-1\0/w/alpha".into(), json!("agent-a"));
    let ctx = rt.state.selector_ctx(&host);
    let current = ctx.current.clone().expect("the live chat has an agent");
    seed_cached_catalog_for(&mut rt.state, &current, None);
    let mut tx = rune::Tx::default();
    rt.state.selector_act(&host, SelectorAct::Open(false), &mut tx);
    rt.state.selector_act(&host, SelectorAct::Open(true), &mut tx);

    assert!(
        !rt.state.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key(&current)),
        "the running session owns its advertised list"
    );
    let ctx = rt.state.selector_ctx(&host);
    let projection = rt.state.selector_projection(&host, &ctx);
    assert_eq!(rt.state.selector_refresh_target(&ctx, &projection), None);
}

#[test]
fn setup_saves_the_agent_list_over_its_revision_and_rolls_back_when_refused() {
    let (mut s, host) = with_catalog();
    let before = raw_agents(&s);
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(GEMINI.into()), &mut tx);

    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    let writes = agents_writes(&s, from);
    assert_eq!(writes.len(), 1, "one write of the whole list");
    assert_eq!(writes[0].1["baseRevision"], 3, "over the revision read");
    let ids: Vec<&str> = writes[0].1["value"]["data"].as_array().unwrap().iter().filter_map(|c| c["id"].as_str()).collect();
    assert_eq!(ids, ["agent-1", GEMINI], "Gemini is appended to the saved list");
    assert_eq!(raw_agents(&s).len(), 2, "the list shows it at once");
    assert_eq!(s.draft(&host).map(|d| d.selector.setup_save.clone()), Some(model::selector::SaveState::Saving));

    let error = WsError { code: "store_error".into(), message: "disk full".into(), details: None };
    s.apply(Output::Reply { call: writes[0].0, result: Err(error) });
    assert_eq!(
        s.draft(&host).map(|d| d.selector.setup_save.clone()),
        Some(model::selector::SaveState::Failed { message: "disk full".into() }),
        "the setup screen shows the failure"
    );
    assert_eq!(raw_agents(&s), before, "the list is restored exactly as read");
    assert!(s.toasts.visible().is_empty(), "no generic settings toast");
}

#[test]
fn a_saved_agent_starts_and_signs_in_with_a_typed_key_then_starts_again() {
    let (mut s, host) = with_catalog();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(GEMINI.into()), &mut tx);
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    let writes = agents_writes(&s, from);
    s.apply(Output::Reply { call: writes[0].0, result: Ok(Some(json!({ "revision": 4 }))) });
    s.flush_chat();
    assert_eq!(s.draft(&host).map(|d| d.selector.setup_save.clone()), Some(model::selector::SaveState::Idle));

    // The save starts the agent in the project folder.
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the saved agent starts");
    assert_eq!(spawn.1["config"]["configId"], GEMINI);
    let methods = json!([{ "id": "gemini-key", "name": "Use an API key", "type": "agent", "takesApiKey": true }]);
    s.apply(Output::Reply { call: spawn.0, result: Ok(Some(json!({ "agentId": "agent-g", "capabilities": {}, "authMethods": methods }))) });
    s.flush_chat();
    // Its session asks for a sign-in.
    let key = model::acp::State::prepare_key(GEMINI, "/w/alpha");
    s.session.chat.acp.prepare_chat_errors.insert(key, json!({ "category": "auth", "label": "Sign in to Gemini", "detail": "" }));
    let draft = s.draft(&host).expect("draft");
    let view = s.selector_setup_view(&host, draft).expect("the setup screen");
    assert!(matches!(view.phase, model::selector::SetupPhase::SignIn { .. }), "{:?}", view.phase);
    let sign = view.sign_in.expect("sign-in actions");
    assert_eq!(sign.methods.iter().map(|m| (m.id.as_str(), m.kind.as_str())).collect::<Vec<_>>(), [("gemini-key", "api-key")]);

    s.draft_mut(&host).selector_api_key = rune::TextEdit::new("sk-typed-key");
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::SignInApiKey { config_id: GEMINI.into(), method_id: "gemini-key".into() }, &mut tx);
    s.flush_chat();
    let auth = store_calls_of(&s, WsRequestType::AuthenticateAgent);
    let (auth_call, payload) = auth.last().cloned().expect("authenticate goes to the host");
    assert_eq!(payload, json!({ "agentId": "agent-g", "methodId": "gemini-key", "apiKey": "sk-typed-key" }));
    assert!(s.draft(&host).is_some_and(|d| d.selector_api_key.text.is_empty()), "the typed key is not kept");
    assert!(s.session.sync.sent.len() > from);

    let before = s.session.sync.sent.len();
    s.apply(Output::Reply { call: auth_call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    assert!(s.session.composer.selector.signing_in.is_empty(), "the method stops spinning");
    let again = s.session.sync.sent[before..].iter().any(|c| {
        matches!(c, Command::Call { kind: WsRequestType::CreateSession | WsRequestType::SpawnAgent, .. })
    });
    assert!(again, "the agent starts again after the sign-in");
}

/// The calls of `kind` sent so far, with their ids.
fn store_calls_of(s: &crate::State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_star_tapped_before_the_favorites_read_never_shrinks_the_stored_list() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, star("opus"), &mut tx);
    assert!(store_calls(&s, WsRequestType::StoreWrite, from).is_empty(), "no write before the read lands");
    assert!(s.session.composer.selector.favorites.contains(&model::selector::favorite_key("agent-1", "opus", None)), "the star shows");

    let stored = json!([
        { "configId": "agent-1", "modelId": "sonnet", "addedAt": "2026-11-01T00:00:00.000Z" },
        { "configId": "agent-2", "modelId": "gpt", "addedAt": "2026-11-02T00:00:00.000Z" }
    ]);
    answer_favorites_read(&mut s, Some(stored));
    let writes = store_calls(&s, WsRequestType::StoreWrite, from);
    assert_eq!(writes.len(), 1);
    let mut models: Vec<&str> = writes[0].2.as_array().unwrap().iter().filter_map(|f| f["modelId"].as_str()).collect();
    models.sort_unstable();
    assert_eq!(models, ["gpt", "opus", "sonnet"], "the stored list plus the new star");
}

#[test]
fn a_failed_favorites_read_writes_nothing_and_is_asked_again() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(&host, star("opus"), &mut tx);
    let key = s.device_key("termul.favoriteModels.v1");
    let reads = |s: &crate::State| store_calls(s, WsRequestType::StoreRead, from).into_iter().filter(|(_, k, _)| *k == key).count();
    assert_eq!(reads(&s), 1);
    let (call, _, _) = store_calls(&s, WsRequestType::StoreRead, from).into_iter().rfind(|(_, k, _)| *k == key).unwrap();
    let error = WsError { code: "store_error".into(), message: "busy".into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
    assert!(store_calls(&s, WsRequestType::StoreWrite, from).is_empty(), "a failed read never writes");
    let due = s.selector_tick(s.now).expect("a retry is scheduled");
    assert_eq!(reads(&s), 1, "not before its time");
    s.selector_tick(due);
    assert_eq!(reads(&s), 2, "the read is asked again");
    answer_favorites_read(&mut s, None);
    assert_eq!(store_calls(&s, WsRequestType::StoreWrite, from).len(), 1, "then the held star is written");
}

#[test]
fn reads_lost_before_the_link_are_asked_again_on_connect() {
    let mut s = loaded();
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    let fav_key = s.device_key("termul.favoriteModels.v1");
    let catalog_key = s.device_key("agents/model-catalog/agent-1");
    let count = |s: &crate::State, key: &str| store_calls(s, WsRequestType::StoreRead, 0).iter().filter(|(_, k, _)| k == key).count();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert_eq!((count(&s, &fav_key), count(&s, &catalog_key)), (1, 1));
    // Those calls never answer (no link yet); reopening asks for nothing while they look out.
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert_eq!((count(&s, &fav_key), count(&s, &catalog_key)), (1, 1));
    // A new link clears both flags, so the next opening reads again.
    s.begin();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    assert_eq!((count(&s, &fav_key), count(&s, &catalog_key)), (2, 2));
}

#[test]
fn the_launchers_model_pick_is_applied_to_its_new_chat() {
    // As `new_chat_tests`: alpha shown, its reads answered, one agent picked.
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1", "mode": "acp" })));
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::PickModel { config_id: None, model_id: "opus".into(), values: None }, &mut tx);
    assert!(s.session.composer.selector.launcher_picks.contains_key(&host), "the pick waits for the launch");
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    crate::launch_claim_tests::no_saved_picks(&mut s, "agent-1");
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9" }))));
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9", "models": models }))));
    s.flush_chat();
    let set = store_calls_of(&s, WsRequestType::SetModel);
    assert_eq!(set.last().map(|(_, p)| (p["sessionId"].clone(), p["modelId"].clone())), Some((json!("chat-9"), json!("opus"))));
    assert!(s.session.composer.selector.launcher_picks.is_empty(), "the pick is used once");
    // The first prompt waits until the pick is applied (`AgentLauncher` awaits it).
    assert!(store_calls_of(&s, WsRequestType::SendPrompt).is_empty(), "the prompt waits for the model");
    let (call, _) = set.last().cloned().expect("set_model sent");
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    assert_eq!(store_calls_of(&s, WsRequestType::SendPrompt).len(), 1, "then the prompt goes");
    assert!(s.session.composer.launch_holds.is_empty());
}

#[test]
fn a_message_sent_while_a_launch_applies_its_model_waits_behind_the_first_prompt() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1", "mode": "acp" })));
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    s.selector_act(&host, SelectorAct::PickModel { config_id: None, model_id: "opus".into(), values: None }, &mut rune::Tx::default());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    crate::launch_claim_tests::no_saved_picks(&mut s, "agent-1");
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9" }))));
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9", "models": models }))));
    s.flush_chat();
    let (call, _) = store_calls_of(&s, WsRequestType::SetModel).last().cloned().expect("set_model sent");

    s.session.chat.loaded.insert("chat-9".into());
    let chat = Host::Chat("chat-9".into());
    s.draft_mut(&chat).edit.insert("also test it");
    s.composer_send(&chat);
    s.flush_chat();
    assert!(store_calls_of(&s, WsRequestType::SendPrompt).is_empty(), "it waits for the first prompt");
    assert_eq!(s.session.chat.acp.prompt_queues["chat-9"].len(), 1, "in the queue, where the user sees it");

    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    let sent = store_calls_of(&s, WsRequestType::SendPrompt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["content"][0]["text"], "go");
    assert_eq!(s.session.chat.acp.prompt_queues["chat-9"].len(), 1, "it goes after that turn");
}

/// A launch from alpha's launcher with the agent's saved record: the new session lists sonnet
/// (current) and opus. Returns the state and the `set_model` calls.
fn launch_with_saved(saved: Value, pick: Option<SelectorAct>, options: Value) -> (crate::State, Vec<(u64, Value)>) {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1", "mode": "acp" })));
    s.session.chat.saved_picks.insert("agent-1".into(), crate::controls::SavedPicks::Read(saved));
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    if let Some(act) = pick {
        s.selector_act(&host, act, &mut rune::Tx::default());
    }
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9" }))));
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9", "models": models, "configOptions": options }))));
    s.flush_chat();
    let set = store_calls_of(&s, WsRequestType::SetModel);
    (s, set)
}

#[test]
fn a_new_chat_starts_on_the_saved_model_the_launcher_shows() {
    let (s, set) = launch_with_saved(json!({ "modelId": "opus" }), None, json!([]));
    assert_eq!(set.last().map(|(_, p)| (p["sessionId"].clone(), p["modelId"].clone())), Some((json!("chat-9"), json!("opus"))));
    assert!(store_calls_of(&s, WsRequestType::SendPrompt).is_empty(), "the first prompt waits for the saved model");
}

#[test]
fn a_saved_model_the_new_session_does_not_list_is_dropped() {
    let (s, set) = launch_with_saved(json!({ "modelId": "gone" }), None, json!([]));
    assert!(set.is_empty(), "no set_model for a model the session does not list");
    assert_eq!(store_calls_of(&s, WsRequestType::SendPrompt).len(), 1, "the prompt goes on the agent's model");
}

#[test]
fn an_option_picked_in_the_launcher_keeps_the_saved_model() {
    let act = SelectorAct::SetOption { option_id: "effort".into(), value: "high".into() };
    let (_, set) = launch_with_saved(json!({ "modelId": "opus" }), Some(act), json!([]));
    assert_eq!(set.last().map(|(_, p)| p["modelId"].clone()), Some(json!("opus")), "the saved model still applies");
}

/// A permission option (a mode) and an effort option (follows the model).
fn permission_and_effort() -> Value {
    json!([
        { "id": "permission", "name": "Permission", "category": "mode", "type": "select", "currentValue": "default",
          "options": [{ "value": "default", "name": "Default" }, { "value": "bypassPermissions", "name": "Bypass" }] },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium",
          "options": [{ "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" }] }
    ])
}

#[test]
fn a_permission_saved_per_model_does_not_undo_the_agent_wide_one() {
    // An older launcher saved the permission under the model too; a chat then set it back.
    // Sonnet is the session's current model, so the values go out at once.
    let saved = json!({
        "modelId": "sonnet",
        "configValues": { "permission": "default" },
        "modelValues": { "sonnet": { "permission": "bypassPermissions", "effort": "high" } }
    });
    let (s, _) = launch_with_saved(saved, None, permission_and_effort());
    let set: Vec<(Value, Value)> = store_calls_of(&s, WsRequestType::SetConfigOption)
        .into_iter()
        .map(|(_, p)| (p["configId"].clone(), p["valueId"].clone()))
        .collect();
    assert_eq!(set, vec![(json!("effort"), json!("high"))], "the model's effort applies; the agent-wide permission stays");
}

#[test]
fn the_launcher_saves_only_model_scoped_options_per_model() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1", "mode": "acp" })));
    let models = json!({ "currentModelId": "opus", "availableModels": [{ "modelId": "opus", "name": "Opus" }] });
    s.session.chat.acp.agent_options_cache.insert("agent-1".into(), json!({ "models": models, "modes": null, "configOptions": permission_and_effort() }));
    s.session.chat.saved_picks.insert("agent-1".into(), crate::controls::SavedPicks::Read(json!({})));
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::SetOption { option_id: "permission".into(), value: "bypassPermissions".into() }, &mut tx);
    s.selector_act(&host, SelectorAct::SetOption { option_id: "effort".into(), value: "high".into() }, &mut tx);
    let Some(crate::controls::SavedPicks::Read(saved)) = s.session.chat.saved_picks.get("agent-1") else { panic!("the record was read") };
    assert_eq!(saved["configValues"]["permission"], json!("bypassPermissions"));
    assert_eq!(saved["modelValues"], json!({ "opus": { "effort": "high" } }), "the permission is not saved per model");
}

#[test]
fn the_launcher_shows_the_agents_modes_and_starts_the_chat_in_the_picked_one() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(serde_json::from_str(SAVED).unwrap()));
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1", "mode": "acp" })));
    let modes = json!({ "currentModeId": "default", "availableModes": [
        { "id": "default", "name": "Default" }, { "id": "bypassPermissions", "name": "Bypass Permissions" }
    ]});
    s.session.chat.acp.agent_options_cache.insert("agent-1".into(), json!({ "models": null, "modes": modes, "configOptions": [] }));
    s.session.chat.saved_picks.insert("agent-1".into(), crate::controls::SavedPicks::Read(json!({})));
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    let shown = s.mode_view(&host).expect("the launcher shows the mode chip");
    assert_eq!((shown.current.as_str(), shown.modes.len()), ("default", 2));

    s.composer_control(&host, ui::composer::controls::ControlAct::Mode("bypassPermissions".into()));
    assert_eq!(s.mode_view(&host).map(|m| m.current), Some("bypassPermissions".into()), "the chip shows the pick");
    let saved = match s.session.chat.saved_picks.get("agent-1") {
        Some(crate::controls::SavedPicks::Read(saved)) => saved["modeId"].clone(),
        other => panic!("the saved picks were read: {other:?}"),
    };
    assert_eq!(saved, json!("bypassPermissions"), "the pick is saved as the agent's choice");

    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9" }))));
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9", "modes": modes }))));
    s.flush_chat();
    let set = store_calls_of(&s, WsRequestType::SetMode);
    assert_eq!(set.last().map(|(_, p)| (p["sessionId"].clone(), p["modeId"].clone())), Some((json!("chat-9"), json!("bypassPermissions"))));
}

#[test]
fn a_launch_prompt_held_for_picks_that_never_settle_goes_after_the_timeout() {
    let mut s = crate::tests::showing_alpha();
    s.session.composer.launch_holds.insert(
        1,
        crate::launch::LaunchHold {
            session_id: "chat-9".into(),
            send: Some(ui::composer::Send::Text { text: "go".into() }),
            since: 0.0,
            awaiting: None,
        },
    );
    assert_eq!(s.launch_holds_tick(10.0), Some(30.0), "it waits");
    assert_eq!(s.launch_holds_tick(31.0), None);
    assert!(s.session.composer.launch_holds.is_empty(), "the hold is released");
}

#[test]
fn arrows_move_the_search_highlight_and_enter_picks_the_row() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([
        { "id": "cfg-x", "name": "Zeta" },
        { "id": "cfg-a", "name": "Alpha One" },
        { "id": "cfg-b", "name": "Alpha Two" }
    ])));
    let host = Host::Launcher("p-a".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.draft_mut(&host).selector_search = rune::TextEdit::new("alpha");
    s.selector_act(&host, SelectorAct::SearchChanged, &mut tx);
    let hl = |s: &crate::State| s.selector_projection(&host, &s.selector_ctx(&host)).highlight;
    assert_eq!(hl(&s), Some(0), "a search starts on its first match");
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Down), &mut tx);
    assert_eq!(hl(&s), Some(1));
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Down), &mut tx);
    assert_eq!(hl(&s), Some(0), "Down wraps to the first row");
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Up), &mut tx);
    assert_eq!(hl(&s), Some(1), "Up wraps to the last row");
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Enter), &mut tx);
    assert_eq!(s.session.composer.picked.as_deref(), Some("cfg-b"), "Enter picks the highlighted agent");
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Escape), &mut tx);
    s.selector_act(&host, SelectorAct::SearchKey(NavKey::Escape), &mut tx);
    assert!(!s.draft(&host).is_some_and(|d| d.agent_open), "Escape closes the panel");
}

#[test]
fn a_typed_api_key_is_never_drawn() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(GEMINI.into()), &mut tx);
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    let writes = agents_writes(&s, from);
    s.apply(Output::Reply { call: writes[0].0, result: Ok(Some(json!({ "revision": 4 }))) });
    s.flush_chat();
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the saved agent starts");
    let methods = json!([{ "id": "gemini-key", "name": "Use an API key", "type": "agent", "takesApiKey": true }]);
    s.apply(Output::Reply { call: spawn.0, result: Ok(Some(json!({ "agentId": "agent-g", "capabilities": {}, "authMethods": methods }))) });
    s.flush_chat();
    let key = model::acp::State::prepare_key(GEMINI, "/w/alpha");
    s.session.chat.acp.prepare_chat_errors.insert(key, json!({ "category": "auth", "label": "Sign in to Gemini", "detail": "" }));
    const SECRET: &str = "sk-live-0123456789";
    s.draft_mut(&host).selector_api_key = rune::TextEdit::new(SECRET);

    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-apikey-gemini-key"))),
        "the sign-in screen shows its API key field"
    );
    for e in &elements {
        for shown in [e.text.as_deref(), e.label.as_deref()].into_iter().flatten() {
            assert!(!shown.contains(SECRET) && !shown.contains("0123456789"), "the key is drawn in {:?}: {shown}", e.key);
        }
    }
    assert_eq!(rt.state.draft(&host).map(|d| d.selector_api_key.text.clone()).as_deref(), Some(SECRET), "the real value stays for submit");
}

/// Saves and starts Gemini from the picker, then presses its API-key sign-in.
fn picker_signing_in() -> (crate::State, Host, u64) {
    let (mut s, host) = with_catalog();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.selector_act(&host, SelectorAct::OpenSetup(GEMINI.into()), &mut tx);
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::SetupStart, &mut tx);
    let writes = agents_writes(&s, from);
    s.apply(Output::Reply { call: writes[0].0, result: Ok(Some(json!({ "revision": 4 }))) });
    s.flush_chat();
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the saved agent starts");
    let methods = json!([{ "id": "gemini-key", "name": "Use an API key", "type": "agent", "takesApiKey": true }]);
    s.apply(Output::Reply { call: spawn.0, result: Ok(Some(json!({ "agentId": "agent-g", "capabilities": {}, "authMethods": methods }))) });
    s.flush_chat();
    s.draft_mut(&host).selector_api_key = rune::TextEdit::new("sk-typed-key");
    s.selector_act(&host, SelectorAct::SignInApiKey { config_id: GEMINI.into(), method_id: "gemini-key".into() }, &mut tx);
    s.flush_chat();
    let (call, _) = store_calls_of(&s, WsRequestType::AuthenticateAgent).pop().expect("authenticate goes to the host");
    (s, host, call)
}

#[test]
fn the_shared_sign_in_dialog_names_the_pickers_agent() {
    let (s, _, _) = picker_signing_in();
    assert_eq!(s.agent_auth_name("agent-g"), "Gemini", "the agent's prompts name it, not \"Agent\"");
    assert_eq!(s.agent_auth_name("agent-other"), "Agent");
}

#[test]
fn a_failed_picker_sign_in_stays_on_its_step_and_starts_nothing() {
    let (mut s, host, call) = picker_signing_in();
    let before = s.session.sync.sent.len();
    let error = WsError { code: "auth_failed".into(), message: "Invalid API key".into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
    s.flush_chat();
    assert!(s.session.composer.selector.signing_in.is_empty(), "the method stops spinning");
    let restarted = s.session.sync.sent[before..]
        .iter()
        .any(|c| matches!(c, Command::Call { kind: WsRequestType::CreateSession | WsRequestType::SpawnAgent, .. }));
    assert!(!restarted, "a failed sign-in does not start the agent again");
    assert_eq!(s.draft(&host).and_then(|d| d.selector.setup_config_id.clone()).as_deref(), Some(GEMINI), "the setup stays open");
}

#[test]
fn another_agents_authenticate_does_not_settle_the_pickers() {
    let (mut s, _, _) = picker_signing_in();
    // An authenticate of another agent (an account dialog's, say) settles on its own.
    s.acp_step(model::acp::Event::AuthenticateAgent("agent-other".into(), "oauth".into(), None));
    s.flush_chat();
    let (call, payload) = store_calls_of(&s, WsRequestType::AuthenticateAgent).pop().expect("the other authenticate");
    assert_eq!(payload["agentId"], "agent-other");
    s.apply(Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    assert_eq!(s.session.composer.selector.signing_in.values().next().map(|sign| sign.agent_id.as_str()), Some("agent-g"), "still signing in");
}

/// The launcher's panel for agent 1, opened in alpha, as the projection draws it.
fn launcher_view(s: &crate::State, host: &Host) -> model::selector::PanelView {
    let ctx = s.selector_ctx(host);
    s.selector_projection(host, &ctx).view
}

/// Opens the launcher's panel and answers agent 1's saved-list read with `stored`.
fn open_with_saved(s: &mut crate::State, host: &Host, stored: Option<Value>) {
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(host, SelectorAct::Open(true), &mut tx);
    let key = s.device_key("agents/model-catalog/agent-1");
    let call = store_calls(s, WsRequestType::StoreRead, from)
        .into_iter()
        .find(|(_, k, _)| *k == key)
        .map(|(c, _, _)| c)
        .expect("the saved list is read");
    let reply = match stored {
        Some(v) => json!({ "revision": 1, "value": { "_version": 1, "data": v } }),
        None => json!({ "revision": 0 }),
    };
    s.apply(Output::Reply { call, result: Ok(Some(reply)) });
    s.flush_chat();
}

#[test]
fn a_launcher_agent_never_run_here_loads_its_models_instead_of_saying_it_has_none() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    open_with_saved(&mut s, &host, None);

    // `AgentLauncher` warms the agent; the panel says so while it starts.
    let view = launcher_view(&s, &host);
    assert!(matches!(view, model::selector::PanelView::Loading { .. }), "{view:?}");
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the launcher's agent starts silently");
    assert_eq!(spawn.1["config"]["configId"], "agent-1");
    s.apply(Output::Reply { call: spawn.0, result: Ok(Some(json!({ "agentId": "agent-a", "capabilities": {} }))) });
    s.flush_chat();
    let (create, _) = store_calls_of(&s, WsRequestType::CreateSession).pop().expect("its warm session");
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    s.apply(Output::Reply { call: create, result: Ok(Some(json!({ "sessionId": "warm-a", "models": models }))) });
    s.flush_chat();

    match launcher_view(&s, &host) {
        model::selector::PanelView::Effective { catalog: Some(catalog), .. } => {
            let names: Vec<&str> = catalog.options.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(names, ["Sonnet", "Opus"]);
        }
        other => panic!("the warm session's models are listed: {other:?}"),
    }
}

#[test]
fn a_saved_model_list_is_listed_without_starting_the_agent() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let saved = json!({ "models": { "currentModelId": "opus", "availableModels": [
        { "modelId": "opus", "name": "Opus" }
    ]}, "updatedAt": crate::ids::now_ms() });
    open_with_saved(&mut s, &host, Some(saved));
    assert!(store_calls_of(&s, WsRequestType::SpawnAgent).is_empty(), "a fresh saved list needs no agent");
    match launcher_view(&s, &host) {
        model::selector::PanelView::Effective { catalog: Some(catalog), .. } => assert_eq!(catalog.options[0].name, "Opus"),
        other => panic!("the saved list is listed: {other:?}"),
    }
}

#[test]
fn a_stale_saved_model_list_stays_visible_while_it_refreshes() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let saved = json!({ "models": { "currentModelId": "opus", "availableModels": [
        { "modelId": "opus", "name": "Opus" }
    ]}, "updatedAt": 1 });
    open_with_saved(&mut s, &host, Some(saved));

    assert!(
        s.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")),
        "the stale saved list is read again"
    );
    match launcher_view(&s, &host) {
        model::selector::PanelView::Effective { catalog: Some(catalog), .. } => assert_eq!(catalog.options[0].name, "Opus"),
        other => panic!("the saved list stays on screen: {other:?}"),
    }
}

#[test]
fn a_launcher_agent_that_fails_to_start_shows_the_error_and_retries() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    open_with_saved(&mut s, &host, None);
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("the launcher's agent starts silently");
    let error = WsError { code: "spawn_failed".into(), message: "exit 1".into(), details: None };
    s.apply(Output::Reply { call: spawn.0, result: Err(error) });
    s.flush_chat();
    match launcher_view(&s, &host) {
        model::selector::PanelView::Error { title, status: Some(status), .. } => {
            assert!(!title.is_empty(), "the start failure is named");
            assert!(status.can_retry, "Try again is offered");
        }
        other => panic!("the start failure is shown: {other:?}"),
    }
    let spawns = store_calls_of(&s, WsRequestType::SpawnAgent).len();
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::RetryModels, &mut tx);
    s.flush_chat();
    assert!(store_calls_of(&s, WsRequestType::SpawnAgent).len() > spawns, "Try again starts the agent again");
    assert!(matches!(launcher_view(&s, &host), model::selector::PanelView::Loading { .. }));
}

#[test]
fn the_pickers_agent_tabs_and_chip_draw_each_agents_logo_not_a_generic_robot() {
    let (mut s, host) = with_catalog();
    s.agents_loaded(Some(json!([
        { "id": "acp-registry:claude-acp", "name": "Claude Agent", "templateId": "claude-acp", "command": "claude-acp", "args": [], "env": {} },
        { "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} }
    ])));
    s.open_new_chat(None, None, "test");
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);

    // `TabGlyph`: the registry logo resolves for the Claude tab.
    let ctx = s.selector_ctx(&host);
    let projection = s.selector_projection(&host, &ctx);
    let claude = projection.all_tabs.iter().find(|t| t.config_id == "acp-registry:claude-acp").expect("the Claude tab");
    let data = ui::composer::selector::tab_icon_data(claude);
    assert!(s.agent_icons.resolve(data.input()).svg.is_some_and(|svg| svg.contains("<svg")), "Claude's logo resolves");
    // The composer chip is an `AgentGlyph` too: it resolves the same logo, and with no SVG it
    // draws `Bot`, never a letter tile.
    let chip = crate::agent_icons::shown_data(&s, &host).expect("the chip's agent");
    assert!(s.agent_icons.resolve(chip.input()).svg.is_some_and(|svg| svg.contains("<svg")), "the chip resolves the launcher's agent logo");

    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    let elements = rt.elements();
    // With no image cache in tests the resolver paints its fallback while the SVG decodes:
    // the picker's tabs keep their letter placeholder, the `AgentGlyph` chip its `Bot`.
    let letter_under = |key: &str| -> Option<String> {
        let parent = elements.iter().find(|e| e.key.as_deref() == Some(key))?;
        elements
            .iter()
            .filter(|e| e.path.starts_with(&parent.path) && e.path != parent.path)
            .find_map(|e| e.text.clone().filter(|t| t.chars().count() == 1))
    };
    let key = host.key();
    assert_eq!(letter_under(&format!("{key}-tab-acp-registry:claude-acp")).as_deref(), Some("C"), "the Claude tab");
    assert_eq!(letter_under(&format!("{key}-tab-agent-1")).as_deref(), Some("A"), "a custom agent falls back to its letter");
    assert_eq!(letter_under(&format!("{key}-agent")), None, "the chip wears Bot, not a letter tile, when its logo is not drawn");
}

#[test]
fn clearing_a_search_starts_the_model_load_the_search_held_back() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let mut tx = rune::Tx::default();
    let from = s.session.sync.sent.len();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    s.draft_mut(&host).selector_search = rune::TextEdit::new("zzz");
    s.selector_act(&host, SelectorAct::SearchChanged, &mut tx);

    // The saved-list read finds nothing while the search hides the loading view.
    let key = s.device_key("agents/model-catalog/agent-1");
    let call = store_calls(&s, WsRequestType::StoreRead, from)
        .into_iter()
        .find(|(_, k, _)| *k == key)
        .map(|(c, _, _)| c)
        .expect("the saved list is read");
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 0 }))) });
    s.flush_chat();
    assert!(store_calls_of(&s, WsRequestType::SpawnAgent).is_empty(), "no start behind a search");

    s.draft_mut(&host).selector_search = rune::TextEdit::new("");
    s.selector_act(&host, SelectorAct::SearchChanged, &mut tx);
    s.flush_chat();
    assert!(!store_calls_of(&s, WsRequestType::SpawnAgent).is_empty(), "clearing the search starts the agent");
    assert!(matches!(launcher_view(&s, &host), model::selector::PanelView::Loading { .. }));
}

/// The launcher's panel with agent 1's models saved and agents 2 and 3 never run, after the
/// saved-list reads answered; `query` is typed.
fn searching(query: &str) -> (crate::State, Host) {
    let (mut s, host) = with_catalog();
    let agent = |n: u8| json!({ "id": format!("agent-{n}"), "name": format!("Agent {n}"), "command": "agent", "args": [], "env": {} });
    s.agents_loaded(Some(json!([agent(1), agent(2), agent(3)])));
    s.open_new_chat(None, None, "test");
    let from = s.session.sync.sent.len();
    let saved = json!({ "models": { "currentModelId": "opus", "availableModels": [
        { "modelId": "opus", "name": "Opus" }
    ]}, "updatedAt": crate::ids::now_ms() });
    open_with_saved(&mut s, &host, Some(saved));
    for (call, key, _) in store_calls(&s, WsRequestType::StoreRead, from) {
        if key.ends_with("agent-2") || key.ends_with("agent-3") {
            s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 0 }))) });
        }
    }
    type_search(&mut s, &host, query);
    (s, host)
}

fn type_search(s: &mut crate::State, host: &Host, query: &str) {
    s.draft_mut(host).selector_search = rune::TextEdit::new(query);
    s.selector_act(host, SelectorAct::SearchChanged, &mut rune::Tx::default());
    s.selector_search_tick();
    s.flush_chat();
}

fn with_mcp_server(s: &mut crate::State) {
    let server = json!({ "id": "gh", "name": "GitHub", "type": "stdio", "command": "gh-mcp", "args": [], "env": {}, "enabled": true });
    s.session.chat.acp.mcp_servers = vec![serde_json::from_value(server).expect("a server")];
}

/// The sessions let go so far.
fn disposed(s: &crate::State) -> Vec<String> {
    store_calls_of(s, WsRequestType::DisposeEphemeralSession).iter().filter_map(|(_, p)| p["sessionId"].as_str().map(str::to_owned)).collect()
}

/// The agents started so far, by config.
fn started(s: &crate::State) -> Vec<String> {
    store_calls_of(s, WsRequestType::SpawnAgent).iter().filter_map(|(_, p)| p["config"]["configId"].as_str().map(str::to_owned)).collect()
}

fn search_waits(s: &crate::State, host: &Host) -> Vec<String> {
    let ctx = s.selector_ctx(host);
    let projection = s.selector_projection(host, &ctx);
    s.selector_search_waits(&ctx, &s.draft(host).expect("the draft").selector, &projection)
}

#[test]
fn a_search_lists_the_models_of_agents_never_run_one_agent_at_a_time() {
    let (mut s, host) = searching("o");
    with_mcp_server(&mut s);
    assert_eq!(started(&s), ["agent-2"], "one at a time, and not agent 1, whose list is saved");
    assert_eq!(search_waits(&s, &host), ["agent-2", "agent-3"], "the panel says whom it waits for");
    type_search(&mut s, &host, "so");
    assert_eq!(started(&s), ["agent-2"], "another letter starts nothing more");

    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("agent 2 starts").0;
    s.apply(Output::Reply { call: spawn, result: Ok(Some(json!({ "agentId": "live-2", "capabilities": {} }))) });
    s.flush_chat();
    let (create, asked) = store_calls_of(&s, WsRequestType::CreateSession).pop().expect("a session, for its models");
    assert_eq!(asked["mcpServers"], json!([]), "nobody picked this agent, so it gets no server settings");
    assert_eq!((&asked["ephemeral"], asked.get("promotable")), (&json!(true), None), "nor the host's own tools");
    let models = json!({ "currentModelId": "sonnet", "availableModels": [{ "modelId": "sonnet", "name": "Sonnet" }] });
    s.apply(Output::Reply { call: create, result: Ok(Some(json!({ "sessionId": "warm-2", "models": models }))) });
    s.flush_chat();
    s.selector_search_tick();
    s.flush_chat();

    let ctx = s.selector_ctx(&host);
    let projection = s.selector_projection(&host, &ctx);
    let found: Vec<_> = projection.list.iter().map(|l| (l.config_id.as_deref(), l.rows.len())).collect();
    assert_eq!(found, [(Some("agent-2"), 1)], "its models are found");
    assert_eq!(disposed(&s), ["warm-2"], "the session served its purpose");
    assert!(!s.session.chat.acp.prepare_status("agent-2", "/w/alpha").prepared, "and is no chat's to claim");
    assert_eq!(started(&s), ["agent-2", "agent-3"], "then the next one");

    // Agent 3 fails: the panel stops waiting for it and does not ask again.
    let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("agent 3 starts").0;
    let error = WsError { code: "spawn_failed".into(), message: "exit 1".into(), details: None };
    s.apply(Output::Reply { call: spawn, result: Err(error) });
    s.flush_chat();
    type_search(&mut s, &host, "sonnet");
    assert!(search_waits(&s, &host).is_empty());
    assert_eq!(started(&s).len(), 2, "no second try");
}

#[test]
fn a_search_in_a_panel_opened_again_retries_an_agent_that_was_refused() {
    let (mut s, host) = searching("o");
    for _ in 0..2 {
        let spawn = store_calls_of(&s, WsRequestType::SpawnAgent).pop().expect("an agent starts").0;
        let error = WsError { code: "agent_unavailable".into(), message: "no such command".into(), details: None };
        s.apply(Output::Reply { call: spawn, result: Err(error) });
        s.flush_chat();
        s.selector_search_tick();
        s.flush_chat();
    }
    assert_eq!(started(&s), ["agent-2", "agent-3"], "each refused, and none asked twice");
    for open in [false, true] {
        s.selector_act(&host, SelectorAct::Open(open), &mut rune::Tx::default());
    }
    type_search(&mut s, &host, "so");
    assert_eq!(started(&s), ["agent-2", "agent-3", "agent-2"], "a new opening asks once more");
}

#[test]
fn an_agent_opened_while_a_search_lists_its_models_keeps_its_own_session() {
    let (mut s, host) = searching("o");
    with_mcp_server(&mut s);
    s.selector_refresh_prepare(&host, "agent-2");
    s.flush_chat();
    for (call, _) in store_calls_of(&s, WsRequestType::SpawnAgent) {
        s.apply(Output::Reply { call, result: Ok(Some(json!({ "agentId": "live-2", "capabilities": {} }))) });
        s.flush_chat();
    }
    let creates = store_calls_of(&s, WsRequestType::CreateSession);
    assert_eq!(creates.len(), 2, "one for the list, one for a chat");
    for (call, asked) in creates {
        let id = if asked["mcpServers"] == json!([]) { "for-list" } else { "for-chat" };
        s.apply(Output::Reply { call, result: Ok(Some(json!({ "sessionId": id }))) });
        s.flush_chat();
    }
    s.selector_search_tick();
    s.flush_chat();
    assert_eq!(disposed(&s), ["for-list"]);
    assert!(s.session.chat.acp.prepare_status("agent-2", "/w/alpha").prepared, "the chat's session waits for it");
}

#[test]
fn a_model_list_that_fails_stops_no_process_and_leaves_no_error() {
    for shared in [false, true] {
        let (mut s, host) = searching("o");
        with_mcp_server(&mut s);
        if shared {
            s.selector_refresh_prepare(&host, "agent-2");
            s.flush_chat();
        }
        for (call, _) in store_calls_of(&s, WsRequestType::SpawnAgent) {
            s.apply(Output::Reply { call, result: Ok(Some(json!({ "agentId": "live-2", "capabilities": {} }))) });
            s.flush_chat();
        }
        let (for_list, for_chat): (Vec<_>, Vec<_>) =
            store_calls_of(&s, WsRequestType::CreateSession).into_iter().partition(|(_, asked)| asked["mcpServers"] == json!([]));
        assert_eq!((for_list.len(), for_chat.len()), (1, usize::from(shared)));
        for (call, _) in for_chat {
            s.apply(Output::Reply { call, result: Ok(Some(json!({ "sessionId": "for-chat" }))) });
            s.flush_chat();
        }
        let error = WsError { code: "internal".into(), message: "connection closed".into(), details: None };
        s.apply(Output::Reply { call: for_list[0].0, result: Err(error) });
        s.flush_chat();
        assert!(store_calls_of(&s, WsRequestType::KillAgent).is_empty(), "shared: {shared}");
        assert_eq!(s.session.chat.acp.prepare_status("agent-2", "/w/alpha").prepared, shared);
        assert!(s.session.chat.acp.prepare_chat_errors.is_empty(), "a search's failure is no chat's");
    }
}

#[test]
fn taking_a_favorite_out_keeps_the_highlight_on_its_model() {
    let (mut s, host) = searching("");
    let saved = |id: &str| json!({ "models": { "currentModelId": id, "availableModels": [{ "modelId": id, "name": id }] }, "updatedAt": crate::ids::now_ms() });
    let mut tx = rune::Tx::default();
    for (agent, id) in [("agent-1", "opus"), ("agent-2", "b"), ("agent-3", "c")] {
        if agent != "agent-1" {
            s.persist_model_catalog(agent.to_owned(), saved(id));
        }
        s.toggle_favorite(agent.to_owned(), id.to_owned(), None);
    }
    s.selector_act(&host, SelectorAct::ShowFavorites, &mut tx);
    let rows = |s: &crate::State| s.selector_projection(&host, &s.selector_ctx(&host));
    let value = |row: Option<&model::selector::ListRow>| match row {
        Some(model::selector::ListRow::Model(m)) => m.model.value.clone(),
        other => panic!("a model row: {other:?}"),
    };
    let shown: Vec<String> = rows(&s).rows().map(|r| value(Some(r))).collect();
    assert_eq!(shown.len(), 3);
    s.draft_mut(&host).selector.highlight = Some(1);
    let agent_of = |id: &str| match id { "opus" => "agent-1", "b" => "agent-2", _ => "agent-3" }.to_owned();
    let take_out = |s: &mut crate::State, id: &str| {
        let act = SelectorAct::ToggleFavorite { config_id: agent_of(id), model_id: id.to_owned(), options: None, in_favorites: true };
        s.selector_act(&host, act, &mut rune::Tx::default());
    };
    take_out(&mut s, &shown[0]);
    assert_eq!(value(rows(&s).highlighted_row()), shown[1], "a row above it went");
    take_out(&mut s, &shown[1]);
    assert_eq!(value(rows(&s).highlighted_row()), shown[2], "its own row went: the next one");
}

#[test]
fn an_open_panel_without_a_search_starts_no_other_agent() {
    let (mut s, host) = searching("");
    assert!(started(&s).is_empty());
    type_search(&mut s, &host, "  ");
    assert!(started(&s).is_empty(), "spaces are no search");
    s.selector_act(&host, SelectorAct::Open(false), &mut rune::Tx::default());
    s.draft_mut(&host).selector.query = "o".to_owned();
    s.selector_search_tick();
    s.flush_chat();
    assert!(started(&s).is_empty(), "a closed panel starts none");
}

#[test]
fn the_launcher_shows_the_warm_sessions_effort_with_no_cached_options() {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let cwd = s.selector_ctx(&host).cwd;
    assert!(!cwd.is_empty(), "the launcher has a project folder");
    s.install_new_chat("warm-a", "agent-a");
    let effort = json!({ "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "high",
        "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }] });
    let session = s.session.chat.acp.sessions.get_mut("warm-a").expect("the warm session");
    session.rest.insert("configOptions".into(), json!([effort]));
    s.session.chat.acp.prepared_sessions.insert(model::acp::State::prepare_key("agent-1", &cwd), "warm-a".into());
    assert!(s.session.chat.acp.agent_options_cache.get("agent-1").is_none(), "nothing cached for the agent");

    let ids: Vec<String> = s.selector_ctx(&host).options.iter().filter_map(|o| o["id"].as_str().map(str::to_owned)).collect();
    assert_eq!(ids, ["effort"], "the warm session's own options, not the saved model list");
}

#[test]
fn a_launcher_on_screen_starts_its_saved_agent_without_opening_the_picker() {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    read_agents(&mut s, serde_json::from_str(SAVED).unwrap());
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1" })));
    let host = Host::Launcher("p-a".into());
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    s.launcher_warm();
    let spawns = store_calls_of(&s, WsRequestType::SpawnAgent);
    assert_eq!(spawns.len(), 1, "the launcher's agent starts silently");
    assert_eq!(spawns[0].1["config"]["configId"], "agent-1");
    s.launcher_warm();
    assert_eq!(store_calls_of(&s, WsRequestType::SpawnAgent).len(), 1, "a key already preparing is left alone");
}

/// The launcher's panel open on a 1280 × 800 window over agent 1's warm session: Sonnet (picked)
/// and Opus, Thinking at High of Low, Medium and High, and a Style choice.
fn effort_panel() -> (rune::Runtime<crate::State>, Host) {
    effort_panel_with(&[])
}

/// [`effort_panel`] with `extra` options after Style.
fn effort_panel_with(extra: &[Value]) -> (rune::Runtime<crate::State>, Host) {
    let (mut s, host) = with_catalog();
    s.open_new_chat(None, None, "test");
    let cwd = s.selector_ctx(&host).cwd;
    s.install_new_chat("warm-a", "agent-a");
    let options = json!([
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "high",
          "options": [{ "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" }] },
        { "id": "style", "name": "Style", "type": "select", "currentValue": "terse",
          "options": [{ "value": "terse", "name": "Terse" }, { "value": "chatty", "name": "Chatty" }] }
    ]);
    let mut options = options;
    options.as_array_mut().expect("a list").extend(extra.iter().cloned());
    let models = json!({ "currentModelId": "sonnet", "availableModels": [
        { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
    ]});
    let session = s.session.chat.acp.sessions.get_mut("warm-a").expect("the warm session");
    session.rest.insert("configOptions".into(), options.clone());
    session.rest.insert("models".into(), models.clone());
    s.session.chat.acp.agent_options_cache.insert(
        "agent-1".into(),
        json!({ "configOptions": options, "models": models, "updatedAt": crate::ids::now_ms() }),
    );
    s.session.chat.acp.prepared_sessions.insert(model::acp::State::prepare_key("agent-1", &cwd), "warm-a".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    (rt, host)
}

fn element(rt: &rune::Runtime<crate::State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The segment of the Effort track for `level`, in the panel of `host`.
fn effort_key(host: &Host, level: &str) -> String {
    let at = ["low", "medium", "high"].iter().position(|l| *l == level).expect("a level");
    format!("{}-opt-thinking/{at}", host.key())
}

/// The level the Effort track marks.
fn effort(rt: &rune::Runtime<crate::State>, host: &Host) -> Option<String> {
    let marked: Vec<String> = ["low", "medium", "high"]
        .into_iter()
        .map(|l| element(rt, &effort_key(host, l)))
        .filter(|e| e.fill.a > 0.0)
        .filter_map(|e| e.label)
        .collect();
    assert!(marked.len() < 2, "one level at most: {marked:?}");
    marked.into_iter().next()
}

fn focused(rt: &rune::Runtime<crate::State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn press(rt: &mut rune::Runtime<crate::State>, key: rune::Key) {
    rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn open_flyout(rt: &rune::Runtime<crate::State>, host: &Host) -> Option<String> {
    rt.state.draft(host).and_then(|d| d.selector.open_flyout.clone())
}

/// The app's per-frame focus check (`poll` runs it), then frames until the flyout's motion
/// settles.
fn settle(rt: &mut rune::Runtime<crate::State>) {
    for _ in 0..3 {
        rt.update_if(|s, tx| {
            let focused = tx.focused().map(str::to_owned);
            s.selector_flyout_focus_tick(focused.as_deref())
        });
        rt.frame(0.016);
    }
    for _ in 0..30 {
        rt.frame(0.016);
    }
}

/// A press, as a pointer gives it, then the app's poll.
fn click(rt: &mut rune::Runtime<crate::State>, key: &str) {
    crate::tests::tap(rt, key);
    settle(rt);
}

/// A key, then the app's poll.
fn key_in(rt: &mut rune::Runtime<crate::State>, key: rune::Key) {
    press(rt, key);
    settle(rt);
}

#[test]
fn effort_is_a_track_under_the_models_that_sets_the_level_in_place() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    let track = element(&rt, &format!("{key}-opt-thinking"));
    let group = rt.elements().into_iter().find(|e| e.role == "radiogroup").expect("the track");
    assert_eq!(group.label.as_deref(), Some("Effort"));
    assert!(group.path.starts_with(&track.path));
    assert!(track.rect[1] > element(&rt, &format!("{key}-model-opus")).rect[1], "under the models");
    let widths: Vec<f32> = ["low", "medium", "high"].iter().map(|l| element(&rt, &effort_key(&host, l)).rect[2]).collect();
    assert!(widths.iter().all(|w| (w - widths[0]).abs() < 1.0), "even segments: {widths:?}");
    assert_eq!(effort(&rt, &host).as_deref(), Some("High"));

    // A pick sets the level, with no flyout, and the panel stays open and in place.
    let panel = element(&rt, &format!("{key}-agent-menu-content")).rect;
    click(&mut rt, &effort_key(&host, "low"));
    assert_eq!(launcher_value(&rt, &host, "effort"), "low");
    assert_eq!(effort(&rt, &host).as_deref(), Some("Low"));
    assert_eq!(open_flyout(&rt, &host), None);
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open));
    assert_eq!(element(&rt, &format!("{key}-agent-menu-content")).rect, panel, "the panel keeps its size");

    // Picking the level already shown sets nothing again.
    let (saves, queued) = (rt.state.session.sync.sent.len(), rt.state.session.chat.saved_picks.clone());
    click(&mut rt, &effort_key(&host, "low"));
    assert_eq!((rt.state.session.sync.sent.len(), &rt.state.session.chat.saved_picks), (saves, &queued), "no second save of the same pick");
}

/// Effort levels whose names no segment can hold.
fn long_levels() -> Value {
    json!([{ "value": "low", "name": "Quick answers" }, { "value": "medium", "name": "Balanced thinking" },
           { "value": "high", "name": "Deep reasoning" }, { "value": "max", "name": "Everything it has" }])
}

/// [`effort_panel`] whose Effort levels are [`long_levels`].
fn long_effort_panel() -> (rune::Runtime<crate::State>, Host) {
    let (mut rt, host) = effort_panel();
    rt.update(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("warm-a").expect("the warm session");
        let options = session.rest.get_mut("configOptions").expect("the options");
        options[0]["options"] = long_levels();
    });
    settle(&mut rt);
    (rt, host)
}

#[test]
fn effort_levels_too_long_for_the_track_open_a_flyout_over_the_row() {
    let (mut rt, host) = long_effort_panel();
    let key = host.key();
    let row = format!("{key}-opt-thinking");
    let choice = |v: &str| format!("{key}-opt-flyout-thinking-thinking-{v}");
    assert_eq!(element(&rt, &row).label.as_deref(), Some("Effort: Deep reasoning"));
    let panel = element(&rt, &format!("{key}-agent-menu-content"));

    click(&mut rt, &row);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("thinking"));
    assert_eq!(element(&rt, &row).expanded, Some(true));
    assert_eq!(element(&rt, &format!("{key}-agent-menu-content")).rect, panel.rect, "the panel keeps its size");
    let surface = element(&rt, &format!("{key}-opt-flyout-thinking-surface"));
    let anchor = element(&rt, &row).rect;
    assert!((surface.rect[1] + surface.rect[3] + 4.0 - anchor[1]).abs() < 1.0, "4 over the row: {surface:?} {anchor:?}");
    assert!((180.0..=256.0).contains(&surface.rect[2]), "width {}", surface.rect[2]);
    assert!(!surface.path.starts_with(&panel.path), "the flyout is not inside the panel");

    // The menu takes the option's name, the choices the agent's order, the picked one the fill.
    let menu = element(&rt, &format!("{key}-opt-flyout-thinking"));
    assert_eq!((menu.role, menu.label.as_deref()), ("menu", Some("Thinking")));
    let items: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "menuitemradio" && e.path.starts_with(&menu.path))
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(items, ["Quick answers", "Balanced thinking", "Deep reasoning", "Everything it has"]);
    assert!(element(&rt, &choice("high")).fill.a > 0.0, "the picked choice is filled");
    assert_eq!(element(&rt, &choice("low")).fill.a, 0.0);
    assert_eq!(focused(&rt), Some(choice("high")), "focus starts on the checked choice");

    click(&mut rt, &choice("low"));
    assert_eq!(launcher_value(&rt, &host, "effort"), "low");
    assert_eq!(open_flyout(&rt, &host), None, "a pick closes it");
    assert_eq!(element(&rt, &row).label.as_deref(), Some("Effort: Quick answers"));
}

#[test]
fn a_press_outside_a_flyout_closes_it_and_reaches_what_it_lands_on() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    let row = format!("{key}-opt-style");
    let search = format!("{key}-selector-search");

    // The search field: the flyout closes and the field takes focus, in one press.
    click(&mut rt, &row);
    assert_eq!(focused(&rt), Some(format!("{key}-opt-flyout-style-style-terse")));
    click(&mut rt, &search);
    assert_eq!(open_flyout(&rt, &host), None, "the press outside closes the flyout");
    assert_eq!(focused(&rt), Some(search), "and focuses what it landed on");
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "the panel stays open");

    // Another model: the flyout closes and the model is picked, in one press.
    click(&mut rt, &row);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"));
    click(&mut rt, &format!("{key}-model-opus-btn"));
    assert_eq!(open_flyout(&rt, &host), None);
    let picks = rt.state.session.composer.selector.launcher_picks.get(&host).map(|(_, p)| p.clone()).expect("the launcher keeps the pick");
    assert_eq!(picks["modelId"], "opus", "the press picked the model");

    // The row itself toggles it closed, as Radix leaves a press on the trigger alone.
    let (mut rt, host) = effort_panel();
    click(&mut rt, &row);
    click(&mut rt, &row);
    assert_eq!(open_flyout(&rt, &host), None);
    click(&mut rt, &row);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"), "and opens it again");
}

#[test]
fn arrows_move_focus_among_the_strips_options_and_their_switches() {
    let extra = [
        json!({ "id": "verbose", "name": "Verbose", "type": "boolean", "currentValue": false }),
        json!({ "id": "tone", "name": "Tone", "type": "select", "currentValue": "warm",
                "options": [{ "value": "warm", "name": "Warm" }, { "value": "cool", "name": "Cool" }] }),
    ];
    let (mut rt, host) = effort_panel_with(&extra);
    let key = host.key();
    let (style, verbose, tone) = (format!("{key}-opt-style"), format!("{key}-opt-verbose-switch"), format!("{key}-opt-tone"));
    assert!(crate::tests::present(&rt, &verbose), "the on/off option is a switch");

    rt.update(|_, tx| tx.focus(style.clone(), true));
    rt.frame(0.016);
    key_in(&mut rt, rune::Key::Up);
    assert_eq!(focused(&rt), Some(style.clone()), "Up stops at the first");
    key_in(&mut rt, rune::Key::Down);
    assert_eq!(focused(&rt), Some(verbose.clone()), "Down reaches the switch");
    key_in(&mut rt, rune::Key::Down);
    assert_eq!(focused(&rt), Some(tone.clone()));
    key_in(&mut rt, rune::Key::Down);
    let level = effort_key(&host, "high");
    assert_eq!(focused(&rt), Some(level.clone()), "the last is Effort, on its level");
    key_in(&mut rt, rune::Key::Down);
    assert_eq!(focused(&rt), Some(level), "Down stops at the last");
    key_in(&mut rt, rune::Key::Left);
    assert_eq!(focused(&rt), Some(effort_key(&host, "medium")), "Left and Right move along the track");
    key_in(&mut rt, rune::Key::Up);
    assert_eq!(focused(&rt), Some(tone), "and Up goes on from there");
    key_in(&mut rt, rune::Key::Up);
    assert_eq!(focused(&rt), Some(verbose), "Up reaches the switch");
    key_in(&mut rt, rune::Key::Home);
    assert_eq!(focused(&rt), Some(style));
    assert_eq!(open_flyout(&rt, &host), None, "no flyout opened on the way");
}

/// A key of the search field, as the field hands it on.
fn search_key(rt: &mut rune::Runtime<crate::State>, host: &Host, key: NavKey) {
    rt.update(|s, tx| s.selector_act(host, SelectorAct::SearchKey(key), tx));
    settle(rt);
}

#[test]
fn the_search_field_drives_the_rows_the_providers_and_the_effort() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    let search = format!("{key}-selector-search");
    let row = |rt: &rune::Runtime<crate::State>, m: &str| element(rt, &format!("{key}-model-{m}")).fill.a;
    let plain = row(&rt, "opus");
    assert_eq!(plain, 0.0, "nothing is highlighted before an arrow");
    rt.update(|_, tx| tx.focus(search.clone(), false));
    rt.frame(0.016);

    // The field hands its own keys on: Left and Right set the effort while it has no text.
    key_in(&mut rt, rune::Key::Left);
    assert_eq!(launcher_value(&rt, &host, "effort"), "medium");
    key_in(&mut rt, rune::Key::Right);
    assert_eq!(launcher_value(&rt, &host, "effort"), "high");
    key_in(&mut rt, rune::Key::Down);
    assert!(row(&rt, "opus") > 0.0, "Down goes on from the model in use");
    assert_eq!(focused(&rt), Some(search.clone()), "the field keeps focus");

    search_key(&mut rt, &host, NavKey::PreviousProvider);
    let view = |rt: &rune::Runtime<crate::State>| rt.state.selector_projection(&host, &rt.state.selector_ctx(&host)).view;
    assert!(matches!(view(&rt), model::selector::PanelView::Favorites { .. }));
    search_key(&mut rt, &host, NavKey::NextProvider);
    assert_eq!(focused(&rt), Some(format!("{key}-tab-agent-1")), "the launcher starts the agent it opens, so the keys only reach it");
    key_in(&mut rt, rune::Key::Enter);
    assert!(matches!(view(&rt), model::selector::PanelView::Effective { .. }));

    // With the options over the list its rows take no key.
    rt.update(|s, tx| s.selector_act(&host, SelectorAct::ShowOptions(true), tx));
    search_key(&mut rt, &host, NavKey::Down);
    search_key(&mut rt, &host, NavKey::Enter);
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open && d.selector.highlight.is_none()));
    search_key(&mut rt, &host, NavKey::Escape);

    search_key(&mut rt, &host, NavKey::Down);
    search_key(&mut rt, &host, NavKey::Enter);
    let picks = rt.state.session.composer.selector.launcher_picks.get(&host).map(|(_, p)| p.clone()).expect("the launcher keeps the pick");
    assert_eq!(picks["modelId"], "opus");
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open), "Enter picks and closes");
}

#[test]
fn a_pick_with_the_pointer_keeps_the_panel_open_and_in_place() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    let panel = |rt: &rune::Runtime<crate::State>| element(rt, &format!("{key}-agent-menu-content")).rect;
    let before = panel(&rt);
    click(&mut rt, &format!("{key}-model-opus-btn"));
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open));
    assert_eq!(panel(&rt), before);
    assert_eq!(element(&rt, &format!("{key}-strip-model")).text.as_deref(), Some("Opus"), "the strip follows the pick");
    for (tab, view) in [("tab-favorites", "Favorites"), ("tab-agent-1", "Agent")] {
        click(&mut rt, &format!("{key}-{tab}"));
        assert_eq!(panel(&rt), before, "{view}");
        assert_eq!(focused(&rt), Some(format!("{key}-selector-search")), "the search takes the keys again");
    }
}

#[test]
fn the_effort_flyout_opens_moves_and_closes_from_the_keyboard() {
    let (mut rt, host) = long_effort_panel();
    let key = host.key();
    let row = format!("{key}-opt-thinking");
    let choice = |v: &str| format!("{key}-opt-flyout-thinking-thinking-{v}");

    // Right on the row opens its flyout on the checked choice.
    rt.update(|_, tx| tx.focus(row.clone(), true));
    rt.frame(0.016);
    press(&mut rt, rune::Key::Right);
    assert_eq!(open_flyout(&rt, &host), Some("thinking".to_owned()));
    assert_eq!(focused(&rt), Some(choice("high")));
    // Up, Down, Home and End move among the choices and stop at the ends.
    press(&mut rt, rune::Key::Down);
    assert_eq!(focused(&rt), Some(choice("max")));
    press(&mut rt, rune::Key::Down);
    assert_eq!(focused(&rt), Some(choice("max")), "Down stops at the last");
    press(&mut rt, rune::Key::Up);
    assert_eq!(focused(&rt), Some(choice("high")));
    press(&mut rt, rune::Key::Home);
    assert_eq!(focused(&rt), Some(choice("low")));
    press(&mut rt, rune::Key::Up);
    assert_eq!(focused(&rt), Some(choice("low")), "Up stops at the first");
    press(&mut rt, rune::Key::End);
    assert_eq!(focused(&rt), Some(choice("max")));

    // Left closes it and focus goes back to the row; the panel stays open.
    press(&mut rt, rune::Key::Left);
    assert_eq!(open_flyout(&rt, &host), None);
    assert!(!crate::tests::present(&rt, &format!("{key}-opt-flyout-thinking-surface")));
    assert_eq!(focused(&rt), Some(row.clone()));
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "the panel stays open");

    // Escape closes the flyout before the panel, then the panel.
    press(&mut rt, rune::Key::Right);
    assert_eq!(focused(&rt), Some(choice("high")));
    press(&mut rt, rune::Key::Escape);
    assert_eq!(open_flyout(&rt, &host), None, "Escape closes the flyout first");
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "and leaves the panel open");
    assert_eq!(focused(&rt), Some(row.clone()));
    press(&mut rt, rune::Key::Escape);
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open), "a second Escape closes the panel");
}

#[test]
fn an_option_in_the_strip_opens_over_it_and_closes_on_a_pick() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    let opt = format!("{key}-opt-style");
    assert_eq!(element(&rt, &opt).label.as_deref(), Some("Style: Terse"));
    let panel = element(&rt, &format!("{key}-agent-menu-content"));

    click(&mut rt, &opt);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"));
    let surface = element(&rt, &format!("{key}-opt-flyout-style-surface"));
    let anchor = element(&rt, &opt).rect;
    assert!(surface.rect[1] + surface.rect[3] <= anchor[1], "over the button: {surface:?} {anchor:?}");
    assert!(!surface.path.starts_with(&panel.path), "the flyout is not inside the panel");
    assert_eq!(element(&rt, &format!("{key}-agent-menu-content")).rect, panel.rect, "the panel keeps its size");
    assert_eq!(element(&rt, &format!("{key}-opt-flyout-style")).label.as_deref(), Some("Style"));
    assert_eq!(focused(&rt), Some(format!("{key}-opt-flyout-style-style-terse")));

    // A pick closes it and focus goes back to the row (`OptionRow`).
    click(&mut rt, &format!("{key}-opt-flyout-style-style-chatty"));
    assert_eq!(open_flyout(&rt, &host), None);
    assert!(!crate::tests::present(&rt, &format!("{key}-opt-flyout-style-surface")));
    assert_eq!(focused(&rt), Some(opt.clone()), "focus is back on Style");
    let picks = rt.state.session.composer.selector.launcher_picks.get(&host).map(|(_, p)| p.clone()).expect("the launcher keeps the pick");
    assert_eq!(picks["configValues"]["style"], "chatty");

    // Picking the value already set closes the flyout and saves nothing again.
    key_in(&mut rt, rune::Key::Right);
    assert_eq!(focused(&rt), Some(format!("{key}-opt-flyout-style-style-chatty")), "on the checked choice");
    let (saves, queued) = (rt.state.session.sync.sent.len(), rt.state.session.chat.saved_picks.clone());
    click(&mut rt, &format!("{key}-opt-flyout-style-style-chatty"));
    assert_eq!(open_flyout(&rt, &host), None);
    assert_eq!((rt.state.session.sync.sent.len(), &rt.state.session.chat.saved_picks), (saves, &queued), "no second save");
    assert_eq!(focused(&rt), Some(opt.clone()));

    // Right on the row opens it again; a press elsewhere in the panel closes only the flyout
    // and focuses what it landed on.
    key_in(&mut rt, rune::Key::Right);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"));
    let search = format!("{key}-selector-search");
    click(&mut rt, &search);
    assert_eq!(open_flyout(&rt, &host), None, "a press outside closes the flyout");
    assert_eq!(focused(&rt), Some(search), "and the search field takes focus");
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "and not the panel");
}

/// A live chat (not armed) with Thinking at High, its selector open on a 1280 × 800 window.
fn live_chat_panel() -> (rune::Runtime<crate::State>, Host) {
    live_chat_panel_with(&[])
}

/// [`live_chat_panel`] with `extra` options after Thinking.
pub(super) fn live_chat_panel_with(extra: &[Value]) -> (rune::Runtime<crate::State>, Host) {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    read_agents(&mut s, serde_json::from_str(SAVED).unwrap());
    s.install_new_chat("chat-1", "agent-a");
    let mut options = vec![json!(
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "high",
          "options": [{ "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" }] }
    )];
    options.extend(extra.iter().cloned());
    let created = json!({
        "agentId": "agent-a",
        "sessionId": "chat-1",
        "configOptions": options,
        "models": { "currentModelId": "sonnet", "availableModels": [
            { "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }
        ]},
    });
    s.acp_step(model::acp::Event::SessionCreated(serde_json::from_value(created).expect("created")));
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let host = Host::Chat("chat-1".into());
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(true), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    (rt, host)
}

fn set_config_calls(s: &crate::State) -> usize {
    s.session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, client::ws::Command::Call { kind: WsRequestType::SetConfigOption, .. }))
        .count()
}

#[test]
fn a_live_chats_thinking_pick_shows_at_once_and_reverts_when_the_agent_refuses() {
    let (mut rt, host) = live_chat_panel();
    assert_eq!(effort(&rt, &host).as_deref(), Some("High"));

    // Low shows as picked, before the agent answers.
    click(&mut rt, &effort_key(&host, "low"));
    assert_eq!(set_config_calls(&rt.state), 1, "the pick goes to the agent");
    assert_eq!(effort(&rt, &host).as_deref(), Some("Low"), "the track marks it at once");
    // Low again is the value shown: nothing goes out.
    click(&mut rt, &effort_key(&host, "low"));
    assert_eq!(set_config_calls(&rt.state), 1, "the shown value is not set again");

    // The agent refuses: High comes back.
    let call = rt.state.session.sync.last_call();
    rt.update_if(|s, _| {
        let refused = WsError { code: "INVALID_PARAMS".into(), message: "no".into(), details: None };
        s.apply(client::ws::Output::Reply { call, result: Err(refused) });
        true
    });
    settle(&mut rt);
    assert_eq!(effort(&rt, &host).as_deref(), Some("High"), "a refusal puts the agent's value back");

    // A pick the agent takes stays.
    click(&mut rt, &effort_key(&host, "medium"));
    assert_eq!(effort(&rt, &host).as_deref(), Some("Medium"));
    let call = rt.state.session.sync.last_call();
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
        true
    });
    settle(&mut rt);
    assert_eq!(effort(&rt, &host).as_deref(), Some("Medium"));
    assert!(rt.state.session.composer.selector.optimistic.is_empty(), "the answer leaves the agent's value");
}

fn refuse(rt: &mut rune::Runtime<crate::State>, call: u64) {
    rt.update_if(|s, _| {
        let refused = WsError { code: "INVALID_PARAMS".into(), message: "no".into(), details: None };
        s.apply(client::ws::Output::Reply { call, result: Err(refused) });
        true
    });
    settle(rt);
}

#[test]
fn a_superseded_picks_refusal_leaves_the_latest_pick_marked() {
    let (mut rt, host) = live_chat_panel();
    // Low, Medium, then Low again, before the agent answers any.
    click(&mut rt, &effort_key(&host, "low"));
    let first_low = rt.state.session.sync.last_call();
    click(&mut rt, &effort_key(&host, "medium"));
    let medium = rt.state.session.sync.last_call();
    click(&mut rt, &effort_key(&host, "low"));
    let latest_low = rt.state.session.sync.last_call();
    assert_eq!(set_config_calls(&rt.state), 3, "each pick goes to the agent");
    assert!(first_low < medium && medium < latest_low);

    // The first Low is refused while the latest Low is still on its way: React ignores a
    // superseded generation's settlement, so the latest Low stays marked.
    refuse(&mut rt, first_low);
    assert_eq!(effort(&rt, &host).as_deref(), Some("Low"), "the latest pick still shows");
    refuse(&mut rt, medium);
    assert_eq!(effort(&rt, &host).as_deref(), Some("Low"), "nor does Medium's answer clear it");

    // The latest pick's own refusal puts the agent's value back.
    refuse(&mut rt, latest_low);
    assert_eq!(effort(&rt, &host).as_deref(), Some("High"));
    assert!(rt.state.session.composer.selector.optimistic.is_empty());
}

#[test]
fn a_live_chats_favorite_keeps_the_agents_confirmed_values_while_a_pick_is_on_its_way() {
    let (mut rt, host) = live_chat_panel();
    // The chat runs the saved agent's config.
    let high = sel_favorite("agent-1", "high");
    rt.update_if(|s, _| {
        s.session.composer.namespaces.insert("chat-1".into(), "config:agent-1".into());
        s.session.composer.selector.favorites.reload(vec![high.clone()]);
        s.draft_mut(&host).selector.show_favorites();
        true
    });
    settle(&mut rt);
    let active = |rt: &rune::Runtime<crate::State>| -> Vec<(Option<std::collections::BTreeMap<String, String>>, bool)> {
        let ctx = rt.state.selector_ctx(&host);
        match rt.state.selector_projection(&host, &ctx).view {
            model::selector::PanelView::Favorites { favorites } => {
                favorites.into_iter().map(|f| (f.favorite.options, f.active)).collect()
            }
            _ => panic!("not the favorites"),
        }
    };
    let high_options = high.options.clone();
    assert_eq!(active(&rt), vec![(high_options.clone(), true)], "the High favorite matches the agent's High");

    // Low on its way: the track marks Low at once, the favorite keeps the agent's High.
    click(&mut rt, &effort_key(&host, "low"));
    assert_eq!(effort(&rt, &host).as_deref(), Some("Low"), "the track shows the pick");
    assert_eq!(active(&rt), vec![(high_options.clone(), true)], "the favorite reads the confirmed High");

    // The agent refuses: still High, still the favorite.
    let call = rt.state.session.sync.last_call();
    refuse(&mut rt, call);
    assert_eq!(active(&rt), vec![(high_options, true)]);
}

/// A favorite of `config`'s Sonnet at Effort `effort`.
fn sel_favorite(config: &str, effort: &str) -> model::selector::FavoriteModel {
    model::selector::FavoriteModel {
        config_id: config.to_owned(),
        model_id: "sonnet".to_owned(),
        options: Some([("effort".to_owned(), effort.to_owned())].into_iter().collect()),
        added_at: "2026-12-09T00:00:00.000Z".to_owned(),
    }
}

#[test]
fn the_phone_launchers_effort_is_a_track_in_the_model_sheet() {
    let (rt, host) = effort_panel();
    let mut s = rt.state;
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    rt.frame(0.1);
    let pill = format!("{}-agent", host.key());

    // `MobileModelPill` opens `MobileModelSheet`, not the desktop panel.
    crate::tests::tap_settled(&mut rt, &pill);
    assert_eq!(rt.state.session.composer.sheet_host.as_ref(), Some(&host), "the launcher's pill opens the model sheet");
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open), "not the desktop panel");
    // The strip under the list has Effort as a track a finger can press.
    let low = element(&rt, "model-sheet-opt-thinking/0");
    assert!(low.target[3] >= 38.0 && low.fill.a == 0.0, "{low:?}");
    assert!(element(&rt, "model-sheet-opt-thinking/2").fill.a > 0.0, "High is in use");
    crate::tests::tap(&mut rt, "model-sheet-opt-thinking/0");
    let picks = rt.state.session.composer.selector.launcher_picks.get(&host).map(|(_, p)| p.clone()).expect("the launcher keeps the pick");
    assert_eq!(picks["configValues"]["effort"], "low");
    assert!(rt.state.overlays.is_open(crate::model_sheet::MODEL_SHEET), "the sheet stays open");
}

#[test]
fn the_closed_phone_sheet_is_not_an_open_selector_host() {
    let (rt, host) = effort_panel();
    let mut s = rt.state;
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    rt.frame(0.1);
    crate::tests::tap(&mut rt, &format!("{}-agent", host.key()));
    assert!(rt.state.open_selector_hosts().contains(&host), "the open sheet re-checks its provider");

    let mut s = rt.state;
    s.close_model_sheet();
    assert!(!s.open_selector_hosts().contains(&host), "the closed sheet no longer re-checks");
}

#[test]
fn the_phone_sheets_refresh_button_starts_a_fresh_read() {
    let (rt, host) = effort_panel();
    let mut s = rt.state;
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    rt.frame(0.1);
    crate::tests::tap_settled(&mut rt, &format!("{}-agent", host.key()));

    let refresh = "model-sheet-selector-refresh";
    assert_eq!(element(&rt, refresh).label.as_deref(), Some("Refresh Agent models"));
    crate::tests::tap(&mut rt, refresh);
    assert!(
        rt.state.session.chat.acp.preparing_chat_keys.contains_key(&prepare_key("agent-1")),
        "the phone refresh runs the same warm re-read"
    );
}

#[test]
fn escape_on_a_flyouts_own_trigger_closes_the_flyout_before_the_panel() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    // An option's flyout: focus on its trigger (its button) keeps it open; Escape there closes the flyout first (`onEscapeKeyDown={focusRow}`).
    let trigger = format!("{key}-opt-style");
    click(&mut rt, &trigger);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"));
    rt.update(|_, tx| tx.focus(trigger.clone(), true));
    rt.frame(0.016);
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(trigger.as_str()));
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"), "its trigger keeps the flyout open");
    key_in(&mut rt, rune::Key::Escape);
    assert_eq!(open_flyout(&rt, &host), None, "Escape closes the flyout first");
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "and leaves the panel open");
    assert_eq!(focused(&rt).as_deref(), Some(trigger.as_str()), "and focuses the flyout's row");
    key_in(&mut rt, rune::Key::Escape);
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open), "with no flyout open, Escape closes the panel");

    // Tab out of its last choice leaves the flyout for the page: it closes, the panel stays.
    rt.update(|s, tx| s.selector_act(&host, SelectorAct::Open(true), tx));
    settle(&mut rt);
    click(&mut rt, &trigger);
    assert_eq!(open_flyout(&rt, &host).as_deref(), Some("style"));
    key_in(&mut rt, rune::Key::End);
    key_in(&mut rt, rune::Key::Tab);
    assert!(focused(&rt).is_some_and(|f| !f.starts_with(&format!("{key}-opt-flyout"))), "focus left the flyout");
    assert_eq!(open_flyout(&rt, &host), None, "and the flyout closed");
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open), "the panel stays open");
}

/// A select-backed Fast mode (Off | On) and a Context window (200K | 1M).
fn fast_and_context() -> [Value; 2] {
    [
        json!({ "id": "fast", "name": "Fast mode", "category": "model_config", "type": "select", "currentValue": "off",
                "options": [{ "value": "off", "name": "Off" }, { "value": "on", "name": "On" }] }),
        json!({ "id": "context", "name": "Context", "category": "model_config", "type": "select", "currentValue": "200k",
                "options": [{ "value": "200k", "name": "200K" }, { "value": "1m", "name": "1M" }] }),
    ]
}

fn launcher_value(rt: &rune::Runtime<crate::State>, host: &Host, option: &str) -> Value {
    rt.state.session.composer.selector.launcher_picks.get(host).map(|(_, p)| p["configValues"][option].clone()).unwrap_or(Value::Null)
}

#[test]
fn a_launchers_fast_mode_toggles_off_on_off_from_the_value_it_shows() {
    let (mut rt, host) = effort_panel_with(&fast_and_context());
    let key = host.key();
    let fast = format!("{key}-opt-fast");
    click(&mut rt, &fast);
    assert_eq!(launcher_value(&rt, &host, "fast"), "on");
    click(&mut rt, &fast);
    assert_eq!(launcher_value(&rt, &host, "fast"), "off", "the second press turns it off again");
    click(&mut rt, &fast);
    assert_eq!(launcher_value(&rt, &host, "fast"), "on");

    // The phone sheet's switch follows the shown value too.
    let mut s = rt.state;
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    rt.frame(0.1);
    crate::tests::tap_settled(&mut rt, &format!("{key}-agent"));
    crate::tests::tap(&mut rt, "model-sheet-opt-fast");
    assert_eq!(launcher_value(&rt, &host, "fast"), "off");
    crate::tests::tap(&mut rt, "model-sheet-opt-fast");
    assert_eq!(launcher_value(&rt, &host, "fast"), "on");
}

#[test]
fn a_launchers_context_pick_is_marked_at_once_in_the_flyout_and_the_sheet() {
    let (mut rt, host) = effort_panel_with(&fast_and_context());
    let key = host.key();
    let (row, choice) = (format!("{key}-opt-context"), |v: &str| format!("{key}-opt-flyout-context-context-{v}"));
    assert_eq!(element(&rt, &row).label.as_deref(), Some("Context window: 200K"));
    click(&mut rt, &row);
    assert!(element(&rt, &choice("200k")).fill.a > 0.0);
    click(&mut rt, &choice("1m"));
    assert_eq!(launcher_value(&rt, &host, "context"), "1m");
    assert_eq!(element(&rt, &row).label.as_deref(), Some("Context window: 1M"), "the row names it at once");
    click(&mut rt, &row);
    assert!(element(&rt, &choice("1m")).fill.a > 0.0, "the pick is marked");
    assert_eq!(element(&rt, &choice("200k")).fill.a, 0.0, "the old window is not");

    let mut s = rt.state;
    let mut tx = rune::Tx::default();
    s.selector_act(&host, SelectorAct::Open(false), &mut tx);
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    rt.frame(0.1);
    crate::tests::tap_settled(&mut rt, &format!("{key}-agent"));
    crate::tests::tap(&mut rt, "model-sheet-options-more");
    let (row, choice) = ("model-sheet-opt-context", |v: &str| format!("model-sheet-opt-flyout-context-context-{v}"));
    assert_eq!(element(&rt, row).label.as_deref(), Some("Context window: 1M"));
    crate::tests::tap_settled(&mut rt, row);
    assert!(element(&rt, &choice("1m")).fill.a > 0.0, "the sheet marks the pick");
    crate::tests::tap(&mut rt, &choice("200k"));
    assert_eq!(launcher_value(&rt, &host, "context"), "200k");
    assert_eq!(element(&rt, row).label.as_deref(), Some("Context window: 200K"), "back on the options at once");
}

#[test]
fn a_mode_category_choice_already_shown_is_not_set_again() {
    let mode = json!({ "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "ask",
                       "options": [{ "value": "ask", "name": "Ask" }, { "value": "code", "name": "Code" }] });
    let (mut rt, host) = effort_panel_with(&[mode]);
    let set = |rt: &mut rune::Runtime<crate::State>, value: &str| {
        let act = SelectorAct::SetOption { option_id: "mode".into(), value: value.into() };
        rt.update_if(|s, tx| {
            s.selector_act(&host, act.clone(), tx);
            true
        });
    };
    let sent = rt.state.session.sync.sent.len();
    set(&mut rt, "ask");
    assert_eq!(rt.state.session.sync.sent.len(), sent, "the advertised value is not set again");
    assert_eq!(launcher_value(&rt, &host, "mode"), Value::Null);
    set(&mut rt, "code");
    assert_eq!(launcher_value(&rt, &host, "mode"), "code");
    let sent = rt.state.session.sync.sent.len();
    set(&mut rt, "code");
    assert_eq!(rt.state.session.sync.sent.len(), sent, "nor is the held pick");
}

#[test]
fn effort_and_context_are_named_to_assistive_technology() {
    let (mut rt, host) = effort_panel_with(&fast_and_context());
    let key = host.key();
    click(&mut rt, &format!("{key}-opt-context"));
    for (role, label, item) in
        [("radiogroup", "Effort", effort_key(&host, "low")), ("menu", "Context", format!("{key}-opt-flyout-context-context-1m"))]
    {
        let item = element(&rt, &item);
        let group = rt
            .elements()
            .into_iter()
            .find(|e| e.role == role && e.label.as_deref() == Some(label) && !e.exiting)
            .unwrap_or_else(|| panic!("no {role} named {label}"));
        assert!(item.path.starts_with(&group.path), "{label}'s choices sit in it");
    }
}

/// [`effort_panel`] under the window's reduced-motion setting, settled.
fn effort_panel_motion(reduced: bool) -> (rune::Runtime<crate::State>, Host) {
    let (mut rt, host) = effort_panel();
    rt.set_system_reduced_motion(reduced);
    settle(&mut rt);
    (rt, host)
}

#[test]
fn the_panel_keeps_its_place_when_a_pick_moves_its_chip() {
    let (mut rt, host) = effort_panel();
    let key = host.key();
    key_in(&mut rt, rune::Key::Escape);
    assert!(rt.state.draft(&host).is_some_and(|d| !d.agent_open && d.selector.pinned.is_none()));
    click(&mut rt, &format!("{key}-agent"));
    let places = |rt: &rune::Runtime<crate::State>| ["menu-content", "menu-trigger"].map(|part| element(rt, &format!("{key}-agent-{part}")).rect);
    let [panel, chip] = places(&rt);
    // The mode chip comes after the model's, so the model's moves left.
    rt.update(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("warm-a").expect("the warm session");
        session.rest.insert("modes".into(), json!({ "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask first" }, { "id": "plan", "name": "Plan" }] }));
    });
    settle(&mut rt);
    let [held, moved] = places(&rt);
    assert!(moved[0] + moved[2] < chip[0] + chip[2] - 20.0, "{moved:?} from {chip:?}");
    assert_eq!(held, panel);
}

#[test]
fn a_model_pick_moves_the_fill_and_nothing_else() {
    for reduced in [false, true] {
        let (mut rt, host) = effort_panel_motion(reduced);
        let row = |m: &str| format!("{}-model-{m}", host.key());
        let places = |rt: &rune::Runtime<crate::State>| ["sonnet", "opus"].map(|m| element(rt, &row(m)).rect);
        let before = places(&rt);
        crate::tests::tap(&mut rt, &format!("{}-btn", row("opus")));
        settle(&mut rt);
        assert_eq!(places(&rt), before, "the rows keep their places");
        assert!(element(&rt, &row("opus")).fill.a > 0.0, "the picked row is filled");
        assert_eq!(element(&rt, &row("sonnet")).fill.a, 0.0);
        assert!(!rt.elements().iter().any(|e| e.exiting), "nothing is left fading");
    }
}

#[test]
fn the_apps_poll_starts_the_agent_of_a_launcher_on_screen() {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.call(WsRequestType::StoreRead, json!({ "key": "shared/lww/acp/agents" }), crate::sync::Pending::ReadAgents(None));
    read_agents(&mut s, serde_json::from_str(SAVED).unwrap());
    s.last_agent_loaded(Some(json!({ "agentId": "agent-1" })));
    s.open_new_chat(None, None, "test");
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    crate::tests::polled(&mut rt);
    assert_eq!(store_calls_of(&rt.state, WsRequestType::SpawnAgent).len(), 1);
}

/// Effort follows the model. The warm session knows that, also when nothing is cached.
#[test]
fn a_model_pick_drops_the_last_models_effort_with_nothing_cached() {
    let (mut rt, host) = effort_panel();
    rt.update_if(|s, _| {
        s.session.chat.acp.agent_options_cache.clear();
        true
    });
    rt.update_if(|s, tx| {
        s.selector_act(&host, SelectorAct::SetOption { option_id: "effort".into(), value: "low".into() }, tx);
        assert_eq!(s.session.composer.selector.launcher_picks[&host].1["configValues"]["effort"], "low");
        s.selector_act(&host, SelectorAct::PickModel { config_id: None, model_id: "opus".into(), values: None }, tx);
        true
    });
    let picks = &rt.state.session.composer.selector.launcher_picks[&host].1;
    assert_eq!((&picks["modelId"], picks.get("configValues")), (&json!("opus"), None));
}
