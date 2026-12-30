use serde_json::json;

use super::*;

fn known(ids: &[(&str, &str)]) -> KnownAgents {
    KnownAgents::Ready(ids.iter().map(|(id, name)| KnownAgent { agent_id: (*id).into(), name: (*name).into() }).collect())
}

#[test]
fn the_picker_lists_agents_by_name_and_picks_the_saved_one() {
    let picker = agent_picker(&known(&[("claude", "Claude Code"), ("codex", "Codex")]), "codex");
    assert_eq!(picker.options.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Claude Code", "Codex"]);
    assert_eq!(picker.selected, Some(1));
    assert_eq!((picker.error, picker.help, picker.retry, picker.disabled), (None, None, false, false));
}

#[test]
fn loading_disables_the_picker_and_says_so() {
    let picker = agent_picker(&KnownAgents::Loading, "");
    assert!(picker.disabled);
    assert_eq!(picker.placeholder, "Loading…");
    assert_eq!(picker.selected, None);
    assert_eq!(agent_picker(&known(&[("a", "A")]), "").placeholder, "Pick an agent");
}

#[test]
fn a_failed_list_names_the_error_and_offers_retry_but_keeps_the_saved_agent_visible() {
    let picker = agent_picker(&KnownAgents::Failed("down".into()), "claude");
    assert_eq!(picker.error.as_deref(), Some("Could not list the agents: down"));
    assert!(picker.retry);
    assert_eq!(picker.options, [Choice { value: "claude".into(), label: "claude".into() }]);
    assert_eq!(picker.selected, Some(0));
}

#[test]
fn an_empty_list_says_how_to_get_agents() {
    let picker = agent_picker(&known(&[]), "");
    assert_eq!(picker.help, Some("No agents yet. Start one once in a chat and it shows here."));
    assert!(picker.options.is_empty());
    // A saved value stays visible without the "not known" error: nothing is known.
    let kept = agent_picker(&known(&[]), "gone");
    assert_eq!(kept.options.len(), 1);
    assert_eq!(kept.error, None);
}

#[test]
fn an_agent_the_host_does_not_list_stays_visible_and_is_flagged() {
    let picker = agent_picker(&known(&[("claude", "Claude Code")]), "old-agent");
    assert_eq!(picker.options.last().map(|c| c.label.as_str()), Some("old-agent"));
    assert_eq!(picker.selected, Some(1));
    assert_eq!(picker.error.as_deref(), Some("Not a known agent. Start it once in a chat."));
    assert_eq!(picker.help, None);
}

#[test]
fn models_come_from_the_live_list_even_when_empty_else_the_saved_one() {
    let live = json!({ "currentModelId": "a", "availableModels": [{ "modelId": "a", "name": "Alpha" }, { "modelId": "b" }] });
    let saved = json!({ "availableModels": [{ "modelId": "z", "name": "Zed" }] });
    let from_live = models_of(Some(&live), Some(&saved));
    assert_eq!(from_live.iter().map(|c| (c.value.as_str(), c.label.as_str())).collect::<Vec<_>>(), [("a", "Alpha"), ("b", "b")]);
    assert_eq!(models_of(None, Some(&saved)).len(), 1);
    assert!(models_of(Some(&json!({ "availableModels": [] })), Some(&saved)).is_empty());
    assert!(models_of(None, None).is_empty());
    assert!(models_of(Some(&json!({ "availableModels": "no" })), None).is_empty());
}

#[test]
fn the_model_picker_starts_with_default_and_keeps_an_unlisted_model() {
    let models = models_of(None, Some(&json!({ "availableModels": [{ "modelId": "m1", "name": "One" }] })));
    let none = model_picker("claude", &models, None);
    assert_eq!(none.options.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Default", "One"]);
    assert_eq!((none.selected, none.help), (Some(0), None));
    let saved = model_picker("claude", &models, Some("m1"));
    assert_eq!(saved.selected, Some(1));
    let stale = model_picker("claude", &models, Some("m0"));
    assert_eq!(stale.options.last().map(|c| c.label.as_str()), Some("m0"));
    assert_eq!(stale.selected, Some(2));
}

#[test]
fn an_agent_with_no_models_says_to_run_it_once() {
    let picker = model_picker("claude", &[], None);
    assert_eq!(picker.help, Some("Run this agent once in a chat to list its models."));
    assert_eq!(picker.options.len(), 1);
    assert_eq!(model_picker("", &[], None).help, None, "no agent, nothing to run");
}

#[test]
fn picking_stores_the_choice_and_ignores_the_saved_one() {
    let agents = agent_picker(&known(&[("claude", "Claude Code"), ("codex", "Codex")]), "claude");
    assert_eq!(picked_agent(&agents, 1, "claude"), Some("codex"));
    assert_eq!(picked_agent(&agents, 0, "claude"), None);
    let models = [Choice { value: "m1".into(), label: "One".into() }];
    let picker = model_picker("claude", &models, Some("m1"));
    assert_eq!(picked_model(&picker, 0, Some("m1")), Some(None), "Default clears the model");
    assert_eq!(picked_model(&picker, 1, Some("m1")), None);
    assert_eq!(picked_model(&model_picker("claude", &models, None), 1, None), Some(Some("m1")));
    assert_eq!(picked_model(&model_picker("claude", &models, None), 0, None), None);
    assert_eq!(picked_model(&picker, 9, None), None);
}
