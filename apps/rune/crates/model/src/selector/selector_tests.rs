use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::*;

fn stored(id: &str, name: &str) -> StoredConfig {
    StoredConfig {
        id: id.to_owned(),
        config_id: Some(id.to_owned()),
        name: name.to_owned(),
        template_id: id.strip_prefix(REGISTRY_PREFIX).map(str::to_owned),
        command: "agent".to_owned(),
        args: Vec::new(),
        env: BTreeMap::new(),
        allow_terminal: false,
        icon: None,
        raw: serde_json::Value::Null,
    }
}

fn entry(id: &str, name: &str, status: AgentStatus, cfg: Option<StoredConfig>) -> SupportedEntry {
    SupportedEntry {
        id: id.to_owned(),
        config_id: registry_config_id(id),
        agent_name: name.to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        config: cfg,
        status,
        installable: status == AgentStatus::InstallRequired,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: None,
    }
}

#[test]
fn favorites_store_lww_and_rollback() {
    let mut store = FavoritesStore::new(Vec::new());
    let key = favorite_key("acp-registry:claude-acp", "opus", None);
    let w1 = store
        .begin_set(key.clone(), true, "2026-01-01T00:00:00.000Z")
        .expect("first star");
    assert!(store.contains(&key));
    // Idempotent second star does nothing.
    assert!(
        store
            .begin_set(key.clone(), true, "2026-01-02T00:00:00.000Z")
            .is_none()
    );
    // Rollback restores absent state.
    store.rollback(&w1);
    assert!(!store.contains(&key));

    // Newer write wins over rollback of older write.
    let w2 = store
        .begin_set(key.clone(), true, "2026-01-03T00:00:00.000Z")
        .expect("re-star");
    let w3 = store
        .begin_set(key.clone(), false, "2026-01-04T00:00:00.000Z")
        .expect("unstar");
    store.rollback(&w2);
    assert!(!store.contains(&key), "older rollback must not undo newer write");
    store.confirm(&w3);
    assert!(!store.contains(&key));
}

