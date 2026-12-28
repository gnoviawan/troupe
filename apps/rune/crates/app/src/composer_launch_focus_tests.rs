use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;

const LAUNCHER: &str = "composer-launcher-p-a-field";
const FIELD: &str = "composer-chat-chat-1-field";

/// Alpha's launcher open at `size`, its field focused.
fn launcher_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.session.host = Some(crate::host::Host::quiet());
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    // Through an update, as the app loads them: the field draws again, now editable.
    rt.update_if(|s, _| {
        s.agents_loaded(Some(serde_json::json!([{ "id": "cfg", "name": "A" }])));
        s.last_agent_loaded(Some(serde_json::json!({ "agentId": "cli-tool", "mode": "cli" })));
        true
    });
    rt.frame(0.05);
    if size.0 > 768.0 {
        crate::tests::tap(&mut rt, LAUNCHER);
        assert_eq!(focused(&mut rt).as_deref(), Some(LAUNCHER));
    }
    rt
}

/// What `open_launched_chat` does once the session exists: the chat opens in the pane, still
/// loading (its field disabled), and asks for focus.
fn launched(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.chat.loaded.remove("chat-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.request_launch_focus("chat-1");
        true
    });
    frame(rt, 0.1);
    frame(rt, 0.15);
}

fn loads(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.session.chat.loaded.insert("chat-1".into());
        true
    });
    frame(rt, 0.2);
    frame(rt, 0.25);
}

/// A frame, then the app's poll (a bare `Runtime` runs no poll).
fn frame(rt: &mut Runtime<State>, now: f64) {
    rt.frame(now);
    rt.update_if(move |s, tx| crate::poll(s, now, tx));
    rt.frame(now);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

#[test]
fn the_launched_chat_takes_focus_once_its_field_is_editable() {
    let mut rt = launcher_at((1280.0, 800.0));
    launched(&mut rt);
    assert_ne!(focused(&mut rt).as_deref(), Some(FIELD), "a loading chat's field takes no input yet");
    assert!(rt.state.session.composer.launch_focus.session.is_some(), "the request waits");
    loads(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some(FIELD), "Tab now reaches the composer");
    assert!(rt.state.session.composer.launch_focus.session.is_none(), "one request, used");
}

#[test]
fn focus_the_user_moved_meanwhile_stays_where_it_is() {
    let mut rt = launcher_at((1280.0, 800.0));
    launched(&mut rt);
    // The user clicks somewhere else on screen while the chat loads.
    let now = focused(&mut rt);
    let other = rt
        .elements()
        .into_iter()
        .filter(|e| e.focusable && !e.exiting)
        .filter_map(|e| e.key)
        .find(|k| {
            Some(k) != now.as_ref()
                && k != FIELD
                && !k.starts_with("composer-")
                && !k.starts_with("workspace-switch")
        })
        .expect("another focusable element");
    crate::tests::tap(&mut rt, &other);
    frame(&mut rt, 0.17);
    assert_eq!(focused(&mut rt).as_deref(), Some(other.as_str()));
    loads(&mut rt);
    assert_ne!(focused(&mut rt).as_deref(), Some(FIELD));
    assert!(rt.state.session.composer.launch_focus.session.is_none(), "the request is dropped");
}

#[test]
fn the_phone_gets_no_focus_after_a_launch() {
    let mut rt = launcher_at((390.0, 844.0));
    launched(&mut rt);
    loads(&mut rt);
    assert_ne!(focused(&mut rt).as_deref(), Some(FIELD), "no on-screen keyboard over the first reply");
    assert!(rt.state.session.composer.launch_focus.session.is_none());
}

#[test]
fn reopening_a_chat_asks_for_no_focus() {
    let mut rt = launcher_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    frame(&mut rt, 0.1);
    frame(&mut rt, 0.15);
    assert_ne!(focused(&mut rt).as_deref(), Some(FIELD));
}

#[test]
fn only_the_leaving_launcher_counts_as_the_hand_off() {
    use crate::composer_launch_focus::follow_focus;
    let key = |k: &str| Some(k.to_owned());
    let (mut baseline, mut leaving) = (None, None);
    // The launch is first polled while its launcher holds focus.
    assert!(!follow_focus(&mut baseline, &mut leaving, &key(LAUNCHER), FIELD));
    // Its field goes away and focus lands on its own somewhere: not the user.
    assert!(!follow_focus(&mut baseline, &mut leaving, &key("tool-strip-explorer"), FIELD));
    // The user opens another pane's launcher and types in it: that is a move.
    assert!(follow_focus(&mut baseline, &mut leaving, &key("composer-launcher-p-b-field"), FIELD));
    // Focus in the chat's own field never is.
    assert!(!follow_focus(&mut baseline, &mut leaving, &key(FIELD), FIELD));
}

#[test]
fn a_second_launcher_holding_focus_at_the_first_poll_is_left_alone_once_it_changes() {
    use crate::composer_launch_focus::follow_focus;
    let key = |k: &str| Some(k.to_owned());
    let (mut baseline, mut leaving) = (None, None);
    assert!(!follow_focus(&mut baseline, &mut leaving, &key(LAUNCHER), FIELD));
    // Straight from the leaving launcher into another launcher: the baseline follows once
    // (the leaving one let go), and a further change to the user's launcher is a move.
    assert!(!follow_focus(&mut baseline, &mut leaving, &None, FIELD));
    assert!(follow_focus(&mut baseline, &mut leaving, &key("composer-launcher-p-b-field"), FIELD));
}

/// Escape reaches Settings, not a field under it.
fn one_escape_closes_settings(rt: &mut Runtime<State>) {
    rt.on_key = Some(|s, key, tx| crate::keys::on_key(s, key, tx));
    assert!(rt.state.overlays.is_open(crate::settings_view::APP));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.2);
    assert!(!rt.state.overlays.is_open(crate::settings_view::APP));
}

/// Its shortcut opens Settings without a press that takes the focus from the launcher.
#[test]
fn settings_takes_the_keys_from_the_launcher_it_covers() {
    let mut rt = launcher_at((1280.0, 800.0));

    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    rt.frame(0.1);

    one_escape_closes_settings(&mut rt);
}

/// A Send to another computer leaves this one while the launcher's field has the focus. Settings
/// opened there shows this computer under it.
#[test]
fn settings_takes_the_keys_from_a_launcher_that_was_left_with_the_focus() {
    let mut rt = launcher_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        let mut other = crate::tests::loaded();
        other.host_switcher.active_host_id = "host-b".into();
        other.waker = Some(std::sync::Arc::new(|| {}));
        s.waker = other.waker.clone();
        s.fleet.parked.insert("host-b".into(), Box::new(other));
        s.switch_host("host-b");
        true
    });
    rt.frame(0.1);

    crate::tests::tap(&mut rt, "rail-settings");

    assert_eq!(rt.state.host_switcher.active_host_id, model::remote_cache::LOCAL_HOST_ID);
    one_escape_closes_settings(&mut rt);
}
