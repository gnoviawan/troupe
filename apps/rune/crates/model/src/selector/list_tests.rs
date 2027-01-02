//! The open list's rows: families, headings, the highlight and the rail's steps.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::panel::{EscapeOutcome, ModelStatus, PanelInputs, PanelProjection, PanelUiState, RailStop, project_panel};
use super::super::{AgentStatus, CatalogSource, ModelCatalog, OptionChoice, StoredConfig, SupportedEntry, step_effort};
use super::super::options::ChoiceSection;
use super::*;

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";

fn stored(id: &str, name: &str) -> StoredConfig {
    StoredConfig {
        id: id.to_owned(),
        config_id: Some(id.to_owned()),
        name: name.to_owned(),
        template_id: id.strip_prefix("acp-registry:").map(str::to_owned),
        command: "agent".to_owned(),
        args: Vec::new(),
        env: BTreeMap::new(),
        allow_terminal: false,
        icon: None,
        raw: Value::Null,
    }
}

fn ready(id: &str, name: &str) -> SupportedEntry {
    SupportedEntry {
        id: id.trim_start_matches("acp-registry:").to_owned(),
        config_id: id.to_owned(),
        agent_name: name.to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        config: Some(stored(id, name)),
        status: AgentStatus::Ready,
        installable: false,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: None,
        external_version: None,
    }
}

fn model(name: &str) -> CatalogModel {
    CatalogModel { value: name.to_owned(), name: name.to_owned(), description: None }
}

/// The panel of a chat on Claude Code, which lists `own` and runs `value`, beside Codex.
fn panel(ui: &PanelUiState, own: &[CatalogModel], value: &str) -> PanelProjection {
    let configs = [stored(CLAUDE, "Claude Code"), stored(CODEX, "Codex")];
    let entries = [ready(CLAUDE, "Claude Code"), ready(CODEX, "Codex")];
    let option = json!({ "id": "model", "options": own });
    let codex = || ModelCatalog { id: "model".into(), source: CatalogSource::Config, options: vec![model("GPT-5"), model("GPT-5 Mini")], current_value: None };
    project_panel(&PanelInputs {
        ui,
        is_draft: false,
        current_config_id: Some(CLAUDE),
        armed_config_id: None,
        blocked: false,
        installing_config_id: None,
        entries: &entries,
        agent_configs: &configs,
        model_option: Some(&option),
        model_value: Some(value),
        live_catalog: None,
        live_values: &BTreeMap::new(),
        effective_options: &[],
        model_status: None,
        other_catalog: Some(codex()),
        other_error: None,
        favorites: &[],
        update_agent_ids: &BTreeSet::new(),
        known_catalog: &|id| (id == CODEX).then(codex),
        cached_options_of: &|_| Vec::new(),
        usual: None,
    })
}

fn labels(p: &PanelProjection) -> Vec<(Option<&str>, Option<bool>, usize)> {
    p.list.iter().map(|s| (s.label.as_deref(), s.open, s.rows.len())).collect()
}

fn row_name(row: Option<&ListRow>) -> Option<String> {
    match row? {
        ListRow::Model(m) => Some(m.name()),
        ListRow::Agent(tab) => Some(tab.name.clone()),
    }
}

/// One model of no family, two families and one with 40 models.
fn long_list() -> Vec<CatalogModel> {
    let mut out = vec![model("Auto")];
    for (family, count) in [("Claude", 5), ("GPT", 4), ("Fusion", 40)] {
        out.extend((1..=count).map(|n| model(&format!("{family} {n}"))));
    }
    out
}

#[test]
fn a_short_list_has_no_headings_and_a_long_one_has_a_heading_for_each_family() {
    let ui = PanelUiState::default();
    assert_eq!(labels(&panel(&ui, &[model("Opus"), model("Sonnet")], "Opus")), [(None, None, 2)]);
    let p = panel(&ui, &long_list(), "Auto");
    assert_eq!(labels(&p), [(None, None, 1), (Some("Claude"), Some(true), 5), (Some("GPT"), Some(true), 4), (Some("Fusion"), Some(false), 40)]);
    assert_eq!(p.rows().count(), 10, "a folded family has no rows to step to");
}

