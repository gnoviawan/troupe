//! Layout tests for the desktop selector panel.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::selector::{
    AgentTab, CatalogModel, CatalogSource, ModelCatalog, PanelProjection, PanelView, TabSplit,
};
use rune::{Cx, El, Env, Runtime, TextEdit, col};

use super::panel::selector_panel;
use super::{SelectorHooks, SelectorSpec};

struct PanelState {
    search: TextEdit,
    api_key: TextEdit,
    gateway_url: TextEdit,
    gateway_key: TextEdit,
    factory_key: TextEdit,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            search: TextEdit::new(""),
            api_key: TextEdit::new(""),
            gateway_url: TextEdit::new(""),
            gateway_key: TextEdit::new(""),
            factory_key: TextEdit::new(""),
        }
    }
}

fn hooks() -> SelectorHooks<PanelState> {
    SelectorHooks {
        act: Rc::new(|_, _, _| {}),
        search_edit: Rc::new(|s: &mut PanelState| &mut s.search)
            as Rc<dyn for<'a> Fn(&'a mut PanelState) -> &'a mut TextEdit>,
        api_key_edit: Rc::new(|s: &mut PanelState| &mut s.api_key)
            as Rc<dyn for<'a> Fn(&'a mut PanelState) -> &'a mut TextEdit>,
        gateway_url_edit: Rc::new(|s: &mut PanelState| &mut s.gateway_url)
            as Rc<dyn for<'a> Fn(&'a mut PanelState) -> &'a mut TextEdit>,
        gateway_key_edit: Rc::new(|s: &mut PanelState| &mut s.gateway_key)
            as Rc<dyn for<'a> Fn(&'a mut PanelState) -> &'a mut TextEdit>,
        factory_key_edit: Rc::new(|s: &mut PanelState| &mut s.factory_key)
            as Rc<dyn for<'a> Fn(&'a mut PanelState) -> &'a mut TextEdit>,
    }
}

fn tab(config_id: &str, name: &str) -> AgentTab {
    AgentTab {
        config_id: config_id.to_owned(),
        name: name.to_owned(),
        config: None,
        entry: None,
    }
}

fn catalog(config_id: &str) -> ModelCatalog {
    ModelCatalog {
        id: "model".to_owned(),
        source: CatalogSource::Config,
        options: vec![CatalogModel {
            value: "m1".to_owned(),
            name: format!("{config_id} model"),
            description: None,
        }],
        current_value: Some("m1".to_owned()),
    }
}

fn view(s: &PanelState, _cx: &mut Cx<PanelState>) -> El {
    let t = theme::tokens("termul", true);
    let codex = tab("acp-registry:codex-acp", "Codex");
    let claude = tab("acp-registry:claude-acp", "Claude Agent");
    let projection = PanelProjection {
        searching: false,
        showing_more: false,
        effective_id: Some(codex.config_id.clone()),
        view_id: Some(claude.config_id.clone()),
        view_tab: Some(claude.clone()),
        tabs: TabSplit { visible: vec![codex.clone(), claude.clone()], overflow: Vec::new() },
        all_tabs: vec![codex, claude.clone()],
        view_in_overflow: false,
        view: PanelView::Other { catalog: catalog("acp-registry:claude-acp"), confirming: false },
        effective_catalog: None,
        own_footer: false,
        other_hint_tab: Some(claude),
    };
    let spec = SelectorSpec {
        key: "pick".to_owned(),
        open: true,
        disabled: false,
        touch: false,
        search_edit: &s.search,
        projection,
        model_value: None,
        effort_name: None,
        pill_label: "Codex".to_owned(),
        pill_aria: "Agent and model".to_owned(),
        armed: false,
        pending: false,
        edit_sections: Vec::new(),
        rest_sections: Vec::new(),
        context_summary: None,
        capabilities: None,
        pinned_name: String::new(),
        starred_ids: BTreeSet::new(),
        open_flyout: None,
        setup: None,
        other_sign_in: None,
        badges: BTreeMap::new(),
        not_set_up: BTreeSet::new(),
        update_agent_ids: BTreeSet::new(),
        highlight: 0,
        empty_chat: false,
        turn_busy: false,
        current_agent_name: "Codex".to_owned(),
        phone_sheet: false,
        agent_icons: None,
        chip_icon: None,
    };
    let mut layer = Vec::new();
    let panel = selector_panel(t, &spec, &hooks(), &mut layer);
    col().w_full().items_start().child(col().key("panel-shell").w(240.0).child(panel))
}

/// The other-agent hint is a sentence, not one unbreakable row: in the reporter's 240 pt panel
/// it wraps inside the panel instead of running through its right edge.
#[test]
fn the_other_agent_hint_wraps_inside_a_narrow_panel() {
    let mut rt = Runtime::new(PanelState::default(), view, (240.0, 420.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let shell = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("panel-shell") && !e.exiting)
        .expect("panel shell drawn")
        .rect;
    let hint_text = "Choose a model to set Thinking and Fast mode for Claude Agent.";
    let hint = elements
        .iter()
        .find(|e| e.text.as_deref() == Some(hint_text))
        .expect("the other-agent hint draws")
        .rect;
    assert_eq!(shell[2], 240.0, "the fixture keeps the panel narrow: {shell:?}");
    assert!(
        hint[3] > 20.0,
        "the hint wraps onto more than one line instead of keeping its natural width: {hint:?}"
    );
    assert!(
        hint[0] + hint[2] <= shell[0] + shell[2] + 0.5,
        "the hint stays inside the panel: hint {hint:?} shell {shell:?}"
    );
}
