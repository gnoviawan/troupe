//! A terminal whose claim the host refused, because another window with the same tabs replaced it,
//! is asked for again when the user looks at it (`model::terminal::reclaim` has the rules).

use std::collections::BTreeSet;

use client::CallId;
use client::terminal::{Command, TermError};
use model::terminal::reclaim::Cursor;
use model::workspace::{Tab, leaves};
use serde_json::{Value, json};
use troupe_protocol::terminal::{WebTerminalErrorCode, WebTerminalRequestType};

use crate::State;
use crate::terminal::preserved_entry;

impl State {
    /// The terminals the user sees: the active tab of each pane on screen.
    fn terminals_on_screen(&self) -> BTreeSet<String> {
        let phone = self.session.terms.phone.get();
        // The phone has no SSH workspace: it shows the panes even while one is open.
        let taken = if phone { self.route != crate::Route::Workspace } else { self.main_area_taken() };
        let covered = taken || self.new_chat.quick.is_some() || !self.session.workspace.ready;
        if covered || !self.notify.visible {
            return BTreeSet::new();
        }
        let tree = self.session.workspace.tree();
        // The phone shows the active pane alone.
        let alone = if phone { Some(&tree.active_pane_id) } else { tree.fullscreen_pane_id.as_ref() };
        leaves(&tree.root)
            .into_iter()
            .filter(|leaf| alone.is_none_or(|id| *id == leaf.id) && tree.agent_launcher_pane_id.as_ref() != Some(&leaf.id))
            .filter_map(|leaf| leaf.tabs.iter().find(|tab| leaf.active_tab_id.as_deref() == Some(tab.id())))
            .filter_map(|tab| match tab {
                Tab::Terminal { terminal_id, .. } => Some(terminal_id.clone()),
                _ => None,
            })
            .collect()
    }

    /// The host refused the attach of `id`, whose output stands at `cursor`.
    pub(crate) fn terminal_lost(&mut self, id: &str, cursor: Cursor, error: &TermError) {
        log::warn!("[term] lost {id}: {}", error.code);
        // Another window may have replaced the claim of a terminal that still runs.
        if error.code == WebTerminalErrorCode::Unauthorized.as_str() {
            self.session.terms.sessions.refused(id, &error.message, cursor);
        } else {
            self.session.terms.sessions.lost(id, &error.message);
        }
    }

    /// Asks the host for the refused terminals on screen. Each poll.
    pub(crate) fn reclaim_shown_terminals(&mut self) {
        let shown = self.terminals_on_screen();
        for (id, project) in self.session.terms.sessions.to_reclaim(&shown) {
            let payload = json!({ "projectId": project, "terminalId": id });
            let call = self.session.terms.request(WebTerminalRequestType::ListPreserved, payload, false);
            self.session.terms.sessions.reclaim(call, &id);
            log::info!("[term] asking whether {id} still runs: its claim was refused (call {call})");
        }
    }

    /// The host said whether the terminal `call` asked for still runs.
    pub(crate) fn terminal_reclaimed(&mut self, call: CallId, result: Result<Value, TermError>) {
        let Some(id) = self.session.terms.sessions.reclaiming(call).map(str::to_owned) else { return };
        let found = match result {
            Ok(data) => preserved_entry(&data, &id),
            Err(e) if e.code == "NETWORK_ERROR" => {
                log::info!("[term] the link broke while {id} was asked for; asking again");
                return self.session.terms.sessions.reclaim_failed(call);
            }
            Err(e) => {
                log::warn!("[term] asking for {id} failed: {} {}", e.code, e.message);
                None
            }
        };
        let Some((id, claim, cursor)) = self.session.terms.sessions.reclaimed(call, found) else {
            return log::info!("[term] {id} is gone");
        };
        log::info!("[term] {id} still runs; attaching with a fresh claim after seq {}", cursor.last_seq);
        self.session.terms.send(Command::Attach { terminal_id: id, claim, log_epoch: cursor.log_epoch, last_seq: cursor.last_seq });
    }
}