#[test]
fn a_family_folds_on_its_heading_and_no_pick_folds_or_opens_it() {
    let mut ui = PanelUiState::default();
    let fusion = |p: &PanelProjection| p.list.last().map(|s| (s.key.clone(), s.open)).expect("Fusion");
    let (key, open) = fusion(&panel(&ui, &long_list(), "Auto"));
    assert_eq!(open, Some(false));
    ui.fold_section(key.clone(), true);
    for active in ["Auto", "Fusion 7"] {
        assert_eq!(fusion(&panel(&ui, &long_list(), active)).1, Some(true), "{active}");
    }
    ui.fold_section(key, false);
    assert_eq!(fusion(&panel(&ui, &long_list(), "Fusion 7")).1, Some(false));

    let mut ui = PanelUiState::default();
    let before = panel(&ui, &long_list(), "Fusion 7");
    assert_eq!(fusion(&before).1, Some(true), "the family in use starts open");
    ui.hold_sections(&before);
    assert_eq!(fusion(&panel(&ui, &long_list(), "Auto")).1, Some(true), "and stays open after a pick elsewhere");
}

#[test]
fn a_model_is_found_on_its_agent() {
    let mut ui = PanelUiState::default();
    ui.set_query("5".to_owned());
    let p = panel(&ui, &[model("GPT-5"), model("Opus 5")], "Opus 5");
    assert_eq!((p.row_of(None, "Opus 5"), p.row_of(Some(CODEX), "GPT-5"), p.row_of(Some(CODEX), "Opus 5")), (Some(1), Some(2), None));
}

#[test]
fn a_long_list_of_one_family_stays_whole() {
    let own: Vec<CatalogModel> = (1..=30).map(|n| model(&format!("Claude {n}"))).collect();
    assert_eq!(labels(&panel(&PanelUiState::default(), &own, "Claude 1")), [(None, None, 30)]);
}

#[test]
fn the_arrows_start_from_the_model_in_use_and_wrap() {
    let mut ui = PanelUiState::default();
    let own = [model("Opus"), model("Sonnet"), model("Haiku")];
    let at = |ui: &PanelUiState| row_name(panel(ui, &own, "Sonnet").highlighted_row());
    assert_eq!(at(&ui), None, "nothing is highlighted before an arrow");
    for want in ["Haiku", "Opus", "Sonnet"] {
        let p = panel(&ui, &own, "Sonnet");
        ui.step_highlight(&p, true);
        assert_eq!(at(&ui).as_deref(), Some(want));
    }
    let p = panel(&ui, &own, "Sonnet");
    ui.step_highlight(&p, false);
    assert_eq!(at(&ui).as_deref(), Some("Opus"));
    ui.show(Some(CODEX.to_owned()));
    assert_eq!(ui.highlight, None, "another list starts over");
}

#[test]
fn a_search_groups_its_matches_by_agent_and_starts_on_the_first() {
    let mut ui = PanelUiState::default();
    ui.set_query("5".to_owned());
    let p = panel(&ui, &[model("Opus 5"), model("Haiku 4")], "Opus 5");
    assert_eq!(labels(&p), [(Some("Claude Code"), None, 1), (Some("Codex"), None, 2)]);
    assert_eq!(row_name(p.highlighted_row()).as_deref(), Some("Opus 5"));
    ui.set_query("codex".to_owned());
    let p = panel(&ui, &[model("Opus 5")], "Opus 5");
    assert_eq!(labels(&p), [(Some("Providers"), None, 1)]);
    assert_eq!(row_name(p.highlighted_row()).as_deref(), Some("Codex"));
}

#[test]
fn matches_of_an_agent_the_search_started_go_under_the_rows_already_there() {
    let all_tabs = panel(&PanelUiState::default(), &[], "").all_tabs;
    let codex = all_tabs.iter().find(|t| t.config_id == CODEX).cloned().expect("the Codex tab");
    let hit = |id: &str, name: &str| super::super::panel::ModelHit { config_id: id.to_owned(), model: model(name) };
    let keys = |others: Vec<super::super::panel::ModelHit>, late: &[&str]| {
        let view = PanelView::Search { own: vec![model("Opus")], count: others.len() + 2, others, agents: vec![codex.clone()] };
        let late: Vec<String> = late.iter().map(|id| (*id).to_owned()).collect();
        let inputs = ListInputs {
            effective_id: Some(CLAUDE),
            view_id: Some(CLAUDE),
            model_value: None,
            confirm_model: None,
            all_tabs: &all_tabs,
            folds: &BTreeMap::new(),
            late: &late,
            usual: None,
        };
        list_sections(&view, &inputs).into_iter().map(|s| s.key.trim_start_matches("search:").to_owned()).collect::<Vec<_>>()
    };
    let known = hit("c", "Known");
    assert_eq!(keys(vec![known.clone()], &[]), [CLAUDE, "c", "providers"]);
    // The rail has "a" and "b" before "c", but "b" answered first and "a" after it.
    let all = vec![hit("a", "Last"), hit("b", "Late"), hit("b", "Late 2"), known];
    assert_eq!(keys(all, &["b", "a"]), [CLAUDE, "c", "providers", "b", "a"]);
}

