use client::ws::{Command, Output};
use rune::{Mods, Runtime};
use serde_json::json;
use troupe_protocol::ws::WsRequestType;
use ui::composer::menu::{self, Row};
use ui::composer::view::Place;

use super::*;
use crate::tests::{present, tap};

const OC: &str = "acp-registry:opencode";
const KEY: &str = "composer-chat-chat-1";

fn host() -> Host {
    Host::Chat("chat-1".into())
}

fn models() -> Vec<Value> {
    let mut out = Vec::new();
    for (id, name, count) in [("acme", "Acme Cloud", 5), ("mock", "Mock Labs", 170), ("zeta", "Zeta Labs", 5)] {
        for n in 0..count {
            out.push(json!({ "value": format!("{id}/coder-{n}"), "name": format!("{name} / Coder {n}") }));
        }
    }
    out
}

fn modes() -> Value {
    json!([
        { "id": "build", "name": "Build", "description": "The default agent. Executes tools based on configured permissions." },
        { "id": "plan", "name": "Plan", "description": "Read-only agent for exploring the codebase and planning work before implementation." },
        { "id": "troupe-ask", "name": "troupe-ask" },
    ])
}

fn options(mode: &str) -> Value {
    let choices: Vec<Value> = modes().as_array().unwrap().iter().map(|m| json!({ "value": m["id"], "name": m["name"], "description": m["description"] })).collect();
    json!([
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "mock/coder-3", "options": models() },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "default",
          "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }, { "value": "default", "name": "Default" }] },
        { "id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": mode, "options": choices },
    ])
}

fn install(s: &mut State, opencode: bool) {
    s.agents_loaded(Some(json!([{ "id": OC, "name": "OpenCode", "command": "opencode", "args": ["acp"] }])));
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.loaded.insert("chat-1".into());
    let acp = &mut s.session.chat.acp;
    let mut caps = json!({ "promptCapabilities": { "image": true, "embeddedContext": true } });
    if opencode {
        caps["_meta"] = json!({ "troupe/opencode": { "version": "2.7.0" } });
    }
    acp.agents.insert("agent-1".into(), json!({ "capabilities": caps }));
    acp.config_to_live_agent.insert(format!("{OC}\0/w/alpha"), json!("agent-1"));
    let session = acp.sessions.get_mut("chat-1").unwrap();
    session.rest.insert("modes".into(), json!({ "currentModeId": "build", "availableModes": modes() }));
    session.rest.insert("configOptions".into(), options("build"));
    acp.commands.insert("chat-1".into(), vec![json!({ "name": "init", "description": "guided AGENTS.md setup" }), json!({ "name": "compact", "description": "Compact the session" })]);
    s.session.chat.saved_picks.insert(OC.into(), SavedPicks::Read(json!({ "recentModels": ["mock/coder-3", "zeta/coder-1"] })));
}

fn chat(opencode: bool) -> State {
    let mut s = crate::tests::loaded();
    install(&mut s, opencode);
    s
}

fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn mode_sets(s: &mut State) -> Vec<String> {
    s.flush_chat();
    calls(s, WsRequestType::SetMode).iter().map(|(_, p)| p["modeId"].as_str().unwrap().to_owned()).collect()
}

fn shift_tab() -> KeyEvent {
    KeyEvent { key: Key::Tab, mods: Mods { shift: true, ..Mods::default() } }
}

fn saved(s: &State) -> Value {
    s.saved_picks_of(OC, usize::MAX).unwrap()
}

#[test]
fn a_mode_picked_in_the_slash_menu_moves_the_chip() {
    let mut s = chat(true);
    s.draft_mut(&host()).edit.insert("/plan");
    let view = s.menu_view(&host()).unwrap();
    let row = menu::flat(&view.sections).into_iter().find(|i| i.label == "Plan").unwrap().clone();
    assert_eq!(row.row, Row::Mode { mode_id: "plan".into(), selected: false });
    s.composer_pick(&host(), &row, &mut Tx::default());
    assert_eq!(mode_sets(&mut s), ["plan"]);
    assert!(calls(&s, WsRequestType::SetConfigOption).is_empty());
    let call = calls(&s, WsRequestType::SetMode)[0].0;
    s.apply(Output::Reply { call, result: Ok(None) });
    s.flush_chat();
    assert_eq!(s.mode_view(&host()).unwrap().current, "plan");
    assert_eq!(saved(&s)["modeId"], "plan");
    assert!(saved(&s).get("configValues").is_none());
}

