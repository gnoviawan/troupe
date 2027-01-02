//! The goal of an OpenCode chat above its composer, and what its Compact button reads.

use model::acp::Event;
use model::acp::opencode_goal::{GoalControl, controllable};
use model::compact::{CompactRequest, CompactSignals};
use rune::El;
use theme::Tokens;
use ui::chat::goal::{Access, card};

use crate::State;

/// The goal card of `session_id`, when the chat has a goal.
pub(crate) fn goal_card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let goal = s.session.chat.acp.goal(session_id)?;
    Some(card(t, session_id, &goal, s.goal_access(session_id), phone, |s: &mut State, id, control| s.control_goal(&id, control)))
}

impl State {
    fn goal_access(&self, session_id: &str) -> Access {
        let acp = &self.session.chat.acp;
        if !self.writes_admitted() {
            return Access::Gated;
        }
        let live = acp.sessions.get(session_id).is_some_and(controllable) && acp.is_opencode(session_id);
        let ready = (live || self.resumable_stop(session_id))
            && acp.switch_target_session(session_id).is_none()
            && !acp.goal_control_pending(session_id);
        if ready { Access::Open } else { Access::Off }
    }

    fn control_goal(&mut self, session_id: &str, control: GoalControl) {
        let offered = self.session.chat.acp.goal(session_id).is_some_and(|goal| goal.controls().contains(&control));
        if !offered || self.goal_access(session_id) != Access::Open {
            log::warn!("[acp-opencode] goal {} is not available now", control.word());
            return;
        }
        log::info!("[acp-opencode] goal {} requested", control.word());
        // A stopped chat resumes first, as for the composer's own send.
        self.start_auto_resume(session_id);
        self.acp_step(Event::SendPrompt(session_id.to_owned(), control.command()));
    }

    /// Start a Compact request for `session`. False when one is pending.
    pub(crate) fn request_compact(request: &mut CompactRequest, acp: &model::acp::State, session: &str, now: f64, signals: CompactSignals) -> bool {
        let started = request.request(now, signals);
        if started {
            request.after(acp.compaction_outcome(session));
        }
        started
    }
}
