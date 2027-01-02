use std::sync::Arc;

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType};
use ui::composer::field::doc_of;
use ui::composer::menu::{self, Skill};
use ui::composer::{Part, Pill};

use super::{CommandCache, oc};
use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready};
use crate::push_tests::MemoryStore;

fn agent(opencode: bool) -> Value {
    let mut meta = json!({ "steering": { "supported": true } });
    if opencode {
        meta["troupe/opencode"] = json!({ "version": "2.7.0" });
    }
    json!({ "id": "agent-1", "capabilities": { "_meta": meta } })
}

fn list() -> Value {
    json!([
        { "name": "init", "description": "guided AGENTS.md setup" },
        { "name": "review", "description": "review changes [commit|branch|pr], defaults to uncommitted" },
        { "name": "compact", "description": "Compact the session" },
        { "name": "folder-id", "description": "Release the app" },
        { "name": "report", "description": "Use when the user wants to report an opencode issue or bug." },
    ])
}

fn skill(name: &str, folder: &str) -> Skill {
    Skill { name: name.into(), description: "Release the app".into(), scope: "project".into(), path: format!("/w/.agents/skills/{folder}/SKILL.md") }
}

fn open(s: &mut State, opencode: bool) -> Host {
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.acp.agents.insert("agent-1".into(), agent(opencode));
    s.session.chat.acp.config_to_live_agent.insert("cfg-a\0/w".into(), json!("agent-1"));
    let host = Host::Chat("chat-1".into());
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, vec![skill("release", "folder-id")]);
    s.apply_chat_event(WsEvent {
        sid: Some("chat-1".into()),
        seq: 1,
        kind: WsEventType::CommandsUpdate,
        payload: json!({ "agentId": "agent-1", "sessionId": "chat-1", "availableCommands": list() }),
    });
    host
}

fn chat(opencode: bool) -> (State, Host) {
    let mut s = ready();
    s.session.composer.opencode = CommandCache::with_store(Arc::new(MemoryStore::default()));
    let host = open(&mut s, opencode);
    (s, host)
}

fn typed(s: &mut State, host: &Host, text: &str) {
    s.draft_mut(host).edit.insert(text);
    s.composer_changed(host);
}

fn rows(s: &State, host: &Host) -> Vec<String> {
    s.menu_view(host).map(|v| menu::flat(&v.sections).iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
}

fn pick(s: &mut State, host: &Host, label: &str) {
    let view = s.menu_view(host).expect("the menu");
    let item = menu::flat(&view.sections).into_iter().find(|i| i.label == label).expect(label).clone();
    s.composer_pick(host, &item, &mut rune::Tx::default());
}

fn sent(s: &State, kind: WsRequestType) -> Vec<String> {
    calls(s, kind).into_iter().map(|(_, p)| p["content"][0]["text"].as_str().unwrap_or_default().to_owned()).collect()
}

#[test]
fn skills_show_once_and_opencodes_own_are_in_the_dollar_menu() {
    let (mut s, host) = chat(true);
    typed(&mut s, &host, "/");
    assert_eq!(rows(&s, &host), ["/release", "/report", "/init", "/review", "/compact"]);
    s.set_setting(crate::composer_skills::SETTING, json!(true));
    s.draft_mut(&host).edit.clear();
    typed(&mut s, &host, "$");
    assert_eq!(rows(&s, &host), ["$release", "$report"]);
    typed(&mut s, &host, "report this bug");
    s.composer_send(&host);
    assert_eq!(sent(&s, WsRequestType::SendPrompt), ["# Agent Skills\n\nreport: opencode-skill:report\n\n---\n\n(report) this bug"]);
}

#[test]
fn a_skill_does_not_hide_a_command() {
    let (mut s, host) = chat(true);
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, vec![skill("review", "review")]);
    typed(&mut s, &host, "/review");
    let view = s.menu_view(&host).expect("the menu");
    assert!(menu::flat(&view.sections).iter().any(|i| matches!(&i.row, menu::Row::Command { name, .. } if name == "review")));
}

#[test]
fn other_agents_keep_their_menu() {
    let (mut s, host) = chat(false);
    typed(&mut s, &host, "/");
    assert_eq!(rows(&s, &host), ["/release", "/init", "/review", "/compact", "/folder-id", "/report"]);
    assert!(s.host_commands(&Host::Launcher("p-a".into())).is_empty());
}

#[test]
fn a_command_picked_mid_message_goes_first() {
    let (mut s, host) = chat(true);
    typed(&mut s, &host, "main /rev");
    pick(&mut s, &host, "/review");
    let doc = doc_of(&s.draft(&host).expect("the draft").edit);
    assert_eq!(doc.parts, [Part::Pill(Pill::Command { name: "review".into() }), Part::Text(" main".into())]);
    s.composer_send(&host);
    assert_eq!(sent(&s, WsRequestType::SendPrompt), ["/review main"]);
}