#[test]
fn the_highlight_stays_on_a_row_when_the_list_gets_shorter() {
    let ui = PanelUiState { highlight: Some(2), ..PanelUiState::default() };
    let at = |own: &[CatalogModel]| row_name(panel(&ui, own, "Opus").highlighted_row());
    assert_eq!(at(&[model("Opus"), model("Sonnet"), model("Haiku")]).as_deref(), Some("Haiku"));
    assert_eq!(at(&[model("Opus"), model("Sonnet")]).as_deref(), Some("Sonnet"));
    assert_eq!(at(&[]), None);
}

#[test]
fn a_search_names_the_agents_whose_models_were_never_listed() {
    let configs = [stored(CLAUDE, "Claude Code"), stored(CODEX, "Codex")];
    let entries = [ready(CLAUDE, "Claude Code"), ready(CODEX, "Codex")];
    let option = json!({ "id": "model", "options": [model("Opus")] });
    let codex = || ModelCatalog { id: "model".into(), source: CatalogSource::Config, options: vec![model("GPT-5")], current_value: None };
    let unsearched = |query: &str, codex_listed: bool, loading: bool| {
        let mut ui = PanelUiState::default();
        ui.set_query(query.to_owned());
        let status = ModelStatus { loading, error: None, stale: false, can_sign_in: false, sign_in_label: None, can_retry: false };
        let p = project_panel(&PanelInputs {
            ui: &ui,
            is_draft: false,
            current_config_id: Some(CLAUDE),
            armed_config_id: None,
            blocked: false,
            installing_config_id: None,
            entries: &entries,
            agent_configs: &configs,
            model_option: Some(&option).filter(|_| !loading),
            model_value: None,
            live_catalog: None,
            live_values: &BTreeMap::new(),
            effective_options: &[],
            model_status: Some(&status),
            other_catalog: None,
            other_error: None,
            favorites: &[],
            update_agent_ids: &BTreeSet::new(),
            known_catalog: &|id| (codex_listed && id == CODEX).then(codex),
            cached_options_of: &|_| Vec::new(),
            usual: None,
        });
        p.unsearched.into_iter().map(|t| t.name).collect::<Vec<_>>()
    };
    assert_eq!(unsearched("opus", false, false), ["Codex"]);
    assert!(unsearched("opus", true, false).is_empty());
    assert_eq!(unsearched("opus", true, true), ["Claude Code"], "its own list is on its way");
    assert!(unsearched("", false, false).is_empty(), "only a search");
}

#[test]
fn the_rail_steps_from_favorites_through_the_agents_and_stops_at_its_ends() {
    let own = [model("Opus")];
    let step = |ui: &PanelUiState, down: bool| panel(ui, &own, "Opus").rail_step(down);
    let agent = |id: &str| Some(RailStop::Agent(id.to_owned()));
    let mut ui = PanelUiState::default();
    assert_eq!((step(&ui, false), step(&ui, true)), (Some(RailStop::Favorites), agent(CODEX)));
    ui.show(Some(CODEX.to_owned()));
    assert_eq!((step(&ui, false), step(&ui, true)), (agent(CLAUDE), None));
    ui.show_favorites();
    assert_eq!((step(&ui, false), step(&ui, true)), (None, agent(CLAUDE)));
    ui.show_more();
    assert_eq!((step(&ui, false), step(&ui, true)), (agent(CODEX), Some(RailStop::Favorites)));
}

#[test]
fn a_pick_goes_to_the_agent_in_use_and_favorites_stay_open() {
    let mut ui = PanelUiState { view: Some(CODEX.to_owned()), ..PanelUiState::default() };
    ui.follow_pick();
    assert_eq!(ui.view, None);
    ui.show_favorites();
    ui.follow_pick();
    assert!(ui.view.is_some(), "for another pick");
}

#[test]
fn escape_closes_the_options_before_the_search() {
    let mut ui = PanelUiState { query: "opus".to_owned(), options_open: true, ..PanelUiState::default() };
    assert_eq!(ui.on_escape(), EscapeOutcome::LeftOptions);
    assert_eq!(ui.on_escape(), EscapeOutcome::ClearedQuery);
    assert_eq!(ui.on_escape(), EscapeOutcome::ClosePanel);
}

