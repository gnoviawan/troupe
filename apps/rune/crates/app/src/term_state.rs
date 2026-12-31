//! What an attach says about its terminal: the branch, the folder and the end that changed while
//! the link was away.

use client::terminal::Output;
use troupe_protocol::terminal::{TerminalStateSnapshot, WebTerminalEventPayload};

use crate::State;

impl State {
    /// The state of terminal `id` as its attach reported it, told as the events that a link which
    /// was up would have brought (React's `dispatchSnapshot`). A missing branch is news, a missing
    /// folder or exit code isn't.
    pub(crate) fn terminal_state(&mut self, id: &str, state: TerminalStateSnapshot) {
        let live = self.session.terms.sessions.get(id).is_some_and(|s| s.status == model::terminal::Status::Live);
        let terminal_id = id.to_owned();
        let mut events = vec![WebTerminalEventPayload::GitBranchChanged { terminal_id: terminal_id.clone(), branch: state.git_branch }];
        if let Some(cwd) = state.cwd {
            events.push(WebTerminalEventPayload::CwdChanged { terminal_id: terminal_id.clone(), cwd });
        }
        if let Some(exit_code) = state.exit_code {
            events.push(WebTerminalEventPayload::ExitCodeChanged { terminal_id: terminal_id.clone(), exit_code });
        }
        // Once: a later attach says so again.
        if state.exited && live {
            events.push(WebTerminalEventPayload::Exit { terminal_id, exit_code: state.exit_code, signal: None });
        }
        for event in events {
            self.terminal_output(Output::Event(event));
        }
    }
}
