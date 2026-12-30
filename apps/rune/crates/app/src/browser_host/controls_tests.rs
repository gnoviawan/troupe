//! Zoom, find bar, page dialogs, file chooser and the consent strip: each
//! sends its host request on a user tab and nothing on an agent's tab.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};

use super::tests::{accept_local_probe, state_with_agent_tab, state_with_project, stop_agent};
use crate::State;
use crate::tests::present;

/// A user tab the host opened as `host-tab-1`, with the sent queue cleared.
pub(super) fn live_tab() -> (State, String) {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("127.0.0.1:8199/test".into()));
    accept_local_probe(&mut s, true);
    let call = s
        .session.sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_open" => Some(*call),
            _ => None,
        })
        .expect("browser_tab_open sent");
    let tab_id = s.browser.focused.clone().expect("focused tab");
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({
            "tabId": "host-tab-1",
            "tab": { "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/test", "title": "Test",
                     "loading": false, "agentControlled": false, "epoch": 1 }
        }))),
    });
    s.session.sync.sent.clear();
    (s, tab_id)
}

fn raw(s: &State, kind: &str) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind: k, payload, .. } if k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn last_raw_call(s: &State, kind: &str) -> u64 {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::RawCall { call, kind: k, .. } if k == kind => Some(*call),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {kind} sent"))
}

fn view_with_dialog(host_tab: &str, dialog: Value) -> Value {
    json!({ "tabId": host_tab, "url": "http://127.0.0.1:8199/test", "title": "Test",
            "loading": false, "agentControlled": host_tab.starts_with("agent-"), "epoch": 2, "dialog": dialog })
}

/// Focuses the split pane the agent's tab opened in (it opens without focus).
fn focus_agent_pane(s: &mut State) {
    let root = s.session.workspace.root();
    let pane = model::workspace::leaves(root)
        .into_iter()
        .find(|l| l.tabs.iter().any(|t| matches!(t, model::workspace::Tab::Browser { browser_tab_id, .. } if browser_tab_id == "agent-tab-9")))
        .map(|l| l.id.clone())
        .expect("agent tab pane");
    s.session.workspace.step(model::workspace::Event::SetActivePane(pane));
}

/// A `tab_updated` view on the tab's screencast watch, as the host pushes it.
pub(super) fn push_view(s: &mut State, view: Value) {
    let scope = view["tabId"].as_str().unwrap().to_owned();
    s.apply(Output::WatchDelta {
        watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
        scope,
        delta: json!({ "event": "tab_updated", "tab": view }),
    });
}

fn render(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(size.0 < 500.0, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn zoom_steps_send_the_factor_and_the_pill_shows_off_100() {
    let (mut s, tab) = live_tab();
    s.browser_step_zoom(&tab, true);
    let sent = raw(&s, "browser_tab_zoom");
    assert_eq!(sent.len(), 1, "one zoom request");
    assert_eq!(sent[0]["tabId"], "host-tab-1");
    let factor = sent[0]["factor"].as_f64().unwrap();
    assert!(factor > 1.0, "zoomed in: {factor}");

    s.browser_reset_zoom(&tab);
    assert_eq!(raw(&s, "browser_tab_zoom").last().unwrap()["factor"].as_f64(), Some(1.0));

    s.browser_set_zoom(&tab, 1.25);
    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, &format!("browser-zoom-pill-{tab}")), "the pill shows at 125%");
}

#[test]
fn zoom_is_reapplied_after_a_load_finishes() {
    let (mut s, tab) = live_tab();
    s.browser_set_zoom(&tab, 1.5);
    s.session.sync.sent.clear();
    let view = |loading: bool| {
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/next", "title": "Next",
                "loading": loading, "agentControlled": false, "epoch": 3 })
    };
    push_view(&mut s, view(true));
    assert!(raw(&s, "browser_tab_zoom").is_empty(), "nothing while loading");
    push_view(&mut s, view(false));
    assert_eq!(raw(&s, "browser_tab_zoom").len(), 1, "the zoom is sent again after the load");
}

