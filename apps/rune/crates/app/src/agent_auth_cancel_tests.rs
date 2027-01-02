use client::ws::{Command, Output};
use rune::Runtime;
use troupe_protocol::ws::WsWatchName;
use ui::composer::selector::SelectorAct;

use super::*;
use crate::tests::{loaded, present, runtime_with, tap};

pub(crate) const CODEX: &str = "acp-registry:codex-acp";

pub(crate) fn calls(s: &State, want: WsRequestType) -> Vec<(u64, Value)> {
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

pub(crate) fn last(s: &State, want: WsRequestType) -> (u64, Value) {
    calls(s, want).pop().unwrap_or_else(|| panic!("no {want:?} call"))
}

pub(crate) fn answer(s: &mut State, want: WsRequestType, result: Result<Value, WsError>) -> Value {
    let (call, payload) = last(s, want);
    s.apply(Output::Reply { call, result: result.map(Some) });
    s.flush_chat();
    payload
}

pub(crate) fn refused(code: &str, message: &str) -> WsError {
    WsError { code: code.into(), message: message.into(), details: None }
}

pub(crate) fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

pub(crate) fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && (e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words)))
}

pub(crate) fn tap_words(rt: &mut Runtime<State>, words: &str) {
    let rect = rt
        .elements()
        .iter()
        .rev()
        .find(|e| !e.exiting && (e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words)))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("nothing says {words}"));
    let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

pub(crate) fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

pub(crate) fn with_codex(s: &mut State) {
    s.agents_loaded(Some(json!([
        { "id": CODEX, "name": "Codex", "command": "npx", "args": ["-y", "@agentclientprotocol/codex-acp"], "env": {} },
        { "id": "other", "name": "Other", "command": "other", "args": [], "env": {} }
    ])));
}

pub(crate) fn spawned(agent: &str, methods: &[&str]) -> Value {
    let methods: Vec<Value> = methods.iter().map(|m| json!({ "id": m, "name": m, "type": "agent" })).collect();
    json!({ "agentId": agent, "capabilities": { "auth": { "logout": {} } }, "authMethods": methods, "hostAuthReady": false })
}

pub(crate) fn local(s: &mut State) {
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
}

pub(crate) fn prompt(s: &mut State, event: &str, payload: Value) {
    s.apply(Output::WatchDelta { watch: WsWatchName::Agents, scope: String::new(), delta: json!({ "event": event, "payload": payload }) });
}

fn code_prompt(s: &mut State, agent: &str) {
    prompt(s, "agent_sign_in_request", json!({ "agentId": agent, "requestId": "r1", "url": "https://auth.example/device", "message": "Enter this code: ABCD-1234" }));
}

fn browser_prompt(s: &mut State, agent: &str) {
    prompt(s, "browser_open_request", json!({ "agentId": agent, "url": "https://auth.example/start" }));
}

/// The launcher's picker on the setup of `config`, whose agent asks for a sign-in.
fn picker(config: &str) -> (State, Host) {
    let mut s = loaded();
    with_codex(&mut s);
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    let cwd = s.selector_ctx(&host).cwd;
    let mut agent = spawned("live", &[BROWSER, DEVICE_CODE]);
    agent["id"] = json!("live");
    s.session.chat.acp.agents.insert("live".into(), agent);
    s.session.chat.acp.agent_status.insert("live".into(), json!("connected"));
    s.session.chat.acp.config_to_live_agent.insert(format!("{config}\0{cwd}\0project\0p-a"), json!("live"));
    s.session.chat.acp.prepare_chat_errors.insert(model::acp::State::prepare_key(config, &cwd), json!({ "category": "auth", "label": "Authentication required", "detail": "Authentication required" }));
    s.selector_act_plain(&host, SelectorAct::Open(true));
    s.selector_act_plain(&host, SelectorAct::OpenSetup(config.into()));
    (s, host)
}

fn signing_in() -> (State, Host) {
    let (mut s, host) = picker(CODEX);
    s.selector_act_plain(&host, SelectorAct::SignInMethod { config_id: CODEX.into(), method_id: DEVICE_CODE.into() });
    assert_eq!(last(&s, WsRequestType::AuthenticateAgent).1["agentId"], "live");
    (s, host)
}

fn cancelled() -> Result<Value, WsError> {
    Err(refused(CANCELLED, "Sign-in was cancelled."))
}

#[test]
fn the_pickers_cancel_stops_the_sign_in_without_an_error() {
    let (s, host) = signing_in();
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.settle_all();
    rt.frame(0.1);
    let key = format!("{}-setup-auth-cancel", host.key());
    tap(&mut rt, &key);
    let s = &mut rt.state;
    assert_eq!(answer(s, WsRequestType::CancelAgentAuth, Ok(json!({ "cancelled": true }))), json!({ "agentId": "live" }));
    answer(s, WsRequestType::AuthenticateAgent, cancelled());
    assert!(s.session.composer.selector.signing_in.is_empty());
    assert!(toasts(s).is_empty(), "{:?}", toasts(s));

    // A new sign-in goes out, and a real failure still shows.
    s.selector_act_plain(&host, SelectorAct::SignInMethod { config_id: CODEX.into(), method_id: DEVICE_CODE.into() });
    assert_eq!(calls(s, WsRequestType::AuthenticateAgent).len(), 2);
    answer(s, WsRequestType::AuthenticateAgent, Err(refused("AUTHENTICATE_FAILED", "no")));
    assert_eq!(toasts(s), ["Could not send your message"]);
}

