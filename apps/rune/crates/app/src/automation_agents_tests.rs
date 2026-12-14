//! The agent step's Agent and Model pickers, on the fixture's `extract` step (agent `claude`,
//! model `sonnet`).

use client::http::HttpError;
use model::automations::NodeSpec;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::tests::{present, runtime_with, tap};

fn agents_host(method: &str, path: &str) -> Value {
    if (method, path) == ("GET", "/api/automation-agents") {
        return json!([{ "agent_id": "claude", "name": "Claude Code" }, { "agent_id": "codex", "name": "Codex" }]);
    }
    host(method, path)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn on_extract() -> State {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_inspect(Some("extract".into()));
    s
}

fn spec(s: &State) -> (String, Option<String>) {
    let editor = s.session.automations.editor.as_ref().expect("editor");
    match &editor.draft.doc.graph.node("extract").expect("extract").spec {
        NodeSpec::Agent { agent_id, model, .. } => (agent_id.clone(), model.clone()),
        other => panic!("not an agent: {other:?}"),
    }
}

#[test]
fn opening_an_agent_step_lists_the_agents_and_shows_them_loading_until_they_land() {
    let s = on_extract();
    let sent: Vec<String> = s.session.automations.unsent.iter().map(|(_, r)| r.path.clone()).collect();
    assert!(sent.contains(&"/api/automation-agents".to_owned()), "{sent:?}");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "automation-agent-trigger") && present(&rt, "automation-model-trigger"));
    assert!(texts(&rt).iter().any(|t| t == "Agent") && texts(&rt).iter().any(|t| t == "Model"));
    rt.update_if(|s, _| {
        answer_all(s, &agents_host);
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);
    assert!(texts(&rt).iter().any(|t| t == "Claude Code"), "the saved agent shows by name: {:?}", texts(&rt));
}

#[test]
fn a_step_that_is_not_an_agent_lists_nothing() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_inspect(Some("fetch".into()));
    assert!(s.session.automations.unsent.iter().all(|(_, r)| r.path != "/api/automation-agents"));
}

#[test]
fn picking_another_agent_stores_it_and_clears_the_model() {
    let mut s = on_extract();
    answer_all(&mut s, &agents_host);
    assert_eq!(spec(&s), ("claude".into(), Some("sonnet".into())));
    s.agent_pick(1);
    assert_eq!(spec(&s), ("codex".into(), None), "commit({{ ...spec, agent_id, model: null }})");
    assert_eq!(s.session.automations.editor.as_ref().unwrap().draft.pending_ops().len(), 1);
    // Picking what is already saved is no edit.
    s.agent_pick(1);
    assert_eq!(s.session.automations.editor.as_ref().unwrap().draft.pending_ops().len(), 1);
}

#[test]
fn a_saved_agent_the_host_does_not_list_stays_visible_and_is_flagged() {
    let mut s = on_extract();
    answer_all(&mut s, &|m, p| if p == "/api/automation-agents" { json!([{ "agent_id": "codex", "name": "Codex" }]) } else { host(m, p) });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "claude"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Not a known agent. Start it once in a chat."));
}

#[test]
fn an_empty_list_says_how_to_get_agents() {
    let mut s = on_extract();
    answer_all(&mut s, &|m, p| if p == "/api/automation-agents" { json!([]) } else { host(m, p) });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    assert!(texts(&rt).iter().any(|t| t == "No agents yet. Start one once in a chat and it shows here."));
    assert!(texts(&rt).iter().any(|t| t == "claude"), "the saved agent stays");
}

#[test]
fn a_failed_list_names_the_error_and_retry_lists_again() {
    let mut s = on_extract();
    for (tag, _) in std::mem::take(&mut s.session.automations.unsent) {
        if let crate::automations::AutoFetch::Agents { .. } = tag {
            s.automation_replied(tag, Err(HttpError::Refused { status: 500, code: "IO".into(), message: "disk full".into() }));
        }
    }
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    assert!(texts(&rt).iter().any(|t| t == "Could not list the agents: disk full"), "{:?}", texts(&rt));
    assert!(present(&rt, "automation-agents-retry"));
    tap(&mut rt, "automation-agents-retry");
    let sent: Vec<String> = rt.state.session.automations.unsent.iter().map(|(_, r)| r.path.clone()).collect();
    assert!(sent.contains(&"/api/automation-agents".to_owned()), "{sent:?}");
    // A reply of another shape is a failure too, not an empty list.
    answer_all(&mut rt.state, &|_, _| json!({ "agents": [] }));
    assert!(matches!(rt.state.session.automations.agents.known, model::automations::agents::KnownAgents::Failed(_)));
}

#[test]
fn only_the_latest_list_reply_lands() {
    let mut s = on_extract();
    let first = std::mem::take(&mut s.session.automations.unsent);
    s.agents_load();
    for (tag, _) in first {
        if let crate::automations::AutoFetch::Agents { .. } = tag {
            s.automation_replied(tag, Ok(json!([{ "agent_id": "stale", "name": "Stale" }])));
        }
    }
    assert_eq!(s.session.automations.agents.known, model::automations::agents::KnownAgents::Loading);
}

#[test]
fn the_model_picker_lists_the_agents_live_models_and_default_clears_it() {
    let mut s = on_extract();
    answer_all(&mut s, &agents_host);
    s.session.chat.acp.agent_options_cache.insert(
        "claude".into(),
        json!({ "models": { "currentModelId": "sonnet", "availableModels": [{ "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }] } }),
    );
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    assert!(texts(&rt).iter().any(|t| t == "Sonnet"), "the saved model shows by name: {:?}", texts(&rt));
    rt.state.model_pick(2);
    assert_eq!(spec(&rt.state).1.as_deref(), Some("opus"));
    rt.state.model_pick(0);
    assert_eq!(spec(&rt.state).1, None, "Default is model: null");
}

#[test]
fn a_saved_model_the_agent_does_not_list_stays_and_an_unknown_list_says_to_run_it_once() {
    let mut s = on_extract();
    answer_all(&mut s, &agents_host);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "sonnet"), "the unlisted model stays visible: {shown:?}");
    assert!(shown.iter().any(|t| t == "Run this agent once in a chat to list its models."));
}

#[test]
fn the_models_saved_on_this_device_fill_in_when_no_chat_has_run() {
    let mut s = on_extract();
    answer_all(&mut s, &agents_host);
    s.session.composer.selector.catalogs.on_persisted("claude", json!({ "models": { "availableModels": [{ "modelId": "sonnet", "name": "Sonnet (saved)" }] } }));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    assert!(texts(&rt).iter().any(|t| t == "Sonnet (saved)"), "{:?}", texts(&rt));
}