#[test]
fn an_effort_step_skips_a_refused_level_and_stops_at_the_ends() {
    let level = |name: &str, unavailable: bool| OptionChoice { value: name.to_owned(), name: name.to_owned(), description: None, unavailable };
    let effort = |value: Option<&str>| {
        [ChoiceSection::Radio {
            id: "thinking".into(),
            option_id: "effort".into(),
            label: "Thinking".into(),
            value: value.map(str::to_owned),
            choices: vec![level("low", false), level("medium", true), level("high", false)],
        }]
    };
    let step = |value: Option<&str>, more: bool| step_effort(&effort(value), more).map(|(id, c)| (id.to_owned(), c.value.clone()));
    let to = |value: &str| Some(("effort".to_owned(), value.to_owned()));
    assert_eq!(step(Some("low"), true), to("high"));
    assert_eq!(step(Some("high"), false), to("low"));
    assert_eq!((step(Some("high"), true), step(Some("low"), false)), (None, None));
    assert!(step_effort(&[], true).is_none());
}

/// [`panel`] where a pick may also be no model. `codex` is what is known of the other agent's models.
fn usual_panel(ui: &PanelUiState, usual: &super::Usual, own: Option<&[CatalogModel]>, codex: Option<ModelCatalog>) -> PanelProjection {
    let configs = [stored(CLAUDE, "Claude"), stored(CODEX, "ChatGPT")];
    let entries = [ready(CLAUDE, "Claude"), ready(CODEX, "ChatGPT")];
    let option = own.map(|own| json!({ "id": "model", "options": own }));
    project_panel(&PanelInputs {
        ui,
        is_draft: true,
        current_config_id: Some(CLAUDE),
        armed_config_id: None,
        blocked: false,
        installing_config_id: None,
        entries: &entries,
        agent_configs: &configs,
        model_option: option.as_ref(),
        model_value: None,
        live_catalog: None,
        live_values: &BTreeMap::new(),
        effective_options: &[],
        model_status: None,
        other_catalog: codex,
        other_error: None,
        favorites: &[],
        update_agent_ids: &BTreeSet::new(),
        known_catalog: &|_| None,
        cached_options_of: &|_| Vec::new(),
        usual: Some(usual),
    })
}

/// The rows by name, with a star at the one in use.
fn rows_of(p: &PanelProjection) -> Vec<String> {
    p.rows()
        .map(|row| match row {
            ListRow::Model(m) => format!("{}{}", m.name(), if m.active { "*" } else { "" }),
            ListRow::Agent(tab) => tab.name.clone(),
        })
        .collect()
}

#[test]
fn the_usual_model_is_the_first_row_of_every_agent() {
    let usual = super::Usual { name: "Its usual model".into(), picked: true, unlisted: None };
    let mut ui = PanelUiState::default();
    let own = [model("Opus"), model("Sonnet")];
    assert_eq!(rows_of(&usual_panel(&ui, &usual, Some(&own), None)), ["Its usual model*", "Opus", "Sonnet"]);
    let codex = ModelCatalog { id: "model".into(), source: CatalogSource::Config, options: vec![model("GPT-5")], current_value: None };
    ui.show(Some(CODEX.to_owned()));
    let p = usual_panel(&ui, &usual, Some(&own), Some(codex));
    assert_eq!(rows_of(&p), ["Its usual model", "GPT-5"], "nobody thinks with this one yet");
    let row = p.rows().next().expect("a row");
    assert!(matches!(row, ListRow::Model(m) if m.model.value.is_empty() && m.config_id.as_deref() == Some(CODEX)));
}

#[test]
fn the_usual_model_can_be_picked_where_the_others_are_not_known() {
    let words = "Codex didn't list any models.";
    let usual = super::Usual { name: "Its usual model".into(), picked: false, unlisted: Some(super::Unlisted { words: words.into(), can_retry: true }) };
    let mut ui = PanelUiState::default();
    let unlisted = PanelView::Unlisted(super::Unlisted { words: words.into(), can_retry: true });
    for view in [None, Some(CODEX.to_owned())] {
        ui.show(view);
        let p = usual_panel(&ui, &usual, None, None);
        assert_eq!((rows_of(&p), &p.view), (vec!["Its usual model".to_owned()], &unlisted));
    }
    ui.show(Some(CODEX.to_owned()));
    let reading = super::Usual { unlisted: None, ..usual };
    let p = usual_panel(&ui, &reading, None, None);
    assert!(matches!(p.view, PanelView::Loading { .. }));
    assert_eq!(rows_of(&p), ["Its usual model"], "nobody has to wait for the list");
    ui.set_query("usual".into());
    assert_eq!(rows_of(&usual_panel(&ui, &reading, None, None)), Vec::<String>::new());
}