#[test]
fn dismissing_a_codex_prompt_cancels_its_sign_in() {
    for accepted in [None, Some(false), Some(true)] {
        let (mut s, _) = signing_in();
        match accepted {
            None => browser_prompt(&mut s, "live"),
            Some(accept) => {
                code_prompt(&mut s, "live");
                if accept {
                    s.agent_auth_accept("live".into());
                }
            }
        }
        let mut rt = runtime_with(s, (1280.0, 800.0));
        assert!(says(&rt, "Cancel sign-in"), "{accepted:?}");
        tap(&mut rt, "dismiss");
        let s = &mut rt.state;
        assert!(s.session.chat.acp.pending_sign_in.is_empty());
        answer(s, WsRequestType::CancelAgentAuth, Ok(json!({ "cancelled": true })));
        answer(s, WsRequestType::AuthenticateAgent, cancelled());
        assert!(toasts(s).is_empty(), "{:?}", toasts(s));
    }
}

#[test]
fn other_agents_keep_their_dismiss_and_get_no_cancel() {
    let (mut s, host) = picker("other");
    s.selector_act_plain(&host, SelectorAct::SignInMethod { config_id: "other".into(), method_id: BROWSER.into() });
    let cwd = s.selector_ctx(&host).cwd;
    let view = s.sign_in_view(&host, "other", "Other", &cwd, s.draft(&host).unwrap()).unwrap();
    assert!(view.signing_in_method.is_some() && !view.cancellable);
    browser_prompt(&mut s, "live");
    s.agent_auth_dismiss("live".into());
    assert!(s.session.chat.acp.pending_sign_in.is_empty());
    assert!(calls(&s, WsRequestType::CancelAgentAuth).is_empty());
}

#[test]
fn a_cancel_that_came_too_early_goes_again_and_a_refused_one_says_so() {
    let (mut s, _) = signing_in();
    s.agent_auth_cancel("live");
    s.agent_auth_cancel("live");
    assert_eq!(calls(&s, WsRequestType::CancelAgentAuth).len(), 1);
    answer(&mut s, WsRequestType::CancelAgentAuth, Ok(json!({ "cancelled": false })));
    answer(&mut s, WsRequestType::CancelAgentAuth, Ok(json!({ "cancelled": false })));
    assert_eq!(calls(&s, WsRequestType::CancelAgentAuth).len(), 2);

    let (mut s, _) = signing_in();
    s.agent_auth_cancel("live");
    answer(&mut s, WsRequestType::CancelAgentAuth, Err(refused("not_implemented", "unknown")));
    assert_eq!(toasts(&s), ["Could not cancel the Codex sign-in."]);
}

#[test]
fn a_sign_in_that_finished_before_its_cancel_counts() {
    let (mut s, _) = signing_in();
    s.agent_auth_cancel("live");
    answer(&mut s, WsRequestType::AuthenticateAgent, Ok(json!({})));
    answer(&mut s, WsRequestType::CancelAgentAuth, Ok(json!({ "cancelled": false })));
    assert_eq!(calls(&s, WsRequestType::CancelAgentAuth).len(), 1);
    assert!(s.session.composer.selector.signing_in.is_empty());
}

#[test]
fn the_device_code_leads_away_from_the_host() {
    let (mut s, host) = picker(CODEX);
    let order = |s: &State| -> Vec<String> {
        let cwd = s.selector_ctx(&host).cwd;
        s.sign_in_view(&host, CODEX, "Codex", &cwd, s.draft(&host).unwrap()).unwrap().methods.into_iter().map(|m| m.id).collect()
    };
    assert_eq!(order(&s), [DEVICE_CODE, BROWSER]);
    local(&mut s);
    assert_eq!(order(&s), [BROWSER, DEVICE_CODE]);

    let mut methods = ["api-key", BROWSER, "x", DEVICE_CODE, "gateway"];
    device_code_first(&mut methods, |m| m, false);
    assert_eq!(methods, ["api-key", DEVICE_CODE, BROWSER, "x", "gateway"]);
}

#[test]
fn a_missing_chatgpt_method_falls_back_to_the_other() {
    assert_eq!(fallback_method(BROWSER, &["api-key", DEVICE_CODE]), DEVICE_CODE);
    assert_eq!(fallback_method(DEVICE_CODE, &[BROWSER]), BROWSER);
    assert_eq!(fallback_method(BROWSER, &[BROWSER, DEVICE_CODE]), BROWSER);
    assert_eq!(fallback_method(BROWSER, &["api-key"]), BROWSER);
    assert_eq!(fallback_method("api-key", &[BROWSER]), "api-key");
}

#[test]
fn a_desktop_on_a_remote_host_keeps_the_paste_back() {
    let mut s = loaded();
    s.session.chat.acp.pending_sign_in.insert("a".into(), json!({ "kind": "browser", "url": "https://auth.example/start", "agentOpened": true }));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "redirect"));
}