#[test]
fn find_bar_searches_as_typed_counts_matches_and_clears_on_close() {
    let (mut s, tab) = live_tab();
    let mut tx = rune::Tx::default();
    let find_key = rune::KeyEvent {
        key: rune::Key::Command('f'),
        mods: rune::Mods { cmd: true, ctrl: cfg!(not(target_os = "macos")), ..Default::default() },
    };
    assert_eq!(s.browser_key_event(&tab, &find_key, true, &mut tx), ui::browser::KeyDisposition::Handled);
    assert!(s.browser.panes[&tab].find.is_some(), "Cmd/Ctrl+F opens the find bar");

    s.browser.panes.get_mut(&tab).unwrap().find.as_mut().unwrap().edit = rune::TextEdit::new("hello");
    s.pump_browsers(&mut tx);
    let sent = raw(&s, "browser_tab_find");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["query"], "hello");
    assert_eq!(sent[0]["direction"], "next");

    let call = last_raw_call(&s, "browser_tab_find");
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "current": 2, "total": 5 }))) });
    let find = s.browser.panes[&tab].find.clone().unwrap();
    assert_eq!(model::browser::find_status(find.current, find.total, find.searched), "2/5");

    s.browser_find(&tab, true);
    assert_eq!(raw(&s, "browser_tab_find").last().unwrap()["direction"], "prev");

    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, &format!("browser-find-{tab}")), "the find bar shows");
    let mut s = rt.state;
    s.session.sync.sent.clear();
    s.browser_close_find(&tab);
    assert!(s.browser.panes[&tab].find.is_none());
    assert_eq!(raw(&s, "browser_tab_find").last().unwrap()["clear"], true, "closing clears the highlight");
}

#[test]
fn prompt_dialog_shows_over_the_page_and_answers_with_the_typed_text() {
    let (mut s, tab) = live_tab();
    push_view(
        &mut s,
        view_with_dialog("host-tab-1", json!({ "kind": "prompt", "message": "Name?", "default_text": "Ada", "state": "open" })),
    );
    assert_eq!(s.browser.panes[&tab].prompt_edit.text, "Ada", "the field starts with the page's default");
    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, &format!("browser-dialog-{tab}")));
    assert!(present(&rt, &format!("browser-dialog-input-{tab}")));
    assert!(present(&rt, &format!("browser-dialog-cancel-{tab}")));
    let mut s = rt.state;
    s.browser.panes.get_mut(&tab).unwrap().prompt_edit = rune::TextEdit::new("Grace");
    s.browser_answer_dialog(&tab, true);
    let sent = raw(&s, "browser_tab_dialog");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["action"], "accept");
    assert_eq!(sent[0]["text"], "Grace");
    assert!(s.browser.session.tabs[&tab].dialog.is_none(), "the answered dialog leaves");
}

#[test]
fn alert_has_only_ok_and_confirm_cancel_dismisses() {
    let (mut s, tab) = live_tab();
    push_view(&mut s, view_with_dialog("host-tab-1", json!({ "kind": "alert", "message": "Hi" })));
    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, &format!("browser-dialog-ok-{tab}")));
    assert!(!present(&rt, &format!("browser-dialog-cancel-{tab}")), "an alert has no Cancel");
    let mut s = rt.state;
    s.browser_answer_dialog(&tab, true);
    assert!(raw(&s, "browser_tab_dialog")[0].get("text").is_none(), "only a prompt sends text");

    push_view(&mut s, view_with_dialog("host-tab-1", json!({ "kind": "confirm", "message": "Sure?" })));
    s.session.sync.sent.clear();
    s.browser_answer_dialog(&tab, false);
    assert_eq!(raw(&s, "browser_tab_dialog")[0]["action"], "dismiss");
}

#[test]
fn agent_tab_dialog_is_shown_but_left_to_the_agent_until_stop() {
    let mut s = state_with_agent_tab();
    let tab = "agent-tab-9";
    push_view(&mut s, view_with_dialog(tab, json!({ "kind": "confirm", "message": "Delete?" })));
    assert!(s.browser.session.tabs[tab].dialog.is_some(), "the page's dialog is shown");
    s.browser_answer_dialog(tab, true);
    assert!(raw(&s, "browser_tab_dialog").is_empty(), "the user cannot answer for the agent");
    assert!(s.browser.session.tabs[tab].dialog.is_some());

    stop_agent(&mut s, true);
    s.browser_answer_dialog(tab, true);
    assert_eq!(raw(&s, "browser_tab_dialog").len(), 1, "after Stop the user answers");
}

