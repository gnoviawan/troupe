//! The open subagent's panel (`SubagentSurface`): which dispatch it shows, its place among the
//! chat's subagents, and the glyph and agent name the ui panel draws.

use rune::El;
use theme::Tokens;

use crate::State;

/// The open subagent's panel (`SubagentSurface`), docked beside the chat.
pub(crate) fn subagent_panel(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let open = s.chat.reader.subagent_panel(session_id)?;
    let dispatches = ui::chat::subagents::dispatches(&s.chat.acp, session_id);
    let at = |id: &str| dispatches.iter().position(|d| d.tool.get("toolCallId").and_then(serde_json::Value::as_str) == Some(id));
    // A nested subagent is no row of the transcript: it opened over its parent's panel and
    // takes the turn of the first panel in the stack.
    let (tool, parent, place) = match at(open) {
        Some(index) => (dispatches[index].tool, dispatches[index].parent, Some(index)),
        None => {
            let tools = s.chat.acp.tool_calls.get(session_id)?;
            let tool = tools.iter().find(|t| t.get("toolCallId").and_then(serde_json::Value::as_str) == Some(open))?;
            let root = s.chat.reader.subagent_stack(session_id).first().and_then(|id| at(id))?;
            (tool, dispatches[root].parent, None)
        }
    };
    let status = ui::chat::subagents::status(tool, parent);
    let stopping = status == ui::chat::subagents::Status::Running
        && ui::chat::subagents::subagent_id(tool).is_some_and(|id| s.chat.reader.is_stopping(&id));
    let agent = s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned()));
    let chat_agent = s.chat.acp.sessions.get(session_id).map_or("", |session| session.agent_id.as_str());
    let glyph = match ui::chat::subagents::glyph_of(tool, chat_agent) {
        ui::chat::subagents::Glyph::Agent { agent_id, config_id, name } => {
            crate::agent_icons::glyph(s, t, &crate::agent_icons::agent_ref_data(s, config_id.unwrap_or(agent_id), name), 16.0)
        }
        ui::chat::subagents::Glyph::Chat(agent_id) => crate::agent_icons::glyph(s, t, &crate::agent_icons::agent_ref_data(s, agent_id, None), 16.0),
        ui::chat::subagents::Glyph::Bot => ui::agent_icon::bot(t, 16.0),
    };
    let (prev, next) = siblings(s, session_id, open);
    let spec = ui::chat::subagent_panel::PanelSpec {
        session: session_id,
        tool,
        index: place.unwrap_or(0),
        total: if place.is_some() { dispatches.len() } else { 1 },
        prev,
        next,
        parent,
        stopping,
        agent_name: agent.as_deref().unwrap_or("The agent"),
        glyph,
        phone,
    };
    Some(ui::chat::subagent_panel::panel(t, s, spec, crate::chat_view::hooks(s, Some(session_id)), crate::chat_view::lenses()))
}

/// The dispatches before and after `open` among the chat's subagents (`SubagentSurface`'s
/// siblings); none for a nested subagent, which is no row of the transcript.
fn siblings(s: &State, session_id: &str, open: &str) -> (Option<String>, Option<String>) {
    let dispatches = ui::chat::subagents::dispatches(&s.chat.acp, session_id);
    let id_at = |n: usize| dispatches.get(n).and_then(|d| d.tool.get("toolCallId")?.as_str().map(str::to_owned));
    match dispatches.iter().position(|d| d.tool.get("toolCallId").and_then(serde_json::Value::as_str) == Some(open)) {
        Some(n) => (n.checked_sub(1).and_then(id_at), id_at(n + 1)),
        None => (None, None),
    }
}

impl State {
    /// Escape with no control focused closes the active chat's subagent panel (`SubagentSurface`
    /// registers as an overlay). Up and Down stay the transcript's when focus is outside the panel.
    pub(crate) fn subagent_key(&mut self, key: &rune::KeyEvent, focused: Option<&str>) -> bool {
        if focused.is_some() || key.mods != rune::Mods::default() || !matches!(key.key, rune::Key::Escape) {
            return false;
        }
        let Some(session_id) = crate::view::active_chat_session(self) else { return false };
        if self.chat.reader.subagent_panel(&session_id).is_none() {
            return false;
        }
        self.chat.reader.close_subagent(&session_id);
        true
    }
}
