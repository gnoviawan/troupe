use std::collections::BTreeSet;

use super::*;
use crate::selector::panel::{PanelUiState, project_panel};
use crate::selector::{AgentStatus, CatalogSource, ModelCatalog, StoredConfig, SupportedEntry};

const OC: &str = "acp-registry:opencode";
const OTHER: &str = "acp-registry:codex-acp";

fn stored(id: &str) -> StoredConfig {
    StoredConfig::from_value(&json!({ "id": id, "configId": id, "templateId": id.trim_start_matches("acp-registry:"), "name": id, "command": "x", "args": [] })).unwrap()
}

fn ready(id: &str) -> SupportedEntry {
    SupportedEntry {
        id: id.trim_start_matches("acp-registry:").to_owned(),
        config_id: id.to_owned(),
        agent_name: id.to_owned(),
        version: "1.0.0".to_owned(),
        external_version: None,
        description: String::new(),
        config: Some(stored(id)),
        status: AgentStatus::Ready,
        installable: false,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: None,
    }
}

fn model(value: &str, name: &str) -> CatalogModel {
    CatalogModel { value: value.into(), name: name.into(), description: None }
}

fn catalog() -> Vec<CatalogModel> {
    let mut models: Vec<CatalogModel> = (0..6).map(|n| model(&format!("acme/c{n}"), &format!("Acme Cloud / Coder {n}"))).collect();
    models.extend((0..5).map(|n| model(&format!("acme-local/org/l{n}"), &format!("Acme Local / Local {n}"))));
    models.push(model("zeta/coder-4", "Zeta Labs / Coder 4"));
    models
}

fn panel(current: &str, ui: &PanelUiState, recent: &[&str]) -> PanelProjection {
    let configs = [stored(OC), stored(OTHER)];
    let of = |id: &str| if id == OC { catalog() } else { vec![model("gpt", "GPT Five Mini")] };
    let option = json!({ "id": "model", "options": of(current) });
    let known = |id: &str| (id == OC || id == OTHER).then(|| ModelCatalog { id: "model".into(), source: CatalogSource::Config, options: of(id), current_value: None });
    let inp = PanelInputs {
        ui,
        is_draft: false,
        current_config_id: Some(current),
        armed_config_id: None,
        blocked: false,
        installing_config_id: None,
        entries: &[ready(OC), ready(OTHER)],
        agent_configs: &configs,
        model_option: Some(&option),
        model_value: Some("acme/c1"),
        live_catalog: None,
        usual: None,
        live_values: &BTreeMap::new(),
        effective_options: &[],
        model_status: None,
        other_catalog: ui.viewed_agent().and_then(known),
        other_error: None,
        favorites: &[],
        update_agent_ids: &BTreeSet::new(),
        known_catalog: &known,
        cached_options_of: &|_| Vec::new(),
    };
    let recent: Vec<String> = recent.iter().map(|r| (*r).to_owned()).collect();
    project(project_panel(&inp), &inp, &Source { is_opencode: &|id| id == OC, recent: &|_| recent.clone() })
}

fn labels(p: &PanelProjection) -> Vec<(&str, usize)> {
    p.list.iter().map(|s| (s.label.as_deref().unwrap_or(""), s.rows.len())).collect()
}

fn names(p: &PanelProjection) -> Vec<String> {
    p.rows().filter_map(|r| if let ListRow::Model(m) = r { Some(m.name()) } else { None }).collect()
}

fn query(q: &str) -> PanelUiState {
    PanelUiState { query: q.into(), ..PanelUiState::default() }
}

#[test]
fn models_group_by_provider_id() {
    let p = panel(OC, &PanelUiState::default(), &[]);
    assert_eq!(labels(&p), [("Acme Cloud", 6), ("Acme Local", 5), ("Zeta Labs", 1)]);
    assert_eq!(names(&p)[0], "Coder 0");
    assert!(virtualized(&p));
    let viewed = panel(OTHER, &PanelUiState { view: Some(OC.into()), ..PanelUiState::default() }, &[]);
    assert_eq!(labels(&viewed), labels(&p));
}

#[test]
fn two_providers_of_one_name_stay_apart() {
    let models = [model("a/1", "Same / One"), model("b/1", "Same / Two"), model("c/1", "Bare")];
    let out = sections(OC, &models, None, &[], &BTreeMap::new());
    let labels: Vec<_> = out.iter().filter_map(|s| s.label.as_deref()).collect();
    assert_eq!(labels, ["Same (a)", "Same (b)", "c"]);
}

#[test]
fn recent_models_come_first_and_once() {
    let p = panel(OC, &PanelUiState::default(), &["acme/c1", "gone/x", "zeta/coder-4"]);
    assert_eq!(labels(&p), [("Recent", 2), ("Acme Cloud", 5), ("Acme Local", 5)]);
    assert_eq!(names(&p)[0], "Acme Cloud / Coder 1");
    assert!(matches!(p.rows().next(), Some(ListRow::Model(m)) if m.active));
    assert_eq!(p.rows().count(), 12);
}

#[test]
fn a_folded_provider_stays_folded() {
    let mut ui = PanelUiState::default();
    let key = panel(OC, &ui, &[]).list[0].key.clone();
    ui.fold_section(key, false);
    assert_eq!(panel(OC, &ui, &[]).rows().count(), 6);
}

#[test]
fn each_word_of_a_search_counts() {
    let p = panel(OC, &query("zeta 4"), &[]);
    assert_eq!(names(&p), ["Zeta Labs / Coder 4"]);
    assert!(matches!(p.view, PanelView::Search { count: 1, .. }));
    assert_eq!(p.highlight, Some(0));
    assert!(virtualized(&p));
    assert_eq!(names(&panel(OTHER, &query("4 ZETA"), &[])), ["Zeta Labs / Coder 4"]);
    assert_eq!(names(&panel(OC, &query("coder 4"), &["zeta/coder-4"]))[0], "Zeta Labs / Coder 4");
}

#[test]
fn other_agents_keep_their_list_and_search() {
    let p = panel(OTHER, &PanelUiState::default(), &[]);
    assert!(!virtualized(&p));
    assert!(names(&panel(OTHER, &query("gpt mini"), &[])).is_empty());
    assert_eq!(names(&panel(OC, &query("five"), &[])), ["GPT Five Mini"]);
}

#[test]
fn recent_models_are_kept_newest_first() {
    let mut saved = json!({ "modelId": "a/0" });
    assert_eq!(recent_of(&saved), ["a/0"]);
    for n in 1..7 {
        saved = with_recent(&saved, json!({ "modelId": format!("a/{n}") }));
    }
    saved = with_recent(&saved, json!({ "modelId": "a/4" }));
    assert_eq!(recent_of(&saved), ["a/4", "a/6", "a/5", "a/3", "a/2"]);
    assert_eq!(with_recent(&saved, json!({ "modeId": "plan" })), json!({ "modeId": "plan" }));
}
