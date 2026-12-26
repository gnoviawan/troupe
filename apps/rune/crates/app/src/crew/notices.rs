//! Crew's system notifications: a request that starts waiting on you, and where a click on a
//! crew notice goes. The chat notifier (`crate::notify`) only knows the chats this device has
//! loaded; the approvals ledger lists every member's requests.

use std::collections::BTreeSet;

use model::crew::{CrewPage, WorkspaceMode};
use model::notify::chat::Event as ChatEvent;
use serde_json::Value;

use crate::State;

impl State {
    /// The requests waiting now, or none before the host's first ledger: what already waited
    /// when the app started does not ping.
    pub(super) fn crew_waiting_ids(&self) -> Option<BTreeSet<String>> {
        let approvals = &self.crew_ui.approvals;
        approvals.loaded.then(|| approvals.pending().map(|r| r.request_id.clone()).collect())
    }

    /// Pings for each member's request that was not waiting `before` this ledger.
    pub(super) fn crew_notify_new_requests(&mut self, before: Option<BTreeSet<String>>) {
        let Some(before) = before.filter(|_| self.notifies_needs_you()) else { return };
        let fresh: Vec<(ChatEvent, String)> = self
            .crew_ui
            .approvals
            .pending()
            .filter(|r| r.member_id.is_some() && !before.contains(&r.request_id) && !self.crew_request_covered(&r.session_id))
            .map(|r| {
                let event = ChatEvent::NeedsApproval { session_id: r.session_id.clone(), request_id: r.request_id.clone() };
                (event, self.crew_approval_name(r))
            })
            .collect();
        let mut pinged = std::mem::take(&mut self.notify.ledger_pinged);
        pinged.retain(|id| self.crew_ui.approvals.pending().any(|r| r.request_id == *id));
        for (event, name) in fresh {
            if let ChatEvent::NeedsApproval { request_id, .. } = &event {
                pinged.insert(request_id.clone());
            }
            let notice = crate::push::chat_notice(&event, None, Some(&name), self.push.hide_content);
            self.post_notice(notice);
        }
        self.notify.ledger_pinged = pinged;
    }

    /// The chat on screen in Crew; none while the hire page or its member's About covers it.
    pub(crate) fn crew_viewed_chat(&self) -> Option<String> {
        self.crew_chat_session().filter(|_| !super::shell::hiring(self) && self.about_member_id().is_none())
    }

    /// The chat notifier pings for this chat, or the user is looking at the request.
    fn crew_request_covered(&self, session: &str) -> bool {
        let loaded = self.session.chat.acp.sessions.get(session);
        if loaded.and_then(|s| s.rest.get("projectId")).and_then(Value::as_str).is_some_and(|project| !project.is_empty()) {
            return true;
        }
        // The user looks at the chat in its own window.
        #[cfg(not(target_arch = "wasm32"))]
        if crate::thread_window::native::watched(self).as_deref() == Some(session) {
            return true;
        }
        self.crew_lists_requests() || (self.window_watched() && self.crew_viewed_chat().as_deref() == Some(session))
    }

    /// The user is looking at the list of waiting requests: Today, or Crew's page in Code. That
    /// page has no list before the crew loads, and Today has none under the people Nina suggests.
    fn crew_lists_requests(&self) -> bool {
        let home = || {
            self.code_page_on().is_some_and(|page| page.kind == super::code_home::Kind::Home)
                && self.crew.code_rail_visible()
                && !self.crew.members.is_empty()
        };
        let today = || {
            self.in_crew()
                && !super::shell::hiring(self)
                && !self.first_run.crew.in_crew
                && self.crew.crew_page == CrewPage::Today
        };
        self.window_watched() && (home() || today())
    }

    /// The list on screen has this request, or gets it with the next ledger: a loaded chat can
    /// hear of its request first.
    pub(crate) fn crew_request_listed(&self, session: &str, request: &str) -> bool {
        self.crew_lists_requests()
            && (self.crew.members.iter().any(|m| m.chat_id.as_deref() == Some(session))
                || self.crew_ui.approvals.pending().any(|r| r.request_id == request))
    }

    /// A click on a notice about `session`: its member's chat, or Today when it waits in a chat
    /// that is no member's own. False when it is not Crew's.
    pub(crate) fn open_crew_notice(&mut self, session: &str) -> bool {
        let member = self.crew.members.iter().find(|m| m.chat_id.as_deref() == Some(session)).map(|m| m.id.clone());
        let asked = self.crew_ui.approvals.pending().any(|r| r.member_id.is_some() && r.session_id == session);
        if member.is_none() && !asked {
            return false;
        }
        log::info!("[crew] a notification click opens {}", if member.is_some() { "its member" } else { "Today" });
        self.route = crate::Route::Workspace;
        // Coming from Code, the switch opens Crew's last page: another member's would open their
        // chat on the way.
        self.crew.last_crew_page = member.as_ref().map_or(CrewPage::Today, |id| CrewPage::Member { id: id.clone() });
        self.switch_workspace(WorkspaceMode::Crew);
        match member {
            Some(id) => self.open_crew_member(&id),
            None => self.open_crew_page(CrewPage::Today),
        }
        true
    }
}
