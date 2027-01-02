//! What the driver keeps for the session protocol of Claude Agent ACP: that
//! the agent is that adapter, and the slash commands each session offers.

use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::v1::schema::AvailableCommand;
use tokio::sync::Notify;

use super::drained::ClosingReservation;
use super::DriverState;

/// The protocol facts of one agent connection.
#[derive(Default)]
pub(crate) struct ClaudeProtocol {
    /// The agent is Claude Agent ACP.
    claude: bool,
    /// It said so itself in `initialize`, so it sends its commands after each
    /// setup.
    announces_commands: bool,
    /// The commands each session offers, by name, with their description.
    /// Kept apart from the dedupe list, which a reopen forgets.
    commands: HashMap<String, HashMap<String, String>>,
    /// Sessions that waited in vain for their commands.
    unannounced: std::collections::HashSet<String>,
    announced: Arc<Notify>,
}

impl ClaudeProtocol {
    pub(crate) fn set_agent(&mut self, claude: bool, announces_commands: bool) {
        self.claude = claude;
        self.announces_commands = claude && announces_commands;
    }

    pub(crate) fn is_claude(&self) -> bool {
        self.claude
    }

    pub(crate) fn note_commands(&mut self, session_id: &str, commands: &[AvailableCommand]) {
        if !self.claude {
            return;
        }
        let known = commands
            .iter()
            .map(|command| (command.name.clone(), command.description.clone()))
            .collect();
        self.commands.insert(session_id.to_string(), known);
        self.unannounced.remove(session_id);
        self.announced.notify_waiters();
    }

    /// The description of the command `name` the session offers.
    pub(crate) fn command(&self, session_id: &str, name: &str) -> Option<&str> {
        self.commands.get(session_id)?.get(name).map(String::as_str)
    }

    /// What to wait on while the session's commands are still to come.
    pub(crate) fn awaits_commands(&self, session_id: &str) -> Option<Arc<Notify>> {
        (self.announces_commands
            && !self.commands.contains_key(session_id)
            && !self.unannounced.contains(session_id))
        .then(|| Arc::clone(&self.announced))
    }

    pub(crate) fn stop_awaiting(&mut self, session_id: &str) {
        self.unannounced.insert(session_id.to_string());
    }

    pub(super) fn forget(&mut self, session_id: &str) {
        self.commands.remove(session_id);
        self.unannounced.remove(session_id);
    }
}

impl DriverState {
    pub(crate) fn claude(&mut self) -> &mut ClaudeProtocol {
        &mut self.claude
    }

    /// Hold a durable Claude session whose turn `number` ended because the
    /// agent lost it, so that no turn or reopen starts before it is released.
    /// `None` when there is nothing to release or someone else closes it.
    pub(crate) fn reserve_lost_session(
        state: &Arc<parking_lot::Mutex<Self>>,
        session_id: &str,
        number: u64,
    ) -> Option<ClosingReservation> {
        let mut driver = state.lock();
        let own_turn = driver
            .active_turns
            .get(session_id)
            .is_some_and(|turn| turn.number == number);
        let held = driver.session_roots.contains_key(session_id);
        if !(driver.claude.is_claude() || driver.opencode.on())
            || !own_turn
            || !held
            || driver.is_ephemeral(session_id)
            || driver.closing.contains_key(session_id)
        {
            return None;
        }
        Some(ClosingReservation::within(
            &mut driver,
            Arc::clone(state),
            session_id.to_string(),
        ))
    }
}