#[test]
fn context_menu_choose_files_sets_project_files_on_the_input_at_the_press() {
    let (mut s, tab) = live_tab();
    s.browser.menu_point = Some((40.0, 60.0));
    let mut tx = rune::Tx::default();
    s.browser_context_action(&tab, ui::browser::ContextAction::ChooseFiles, &mut tx);
    assert!(s.browser.panes[&tab].file_pick.is_some(), "the chooser opens");
    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, "browser-file-pick-input"));
    let mut s = rt.state;
    s.browser.panes.get_mut(&tab).unwrap().file_pick.as_mut().unwrap().edit =
        rune::TextEdit::new("docs/a.pdf, ./b.png");
    s.browser_submit_file_pick(&tab);
    let sent = raw(&s, "browser_tab_file_chooser");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["x"].as_f64(), Some(40.0));
    assert_eq!(sent[0]["y"].as_f64(), Some(60.0));
    assert_eq!(sent[0]["files"], json!(["/tmp/demo/docs/a.pdf", "/tmp/demo/b.png"]));
    assert!(s.browser.panes[&tab].file_pick.is_none(), "the chooser closes");
}

#[test]
fn agent_tab_gets_no_find_zoom_or_file_chooser_from_the_user() {
    let mut s = state_with_agent_tab();
    let tab = "agent-tab-9";
    s.browser_open_find(tab);
    s.browser_step_zoom(tab, true);
    s.browser_open_file_pick(tab, 4.0, 4.0);
    assert!(s.browser.panes[tab].find.is_none());
    assert!(s.browser.panes[tab].file_pick.is_none());
    assert!(raw(&s, "browser_tab_zoom").is_empty());
}

fn with_consent(s: &mut State) {
    focus_agent_pane(s);
    s.session.chat.acp.pending_browser_consents.insert(
        "host:ticket-1".into(),
        json!({
            "requestId": "host:ticket-1", "sessionId": "sess-1", "origin": "https://example.com",
            "targetKind": "web", "targetUrl": "https://example.com/login", "action": "password_submit",
            "profile": "ephemeral", "options": ["allow_session", "allow_project", "deny"]
        }),
    );
}

#[test]
fn consent_strip_hosts_the_ticket_in_the_pane_and_arms_before_answers_count() {
    use crate::consent_host::Surface;
    let mut s = state_with_agent_tab();
    with_consent(&mut s);
    let tab = "agent-tab-9";
    let (host, _) = s.browser_consent_host().expect("the focused browser tab hosts the strip");
    assert_eq!(host, tab);
    s.now = 10.0;
    let mut rt = render(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.consent_arm_tick(10.0);
        s.browser_consent_answer(Surface::Strip, "host:ticket-1".into(), "deny".into());
        false
    });
    assert!(rt.state.session.chat.acp.pending_browser_consents.contains_key("host:ticket-1"), "too early: ignored");
    rt.update_if(|s, _| {
        s.now = 11.0;
        s.browser_consent_answer(Surface::Chat, "host:ticket-1".into(), "deny".into());
        false
    });
    assert!(rt.state.session.chat.acp.pending_browser_consents.contains_key("host:ticket-1"), "no chat card drew it: its arming is not the strip's");
    rt.update_if(|s, _| {
        s.browser_consent_answer(Surface::Strip, "host:ticket-1".into(), "deny".into());
        true
    });
    assert!(!rt.state.session.chat.acp.pending_browser_consents.contains_key("host:ticket-1"), "armed: answered");
}

#[test]
fn a_strip_on_a_route_not_drawn_is_not_shown_and_never_arms() {
    use crate::consent_host::Surface;
    let mut s = state_with_agent_tab();
    with_consent(&mut s);
    s.route = crate::Route::Snapshots;
    s.now = 10.0;
    let mut rt = render(s, (1280.0, 800.0));
    assert!(!present(&rt, "browser-consent-strip-agent-tab-9"), "another route: no strip on screen");
    rt.update_if(|s, _| {
        s.consent_arm_tick(10.0);
        s.now = 11.0;
        s.consent_arm_tick(11.0);
        false
    });
    assert!(rt.state.browser_consent_host().is_some(), "the workspace still holds the browser tab");
    assert!(!rt.state.consent_armed(Surface::Strip, "host:ticket-1"), "a strip not drawn counts as not shown");
}

#[test]
fn consent_strip_renders_in_the_pane() {
    let mut s = state_with_agent_tab();
    with_consent(&mut s);
    let rt = render(s, (1280.0, 800.0));
    assert!(present(&rt, "browser-consent-strip-agent-tab-9"));
    assert!(present(&rt, "browser-consent-strip-deny"));
}