#[test]
fn favorites_store_reload_keeps_in_flight() {
    let existing = FavoriteModel {
        config_id: "a".into(),
        model_id: "m1".into(),
        options: None,
        added_at: "2026-01-01T00:00:00Z".into(),
    };
    let mut store = FavoritesStore::new(vec![existing.clone()]);
    let k2 = favorite_key("a", "m2", None);
    let _w = store
        .begin_set(k2.clone(), true, "2026-01-02T00:00:00Z")
        .expect("add m2");
    let external = FavoriteModel {
        config_id: "b".into(),
        model_id: "m3".into(),
        options: None,
        added_at: "2026-01-01T12:00:00Z".into(),
    };
    store.reload(vec![existing, external.clone()]);
    let ids: Vec<&str> = store.list().iter().map(|f| f.model_id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m3", "m2"]);
}

#[test]
fn panel_escape_hierarchy() {
    let mut ui = PanelUiState::default();
    ui.set_query("opus".into());
    ui.open_setup("acp-registry:codex-acp".into());
    ui.open_flyout = Some("edit".into());
    assert_eq!(ui.on_escape(), EscapeOutcome::ClosedFlyout);
    assert_eq!(ui.on_escape(), EscapeOutcome::LeftSetup);
    ui.confirm = Some((
        "acp-registry:codex-acp".into(),
        SwitchModelPick {
            model_id: "gpt-5".into(),
            model_config_id: None,
            values: None,
        },
    ));
    assert_eq!(ui.on_escape(), EscapeOutcome::ClearedConfirm);
    ui.query = "sonnet".into();
    assert_eq!(ui.on_escape(), EscapeOutcome::ClearedQuery);
    assert_eq!(ui.on_escape(), EscapeOutcome::ClosePanel);
}

#[test]
fn stable_tabs_split_ready_setup_install() {
    let c_claude = stored("acp-registry:claude-acp", "Claude Code");
    let c_codex = stored("acp-registry:codex-acp", "Codex");
    let configs = vec![c_claude.clone(), c_codex.clone()];
    let entries = vec![
        entry("codex-acp", "Codex", AgentStatus::Ready, Some(c_codex)),
        entry("claude-acp", "Claude Code", AgentStatus::Ready, Some(c_claude)),
        entry(
            "gemini",
            "Gemini CLI",
            AgentStatus::Ready,
            Some(stored("acp-registry:gemini", "Gemini CLI")),
        ),
        entry("cursor", "Cursor", AgentStatus::InstallRequired, None),
    ];
    let src = AgentTabSource {
        current_config_id: Some("acp-registry:codex-acp"),
        armed_config_id: None,
        view_config_id: None,
        entries: &entries,
        agent_configs: &configs,
    };
    let split = stable_agent_tabs(&src, 4);
    let vis: Vec<&str> = split.visible.iter().map(|t| t.name.as_str()).collect();
    let over: Vec<&str> = split.overflow.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(vis, vec!["Claude Code", "Codex"]);
    assert_eq!(over, vec!["Gemini CLI", "Cursor"]);
}

#[test]
fn project_panel_search_and_more() {
    let c_claude = stored("acp-registry:claude-acp", "Claude Code");
    let c_codex = stored("acp-registry:codex-acp", "Codex");
    let configs = vec![c_claude.clone(), c_codex.clone()];
    let entries = vec![
        entry("claude-acp", "Claude Code", AgentStatus::Ready, Some(c_claude)),
        entry("codex-acp", "Codex", AgentStatus::Ready, Some(c_codex)),
        entry("cursor", "Cursor", AgentStatus::InstallRequired, None),
    ];
    let model_opt = json!({
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": "opus",
        "options": [
            { "value": "opus", "name": "Claude Opus", "description": "Deep reasoning" },
            { "value": "sonnet", "name": "Claude Sonnet", "description": "Balanced" }
        ]
    });
    let mut ui = PanelUiState::default();
    ui.set_query("gpt".into());
    let live_values = BTreeMap::new();
    let updates = BTreeSet::new();
    let codex_cat = ModelCatalog {
        id: "model".into(),
        source: CatalogSource::Config,
        options: vec![CatalogModel {
            value: "gpt-5".into(),
            name: "GPT-5".into(),
            description: None,
        }],
        current_value: Some("gpt-5".into()),
    };
    let proj = project_panel(&PanelInputs {
        ui: &ui,
        is_draft: false,
        current_config_id: Some("acp-registry:claude-acp"),
        armed_config_id: None,
        blocked: false,
        installing_config_id: None,
        entries: &entries,
        agent_configs: &configs,
        model_option: Some(&model_opt),
        model_value: Some("opus"),
        live_catalog: None,
        live_values: &live_values,
        effective_options: &[],
        model_status: None,
        other_catalog: None,
        other_error: None,
        favorites: &[],
        stable_tab_capacity: Some(8),
        reserve_more_tab: false,
        update_agent_ids: &updates,
        known_catalog: &|id| (id == "acp-registry:codex-acp").then(|| codex_cat.clone()),
        cached_options_of: &|_| Vec::new(),
    });
    assert_eq!(search_announcement(&proj, 0).as_deref(), Some("Enter picks GPT-5 · Codex"), "the highlighted hit names its agent");
    assert_eq!(search_announcement(&proj, 1), None, "past the last result there is nothing to pick");
    match proj.view {
        PanelView::Search { own, others, agents, count } => {
            assert!(own.is_empty());
            assert_eq!(others.len(), 1);
            assert_eq!(others[0].model.value, "gpt-5");
            assert!(agents.is_empty());
            assert_eq!(count, 1);
        }
        other => panic!("expected Search view, got {other:?}"),
    }

    ui.set_query(String::new());
    ui.show_more();
    let proj_more = project_panel(&PanelInputs {
        ui: &ui,
        is_draft: false,
        current_config_id: Some("acp-registry:claude-acp"),
        armed_config_id: None,
        blocked: false,
        installing_config_id: None,
        entries: &entries,
        agent_configs: &configs,
        model_option: Some(&model_opt),
        model_value: Some("opus"),
        live_catalog: None,
        live_values: &live_values,
        effective_options: &[],
        model_status: None,
        other_catalog: None,
        other_error: None,
        favorites: &[],
        stable_tab_capacity: Some(8),
        reserve_more_tab: false,
        update_agent_ids: &updates,
        known_catalog: &|_| None,
        cached_options_of: &|_| Vec::new(),
    });
    assert_eq!(search_announcement(&proj_more, 0), None, "only a search announces");
    match proj_more.view {
        PanelView::More { groups } => {
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].group, AgentGroup::Install);
            assert_eq!(groups[0].tabs[0].name, "Cursor");
        }
        other => panic!("expected More view, got {other:?}"),
    }
}