#[test]
fn a_new_chat_offers_the_commands_kept_from_before() {
    let store = Arc::new(MemoryStore::default());
    let mut s = ready();
    s.session.composer.opencode = CommandCache::with_store(store.clone());
    open(&mut s, true);

    // After a restart no OpenCode runs yet.
    let mut s = ready();
    s.session.composer.opencode = CommandCache::with_store(store);
    let host = Host::Launcher("p-a".into());
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, Vec::new());
    typed(&mut s, &host, "/");
    assert_eq!(rows(&s, &host), ["/folder-id", "/report", "/init", "/review", "/compact"]);
    pick(&mut s, &host, "/report");
    assert!(s.skill_paths(&host).contains(&("report".into(), "opencode-skill:report".into())));
}

fn busy(s: &mut State) {
    let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
    session.active_turn = true;
    session.open_turn_id = Some("turn:t1".into());
}

#[test]
fn enter_queues_until_the_setting_makes_it_steer() {
    let (mut s, host) = chat(true);
    busy(&mut s);
    typed(&mut s, &host, "one");
    s.composer_send(&host);
    assert_eq!(s.queue_rows(&host).len(), 1);
    assert!(sent(&s, WsRequestType::SteerPrompt).is_empty());

    let (mut s, host) = chat(true);
    s.set_setting(oc::ENTER_STEERS, json!(true));
    busy(&mut s);
    typed(&mut s, &host, "two");
    s.composer_send(&host);
    assert_eq!(sent(&s, WsRequestType::SteerPrompt), ["two"]);
    assert!(s.queue_rows(&host).is_empty());

    typed(&mut s, &host, "/review main");
    s.composer_send(&host);
    typed(&mut s, &host, "three");
    s.composer_send(&host);
    assert_eq!(sent(&s, WsRequestType::SteerPrompt), ["two"], "a command waits, and so does what follows it");
    assert_eq!(s.queue_rows(&host).len(), 2);
}

#[test]
fn enter_never_stops_an_agent_that_cannot_steer() {
    let (mut s, host) = chat(false);
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
    s.set_setting(oc::ENTER_STEERS, json!(true));
    busy(&mut s);
    typed(&mut s, &host, "one");
    s.composer_send(&host);
    assert_eq!(s.queue_rows(&host).len(), 1);
    assert!(calls(&s, WsRequestType::CancelPrompt).is_empty());
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

fn shown(size: (f32, f32)) -> (Runtime<State>, Host) {
    let (mut s, host) = chat(true);
    if s.session.host.is_none() {
        s.session.host = Some(crate::host::Host::quiet());
    }
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    settle(&mut rt);
    (rt, host)
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.05);
}

fn keys(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        press(rt, Key::Text(c.into()));
    }
}

#[test]
fn the_keyboard_picks_a_command_and_enter_steers() {
    let (mut rt, host) = shown((1280.0, 800.0));
    crate::tests::tap(&mut rt, "composer-chat-chat-1-field");
    keys(&mut rt, "main /rev");
    settle(&mut rt);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    let doc = doc_of(&rt.state.draft(&host).expect("the draft").edit);
    assert_eq!(doc.parts[0], Part::Pill(Pill::Command { name: "review".into() }));
    rt.update_if(|s, _| {
        s.draft_mut(&host).edit.clear();
        s.set_setting(oc::ENTER_STEERS, json!(true));
        busy(s);
        true
    });
    settle(&mut rt);
    keys(&mut rt, "use staging");
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(sent(&rt.state, WsRequestType::SteerPrompt), ["use staging"]);
}

#[test]
fn a_new_chat_starts_with_a_kept_skill() {
    let (mut s, host) = crate::launch_claim_tests::warmed();
    s.session.composer.opencode = CommandCache::with_store(Arc::new(MemoryStore::default()));
    open(&mut s, true);
    s.session.chat.acp.agents.insert("agent-w".into(), agent(true));
    let root = s.skills_root(&host);
    s.session.composer.skills.insert(root, Vec::new());
    typed(&mut s, &host, "/rep");
    pick(&mut s, &host, "/report");
    typed(&mut s, &host, "it");
    s.composer_send(&host);
    s.flush_chat();
    assert_eq!(sent(&s, WsRequestType::SendPrompt), ["# Agent Skills\n\nreport: opencode-skill:report\n\n---\n\n(report) it"]);
}

#[test]
fn the_preferences_page_turns_steering_with_enter_on() {
    let (mut rt, _) = shown((1280.0, 2400.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    settle(&mut rt);
    assert!(!rt.state.settings.bool(oc::ENTER_STEERS), "off by default");
    crate::tests::tap(&mut rt, "enter-steers-switch");
    settle(&mut rt);
    assert!(rt.state.settings.bool(oc::ENTER_STEERS));
}

/// Not a check: renders `prompt-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_prompt_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_prompt_png() {
    fn save(rt: &mut Runtime<State>, key: &str, name: &str) {
        settle(rt);
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("prompt-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let (mut rt, _) = shown((1280.0, 800.0));
    crate::tests::tap(&mut rt, "composer-chat-chat-1-field");
    keys(&mut rt, "/");
    save(&mut rt, "composer-chat-chat-1-menu", "menu");

    let (mut rt, _) = shown((1280.0, 2400.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    save(&mut rt, "composer-settings", "setting");
}