#[test]
fn phone_layout_shows_the_strip_dialog_and_find_bar() {
    let mut s = state_with_agent_tab();
    with_consent(&mut s);
    stop_agent(&mut s, true);
    with_consent(&mut s);
    let tab = "agent-tab-9";
    push_view(&mut s, view_with_dialog(tab, json!({ "kind": "alert", "message": "Hi" })));
    s.browser_open_find(tab);
    let rt = render(s, (390.0, 844.0));
    assert!(present(&rt, &format!("browser-consent-strip-{tab}")), "strip on the phone");
    assert!(present(&rt, &format!("browser-dialog-{tab}")), "dialog on the phone");
    assert!(present(&rt, &format!("browser-find-{tab}")), "find bar on the phone");
}

/// The host's `TabView` carries the dialog in camelCase (`defaultText`), and
/// the `browser_tab_attach` reply carries the view: a pane that re-attaches
/// while the page waits on a dialog shows it without waiting for a push.
#[test]
fn reattach_reply_shows_the_dialog_the_page_opened_while_the_pane_was_away() {
    let mut s = state_with_project();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: json!({ "action": "opened", "tabId": "agent-tab-9", "sessionId": "sess-1",
                          "projectId": "proj-1", "url": "http://127.0.0.1:8199/" }),
    });
    let call = last_raw_call(&s, "browser_tab_attach");
    let tab = "agent-tab-9";
    assert!(s.browser.session.tabs[tab].dialog.is_none());
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({
            "tab": view_with_dialog(tab, json!({ "kind": "prompt", "message": "Name?", "defaultText": "Ada" }))
        }))),
    });
    let dialog = s.browser.session.tabs[tab].dialog.clone().expect("the re-attach shows the dialog");
    assert_eq!(dialog.kind, model::browser::BrowserDialogKind::Prompt);
    assert_eq!((dialog.message.as_str(), dialog.default_text.as_str()), ("Name?", "Ada"));
    assert_eq!(s.browser.panes[tab].prompt_edit.text, "Ada", "the prompt field starts at the page's default");

    // The host answers or dismisses it: the next view has no dialog.
    push_view(&mut s, json!({ "tabId": tab, "url": "http://127.0.0.1:8199/", "title": "Test",
                              "loading": false, "agentControlled": true, "epoch": 2 }));
    assert!(s.browser.session.tabs[tab].dialog.is_none(), "a view without a dialog clears it");
}

/// The answer names the dialog the user saw (`dialog.id` of the host's
/// view), so the host refuses it if the page has moved on to another.
#[test]
fn the_answer_carries_the_id_of_the_dialog_the_user_saw() {
    let (mut s, tab) = live_tab();
    push_view(&mut s, view_with_dialog("host-tab-1", json!({ "id": 4, "kind": "confirm", "message": "Sure?" })));
    s.browser_answer_dialog(&tab, true);
    let sent = raw(&s, "browser_tab_dialog");
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0]["dialogId"].clone(), sent[0]["action"].clone()), (json!(4), json!("accept")));
}

/// The file chooser dialog is built late in the frame: the text field menu draws after it, so
/// a right-click on its Files input opens a menu whose rows act on that input.
#[test]
fn the_text_field_menu_draws_above_the_file_chooser() {
    ui::overlay::text_menu::close();
    let (mut s, tab) = live_tab();
    s.browser.menu_point = Some((40.0, 60.0));
    let mut tx = rune::Tx::default();
    s.browser_context_action(&tab, ui::browser::ContextAction::ChooseFiles, &mut tx);
    s.browser.panes.get_mut(&tab).unwrap().file_pick.as_mut().unwrap().edit = rune::TextEdit::new("docs/a.pdf");
    let mut rt = render(s, (1280.0, 800.0));
    let (x, y) = rt.find("browser-file-pick-input").expect("the Files input");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.032);
    rt.frame(0.048);
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.label.as_deref() == Some("Select All"))
        .and_then(|e| e.key)
        .expect("the Select All row");
    let (x, y) = rt.find(&row).expect("the row on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.064);
    rt.frame(0.080);
    let edit = &rt.state.browser.panes[&tab].file_pick.as_ref().expect("the chooser stays open").edit;
    assert_eq!(edit.range(), (0, 10), "Select All reached the Files input");
    ui::overlay::text_menu::close();
}