#[test]
fn the_other_agent_hint_names_a_viewed_non_effective_agent_never_the_effective_one() {
    let c_claude = stored("acp-registry:claude-acp", "Claude Agent");
    let c_codex = stored("acp-registry:codex-acp", "Codex");
    let configs = vec![c_claude.clone(), c_codex.clone()];
    let entries = vec![
        entry("claude-acp", "Claude Agent", AgentStatus::Ready, Some(c_claude)),
        entry("codex-acp", "Codex", AgentStatus::Ready, Some(c_codex)),
    ];
    let codex_model = json!({
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": "gpt-5",
        "options": [{ "value": "gpt-5", "name": "GPT-5" }]
    });
    let claude_catalog = ModelCatalog {
        id: "model".into(),
        source: CatalogSource::Config,
        options: vec![CatalogModel { value: "sonnet".into(), name: "Claude Sonnet".into(), description: None }],
        current_value: Some("sonnet".into()),
    };
    let live_values = BTreeMap::new();
    let updates = BTreeSet::new();
    let project = |ui: &PanelUiState, other_catalog: Option<ModelCatalog>| {
        project_panel(&PanelInputs {
            ui,
            is_draft: false,
            current_config_id: Some("acp-registry:codex-acp"),
            armed_config_id: None,
            blocked: false,
            installing_config_id: None,
            entries: &entries,
            agent_configs: &configs,
            model_option: Some(&codex_model),
            model_value: Some("gpt-5"),
            live_catalog: None,
            live_values: &live_values,
            effective_options: &[],
            model_status: None,
            other_catalog,
            other_error: None,
            favorites: &[],
            stable_tab_capacity: Some(8),
            reserve_more_tab: false,
            update_agent_ids: &updates,
            known_catalog: &|_| None,
            cached_options_of: &|_| Vec::new(),
        })
    };

    // Codex is the composer's effective agent and the panel opens on it: even a stale other-agent
    // catalog must not put a footer hint naming another agent under Codex's own models.
    let ui = PanelUiState::default();
    let own = project(&ui, Some(claude_catalog.clone()));
    assert_eq!(own.effective_id.as_deref(), Some("acp-registry:codex-acp"));
    assert_eq!(own.view_id.as_deref(), Some("acp-registry:codex-acp"));
    assert!(own.own_footer);
    assert!(own.other_hint_tab.is_none());

    // Clicking Claude Agent's tab is the case the hint exists for: it names the agent whose
    // models are on screen, because picking one arms that agent before its options can be set.
    let mut ui = PanelUiState::default();
    let claude_tab = own
        .all_tabs
        .iter()
        .find(|t| t.config_id == "acp-registry:claude-acp")
        .expect("Claude tab")
        .clone();
    ui.open_agent_view(&claude_tab, Some("acp-registry:codex-acp"));
    let other = project(&ui, Some(claude_catalog));
    assert!(!other.own_footer);
    assert_eq!(other.other_hint_tab.map(|t| t.name), Some("Claude Agent".to_owned()));
}

#[test]
fn base_sort_key_matches_locale_compare_base() {
    // Input order and expected order measured with bun:
    // `[...names].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }))`.
    let names = [
        "Zed", "Øresund", "oak", "Ozone", "Æther", "adder", "afar", "Straße", "strasse",
        "strbt", "Łódź", "lodz", "Lp", "dad", "Đuro", "Due", "Ðx", "Þor", "zz", "a-b", "a b",
        "a1", "a:b", "a_b", "ab", "Claude Code", "Claude-Code", "Claude2", "Ilk", "ıla", "iz",
        "Éclair", "eagle", "Çava", "cello",
    ];
    let mut sorted: Vec<&str> = names.to_vec();
    sorted.sort_by_key(|n| tabs::base_sort_key(n));
    assert_eq!(
        sorted,
        [
            "a b", "a_b", "a-b", "a:b", "a1", "ab", "adder", "Æther", "afar", "Çava", "cello",
            "Claude Code", "Claude-Code", "Claude2", "dad", "Due", "Đuro", "Ðx", "eagle",
            "Éclair", "Ilk", "iz", "ıla", "Łódź", "lodz", "Lp", "oak", "Øresund", "Ozone",
            "Straße", "strasse", "strbt", "Zed", "zz", "Þor",
        ]
    );
    assert_eq!(tabs::base_sort_key("Éclair"), tabs::base_sort_key("eclair"));
    // Canonically equivalent names compare equal, so a stable sort keeps their order.
    assert_eq!(tabs::base_sort_key("E\u{301}clair"), tabs::base_sort_key("Éclair"));
    let mut pair = vec!["E\u{301}clair", "Éclair"];
    pair.sort_by_key(|n| tabs::base_sort_key(n));
    assert_eq!(pair, ["E\u{301}clair", "Éclair"]);
    assert_eq!(tabs::base_sort_key("Straße"), tabs::base_sort_key("STRASSE"));
}

#[test]
fn failed_catalog_read_leaves_entry_unset_for_retry() {
    let mut store = PersistedCatalogs::default();
    assert!(store.request_read("acp-registry:claude-acp"));
    assert!(!store.request_read("acp-registry:claude-acp"), "one read in flight");
    store.on_read_failed("acp-registry:claude-acp");
    assert!(!store.is_read("acp-registry:claude-acp"));
    assert!(store.request_read("acp-registry:claude-acp"), "next load retries");
    store.on_read("acp-registry:claude-acp", None);
    assert!(store.is_read("acp-registry:claude-acp"));
    assert!(!store.request_read("acp-registry:claude-acp"), "a resolved empty read sticks");
}