#[test]
fn an_old_saved_mode_is_rewritten_when_read() {
    let mut s = chat(true);
    s.session.chat.saved_picks.remove(OC);
    s.read_saved_picks(OC.into());
    let call = calls(&s, WsRequestType::StoreRead).last().unwrap().0;
    let old = json!({ "configValues": { "mode": "plan" } });
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 1, "value": { "_version": 1, "data": old } }))) });
    let now = json!({ "modeId": "plan", "configValues": {} });
    assert_eq!(saved(&s), now);
    assert_eq!(calls(&s, WsRequestType::StoreWrite).last().unwrap().1["value"]["data"], now);
}

#[test]
fn shift_tab_cycles_the_agents() {
    let mut s = chat(true);
    for _ in 0..3 {
        assert!(s.composer_key(&host(), &shift_tab(), &mut Tx::default()));
        s.flush_chat();
    }
    assert_eq!(mode_sets(&mut s), ["plan", "troupe-ask", "build"]);
    // An open menu keeps the key.
    s.draft_mut(&host()).edit.insert("/");
    assert!(!s.composer_key(&host(), &shift_tab(), &mut Tx::default()));
}

#[test]
fn shift_tab_reaches_the_composer_through_the_field() {
    let mut rt = chat_at((1280.0, 800.0));
    tap(&mut rt, &format!("{KEY}-field"));
    rt.key(shift_tab());
    settle(&mut rt);
    assert_eq!(mode_sets(&mut rt.state), ["plan"]);
    // Focus stays in the field.
    rt.key(shift_tab());
    settle(&mut rt);
    assert_eq!(mode_sets(&mut rt.state), ["plan", "troupe-ask"]);
}

#[test]
fn the_shape_of_opencode_2_6_works_too() {
    let mut s = chat(true);
    s.session.chat.acp.sessions.get_mut("chat-1").unwrap().rest.insert("modes".into(), Value::Null);
    s.acp_step(model::acp::Event::ChatStartsWith("chat-1".into(), json!({})));
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "chat-1", "configOptions": options("build") } });
    s.acp_step(serde_json::from_value(update).unwrap());
    let view = s.mode_view(&host()).unwrap();
    assert!(view.opencode);
    assert_eq!(view.modes.len(), 3);
    let sections = s.slash_option_sections(&host(), "");
    assert!(menu::flat(&sections).iter().any(|i| i.row == Row::Mode { mode_id: "plan".into(), selected: false }));
    assert!(s.composer_key(&host(), &shift_tab(), &mut Tx::default()));
    assert_eq!(mode_sets(&mut s), ["plan"]);
}

#[test]
fn the_launcher_cycles_too() {
    let mut s = chat(true);
    s.session.composer.picked = Some(OC.into());
    s.session.chat.acp.agent_options_cache.insert(OC.into(), json!({ "modes": { "currentModeId": "build", "availableModes": modes() }, "configOptions": options("build") }));
    let launcher = Host::Launcher("p-a".into());
    assert!(s.composer_key(&launcher, &shift_tab(), &mut Tx::default()));
    assert_eq!(s.mode_view(&launcher).unwrap().current, "plan");
}

#[test]
fn models_opens_the_picker() {
    let mut s = chat(true);
    s.draft_mut(&host()).edit.insert("/models");
    let view = s.menu_view(&host()).unwrap();
    let rows = menu::flat(&view.sections);
    assert_eq!(rows.len(), 1);
    let row = rows[0].clone();
    s.composer_pick(&host(), &row, &mut Tx::default());
    assert!(s.draft(&host()).unwrap().agent_open);
    assert_eq!(s.draft(&host()).unwrap().edit.text, "");

    let mut s = chat(true);
    s.draft_mut(&host()).edit.insert("/models");
    s.composer_send(&host());
    assert!(s.draft(&host()).unwrap().agent_open);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty());

    let mut s = chat(true);
    s.session.terms.phone.set(true);
    s.opencode_open_models(&host(), &mut Tx::default());
    assert!(s.overlays.is_open(crate::model_sheet::MODEL_SHEET));
}

