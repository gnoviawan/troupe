//! A new chat's first prompt, held until the launcher's model and option picks are applied
//! (`AgentLauncher` awaits `applyPendingLauncherOptions` before it sends), and its dispatch.

use model::acp::Event;
use model::acp::prompt::SendOptions;
use ui::composer::Send;

use crate::State;

/// Request ids the launch holds take, apart from any other caller's.
const LAUNCH_HOLD_BASE: u64 = 0x4C41_0000_0000;
/// How long a first prompt waits on the launcher's picks before it goes anyway.
const LAUNCH_HOLD_TIMEOUT_S: f64 = 30.0;

/// A new chat's first prompt, held until the launcher's model and option picks are applied
/// (`AgentLauncher` awaits `applyPendingLauncherOptions` before it sends).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LaunchHold {
    pub session_id: String,
    /// The send, once the launch reached it.
    pub send: Option<Send>,
    pub since: f64,
    /// The launcher's picks, while the agent's saved picks are still being read.
    pub awaiting: Option<crate::launcher_saved_picks::AwaitingSaved>,
}

impl State {
    /// Holds a new chat's first prompt while its picks are applied; returns the hold's request.
    pub(crate) fn hold_launch(&mut self, session_id: &str) -> u64 {
        let ui = &mut self.session.composer;
        ui.launch_hold_seq += 1;
        let request = LAUNCH_HOLD_BASE + ui.launch_hold_seq;
        ui.launch_holds.insert(request, LaunchHold { session_id: session_id.to_owned(), send: None, since: self.now, awaiting: None });
        request
    }

    /// Sends the first prompt, or holds it while the launcher's picks are still applied.
    pub(crate) fn send_launch(&mut self, session_id: String, send: Send) {
        if let Some(hold) = self.session.composer.launch_holds.values_mut().find(|h| h.session_id == session_id && h.send.is_none()) {
            log::info!("[launch] the first prompt waits for the launcher's picks");
            hold.send = Some(send);
            // What the user sends meanwhile waits behind it.
            return self.acp_step(Event::HoldForLaunch(session_id));
        }
        self.dispatch_launch(session_id, send);
    }

    /// The launcher's picks for a new chat were applied (`actionResolved`): its held prompt goes.
    pub(crate) fn launch_hold_released(&mut self, request: u64) {
        let Some(hold) = self.session.composer.launch_holds.remove(&request) else { return };
        if let Some(send) = hold.send {
            self.dispatch_launch(hold.session_id, send);
        }
    }

    /// A held prompt whose picks never settle goes anyway. Returns when to look again.
    pub(crate) fn launch_holds_tick(&mut self, now: f64) -> Option<f64> {
        let late: Vec<u64> =
            self.session.composer.launch_holds.iter().filter(|(_, h)| now - h.since >= LAUNCH_HOLD_TIMEOUT_S).map(|(r, _)| *r).collect();
        for request in late {
            log::warn!("[launch] the launcher's picks did not settle in time");
            self.launch_hold_timed_out(request, now);
        }
        self.session.composer.launch_holds.values().map(|h| h.since + LAUNCH_HOLD_TIMEOUT_S).reduce(f64::min)
    }

    /// A hold that timed out while its agent's saved picks were still being read: the launcher's
    /// own picks are applied over no saved record, so a read that never lands does not drop them
    /// (its first prompt then goes). The hold's clock restarts so the sets can settle; if they
    /// never do, its prompt goes at the next timeout. With nothing held, the prompt goes at once.
    fn launch_hold_timed_out(&mut self, request: u64, now: f64) {
        let Some(awaiting) = self.session.composer.launch_holds.get_mut(&request).and_then(|h| h.awaiting.take()) else {
            // The prompt goes now: a model set after it would change the chat that runs.
            self.acp_step(Event::AbandonLauncherPicks(request));
            return self.launch_hold_released(request);
        };
        if let Some(hold) = self.session.composer.launch_holds.get_mut(&request) {
            hold.since = now;
        }
        log::warn!("[launch] the agent's saved picks did not land; the launcher's own picks apply");
        let saved = self.saved_picks_of(&awaiting.config_id, awaiting.queued);
        self.apply_launch_picks(request, saved.as_ref(), awaiting.pending);
    }

    /// Whether `request` is a launch hold's.
    pub(crate) fn is_launch_hold(&self, request: u64) -> bool {
        self.session.composer.launch_holds.contains_key(&request)
    }

    fn dispatch_launch(&mut self, session_id: String, send: Send) {
        let (wire, display_blocks) = match send {
            Send::Text { text } => (vec![serde_json::json!({ "type": "text", "text": text })], None),
            Send::Blocks { wire, display } => (wire, display),
        };
        let options = SendOptions { display_blocks, leads_queue: true, ..Default::default() };
        self.acp_step(Event::SendPromptBlocks(session_id, wire, Some(options)));
    }
}
