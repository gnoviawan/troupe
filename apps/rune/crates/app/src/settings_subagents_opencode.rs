//! The Sub-agents page's part for OpenCode (`model::settings::subagents_opencode`).

use model::settings::subagents::{self as rules, Object};
use model::settings::subagents_opencode as opencode;
use rune::{El, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::type_::TEXT_XS_RELAXED;

use crate::State;

fn agent(p: &Object) -> &str {
    p.get("agentId").and_then(Value::as_str).unwrap_or_default()
}

impl State {
    fn subagent_is_opencode(&self, agent: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.opencode_live(agent)
            || acp.opencode_config(agent)
            || self.session.composer.agents.iter().any(|a| a.id == agent && model::acp::opencode::is_config(agent, a.raw.as_object()))
    }

    /// Whether the profile runs without asking for approval.
    pub(crate) fn subagent_skips(&self, p: &Object) -> bool {
        opencode::skips(&rules::stored(p), self.subagent_is_opencode(agent(p)))
    }

    /// The modes the profile's row shows.
    pub(crate) fn subagent_shown_modes(&self, p: &Object, known: Option<Value>, cwd: &str) -> Option<Value> {
        if !self.subagent_is_opencode(agent(p)) {
            return rules::with_saved_mode(known.as_ref(), p.get("mode").and_then(Value::as_str));
        }
        let known = known.or_else(|| opencode::modes_of(&self.known_options(agent(p), cwd).0));
        opencode::shown(p, known.as_ref())
    }

    pub(crate) fn subagent_pick_mode(&mut self, id: &str, mode: String) {
        let change = match self.subagents_profile(id) {
            Some(p) if self.subagent_is_opencode(agent(&p)) => opencode::pick(&p, &mode),
            _ => vec![("mode", Value::String(mode))],
        };
        self.subagents_edit(id, &change);
    }
}

/// The warning under the approvals of a profile whose chosen mode does not ask.
pub(crate) fn warning(s: &State, t: &Tokens, p: &Object) -> Option<El> {
    (opencode::unasked(p) && s.subagent_is_opencode(agent(p))).then(|| {
        row()
            .key("mode-warning")
            .gap(6.0)
            .items_start()
            .child(rune::icon(super::glyph("AlertTriangle"), 14.0).color(t.colors.warning).a11y_hidden())
            .child(text(opencode::WARNING).font(TEXT_XS_RELAXED).color(t.colors.warning).wrap().grow(1.0).min_w(0.0))
    })
}