#[test]
fn the_picker_groups_searches_and_remembers() {
    let mut s = chat(true);
    let mut tx = Tx::default();
    s.selector_act(&host(), SelectorAct::Open(true), &mut tx);
    let spec = s.selector_spec(&host(), Place::Chat).unwrap();
    assert_eq!(spec.pill_label, "Coder 3");
    let labels: Vec<_> = spec.projection.list.iter().filter_map(|l| l.label.clone()).collect();
    assert_eq!(labels, ["Recent", "Acme Cloud", "Mock Labs", "Zeta Labs"]);

    s.save_picks(OC.into(), json!({ "modelId": "acme/coder-2" }));
    assert_eq!(saved(&s)["recentModels"], json!(["acme/coder-2", "mock/coder-3", "zeta/coder-1"]));
    let shown = |s: &State| s.selector_projection(&host(), &s.selector_ctx(&host()));
    assert_eq!(shown(&s).list[0].rows.len(), 2, "rows stay put while the picker is open");
    s.selector_act(&host(), SelectorAct::Open(false), &mut tx);
    s.selector_act(&host(), SelectorAct::Open(true), &mut tx);
    assert_eq!(shown(&s).list[0].rows.len(), 3);

    s.draft_mut(&host()).selector.set_query("zeta 4".into());
    assert_eq!(shown(&s).rows().count(), 1);
}

#[test]
fn a_long_list_builds_only_the_rows_in_sight() {
    let mut rt = chat_at((1280.0, 800.0));
    rt.update_if(|s, tx| {
        s.opencode_open_models(&host(), tx);
        true
    });
    settle(&mut rt);
    let built = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("composer-chat-chat-1-model-") && k.ends_with("-btn"))).count();
    assert!(built > 3 && built < 100, "{built} of 180 rows built");
    let last = format!("{KEY}-model-zeta/coder-4-btn");
    assert!(!present(&rt, &last));
    // Up from the first row wraps to the last, which comes into sight.
    rt.update_if(|s, tx| {
        s.draft_mut(&host()).selector.highlight = Some(0);
        s.selector_act(&host(), SelectorAct::SearchKey(ui::composer::selector::NavKey::Up), tx);
        true
    });
    settle(&mut rt);
    assert!(present(&rt, &last), "the last row is revealed");
}

#[test]
fn other_agents_keep_their_composer() {
    let mut s = chat(false);
    assert!(!s.mode_view(&host()).unwrap().opencode);
    assert!(!s.composer_key(&host(), &shift_tab(), &mut Tx::default()));
    let sections = s.slash_option_sections(&host(), "");
    assert_eq!(sections[0].items.len(), 180);
    s.save_picks(OC.into(), json!({ "modelId": "x", "configValues": { "mode": "plan" } }));
    assert_eq!(saved(&s)["configValues"]["mode"], "plan");
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        install(s, true);
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    crate::chat_docks_tests::ask(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "content": [{ "type": "text", "text": "Review the parser" }] }, 2] }));
    settle(&mut rt);
    rt
}

/// Not a check: renders the composer to `opencode-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_composer_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_composer_png() {
    fn save(rt: &mut Runtime<State>, name: &str) {
        settle(rt);
        let px = rt.capture_subtree_pixels("overlay-root").unwrap();
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let mut rt = chat_at((1100.0, 760.0));
    rt.update_if(|s, _| {
        s.composer_control(&host(), ControlAct::ModeMenu(true));
        true
    });
    save(&mut rt, "agents");
    for (size, name) in [((1100.0, 760.0), "models"), ((390.0, 844.0), "models-phone")] {
        let mut rt = chat_at(size);
        rt.update_if(|s, tx| {
            s.opencode_open_models(&host(), tx);
            true
        });
        save(&mut rt, name);
    }
    let mut rt = chat_at((1100.0, 760.0));
    tap(&mut rt, &format!("{KEY}-field"));
    rt.key(KeyEvent { key: Key::Text("/".into()), mods: Mods::default() });
    save(&mut rt, "slash");
}
