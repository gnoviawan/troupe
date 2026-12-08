//! The open subagent's panel (`SubagentSurface`): which dispatch it shows, its place among the
//! chat's subagents, and the glyph and agent name the ui panel draws.

use rune::El;
use theme::Tokens;

use crate::State;

/// The back-stack key of the phone's subagent panel (`useOverlayRegistration`): system Back
/// and the browser's back button close it as they close any sheet.
pub(crate) const SUBAGENT_SHEET: &str = "subagent-panel";

/// The open subagent's panel (`SubagentSurface`), docked beside the chat.
pub(crate) fn subagent_panel(
    s: &State,
    t: &'static Tokens,
    session_id: &str,
    phone: bool,
) -> Option<El> {
    let open = s.chat.reader.subagent_panel(session_id)?;
    let dispatches = ui::chat::subagents::dispatches(&s.chat.acp, session_id);
    let at = |id: &str| {
        dispatches
            .iter()
            .position(|d| d.tool.get("toolCallId").and_then(serde_json::Value::as_str) == Some(id))
    };
    let tools = s
        .chat
        .acp
        .tool_calls
        .get(session_id)
        .map_or(&[][..], Vec::as_slice);
    let find = |id: &str| {
        tools
            .iter()
            .find(|t| t.get("toolCallId").and_then(serde_json::Value::as_str) == Some(id))
    };
    // A nested subagent is no row of the transcript (it opened over its parent's panel, or from
    // the status pill): it takes the turn of the transcript dispatch it runs under, else of the
    // panel it opened over, else (its ancestors trimmed away) the turn the status pill gives it.
    let (tool, parent) = match at(open) {
        Some(index) => (dispatches[index].tool, dispatches[index].parent),
        None => {
            let tool = find(open)?;
            let mut up = tool
                .get("parentToolCallId")
                .and_then(serde_json::Value::as_str);
            let mut root = None;
            for _ in 0..tools.len() {
                let Some(id) = up else { break };
                if let Some(n) = at(id) {
                    root = Some(n);
                    break;
                }
                up = find(id)
                    .and_then(|t| t.get("parentToolCallId"))
                    .and_then(serde_json::Value::as_str);
            }
            let root = root.or_else(|| {
                s.chat
                    .reader
                    .subagent_stack(session_id)
                    .first()
                    .and_then(|id| at(id))
            });
            let parent = match root {
                Some(root) => dispatches[root].parent,
                None => ui::chat::subagents_pill::parent_turn_of(&s.chat.acp, session_id, tool),
            };
            (tool, parent)
        }
    };
    let status = ui::chat::subagents::status(tool, parent);
    let stopping = status == ui::chat::subagents::Status::Running
        && ui::chat::subagents::subagent_id(tool).is_some_and(|id| s.chat.reader.is_stopping(&id));
    let agent = s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned()));
    let chat_agent = s
        .chat
        .acp
        .sessions
        .get(session_id)
        .map_or("", |session| session.agent_id.as_str());
    let glyph = match ui::chat::subagents::glyph_of(tool, chat_agent) {
        ui::chat::subagents::Glyph::Agent {
            agent_id,
            config_id,
            name,
        } => crate::agent_icons::glyph(
            s,
            t,
            &crate::agent_icons::agent_ref_data(s, config_id.unwrap_or(agent_id), name),
            16.0,
        ),
        ui::chat::subagents::Glyph::Chat(agent_id) => crate::agent_icons::glyph(
            s,
            t,
            &crate::agent_icons::agent_ref_data(s, agent_id, None),
            16.0,
        ),
        ui::chat::subagents::Glyph::Bot => ui::agent_icon::bot(t, 16.0),
    };
    // Previous and Next walk only siblings the chat still holds: trimming can drop an old one.
    let siblings: Vec<String> = s
        .chat
        .reader
        .subagent_siblings(session_id)
        .iter()
        .filter(|id| find(id).is_some())
        .cloned()
        .collect();
    let (index, total, prev, next) = place(&siblings, open);
    let spec = ui::chat::subagent_panel::PanelSpec {
        session: session_id,
        tool,
        index,
        total,
        prev,
        next,
        parent,
        stopping,
        agent_name: agent.as_deref().unwrap_or("The agent"),
        glyph,
        phone,
    };
    // A run with its own checkout resolves its links there (`useRecordFilePathContext`).
    let workspace = subagent_workspace(tool);
    Some(ui::chat::subagent_panel::panel(
        t,
        s,
        spec,
        crate::chat_view::hooks_in(s, Some(session_id), workspace),
        crate::chat_view::lenses(),
    ))
}

/// The folder a subagent ran in, when its record names one (`record.workspace.path`).
pub(crate) fn subagent_workspace(tool: &model::acp::types::Object) -> Option<&str> {
    tool.get("subagent")
        .and_then(|r| r.get("workspace"))
        .and_then(|w| w.get("path"))
        .and_then(serde_json::Value::as_str)
        .filter(|p| !p.trim().is_empty())
}

/// `open`'s place in the list its row sat in (`SubagentSurface`'s `siblings`): its index, the
/// list's length (at least 1), and the ids before and after it, which Previous and Next open.
pub(crate) fn place(
    siblings: &[String],
    open: &str,
) -> (usize, usize, Option<String>, Option<String>) {
    let at = siblings.iter().position(|id| id == open);
    let neighbour = |n: Option<usize>| n.and_then(|n| siblings.get(n)).cloned();
    (
        at.unwrap_or(0),
        siblings.len().max(1),
        neighbour(at.and_then(|n| n.checked_sub(1))),
        neighbour(at.map(|n| n + 1)),
    )
}

impl State {
    /// Escape with no control focused closes the active chat's subagent panel (`SubagentSurface`
    /// registers as an overlay). Up and Down stay the transcript's when focus is outside the panel.
    pub(crate) fn subagent_key(&mut self, key: &rune::KeyEvent, focused: Option<&str>) -> bool {
        if focused.is_some()
            || key.mods != rune::Mods::default()
            || !matches!(key.key, rune::Key::Escape)
        {
            return false;
        }
        let Some(session_id) = self.chat_on_screen() else {
            return false;
        };
        if self.chat.reader.subagent_panel(&session_id).is_none() {
            return false;
        }
        self.chat.reader.close_subagent(&session_id);
        true
    }

    /// The chat on screen: a shown quick chat covers the workspace, and any other quick view
    /// hides it, so the workspace's tab only counts while the workspace shows.
    fn chat_on_screen(&self) -> Option<String> {
        match &self.new_chat.quick {
            Some(crate::new_chat::QuickView::Chat(session_id)) => Some(session_id.clone()),
            Some(_) => None,
            None => crate::view::active_chat_session(self),
        }
    }

    /// Keeps the phone panel on the back stack while it shows; the docked desktop panel never
    /// joins it.
    pub(crate) fn sync_subagent_sheet(&mut self) {
        let shown = self.chat.motion.phone()
            && self
                .chat_on_screen()
                .is_some_and(|id| self.chat.reader.subagent_panel(&id).is_some());
        match (shown, self.overlays.is_open(SUBAGENT_SHEET)) {
            (true, false) => self.overlays.open(SUBAGENT_SHEET),
            (false, true) => {
                self.overlays.close(SUBAGENT_SHEET);
            }
            _ => {}
        }
    }

    /// Back closed the phone panel's sheet: the panel closes (`close_subagent`).
    pub(crate) fn close_subagent_sheet(&mut self) {
        if let Some(session_id) = self.chat_on_screen() {
            log::info!("[subagents] Back closed the subagent panel");
            self.chat.reader.close_subagent(&session_id);
        }
    }
}
