//! Crew's system notifications: a request that starts waiting on you, and where a click on a
//! crew notice goes. The chat notifier (`crate::notify`) only knows the chats this device has
//! loaded; the approvals ledger lists every member's requests.

#[path = "notice_words.rs"]
mod notice_words;

use std::collections::BTreeSet;

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_requests::ApprovalRequest;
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
        let fresh: Vec<_> = self
            .crew_ui
            .approvals
            .pending()
            .filter(|r| (r.member_id.is_some() || self.crew.only_to_read(&r.session_id)) && !before.contains(&r.request_id) && !self.crew_request_covered(r))
            .map(|r| {
                let event = ChatEvent::NeedsApproval { session_id: r.session_id.clone(), request_id: r.request_id.clone() };
                let title = self.crew_chat_name(&r.session_id).unwrap_or_else(|| self.crew_approval_name(r));
                let notice = self.crew_request_notice(&title, r);
                (r.request_id.clone(), notice.unwrap_or_else(|| crate::push::chat_notice(&event, None, Some(&title), self.push.hide_content)))
            })
            .collect();
        let mut pinged = std::mem::take(&mut self.notify.ledger_pinged);
        pinged.retain(|id| self.crew_ui.approvals.pending().any(|r| r.request_id == *id));
        for (request, notice) in fresh {
            pinged.insert(request);
            self.post_notice(notice);
        }
        self.notify.ledger_pinged = pinged;
    }

    /// The chat on screen in Crew, a member's work over their group too; none while the hire page or
    /// its member's About covers it.
    pub(crate) fn crew_viewed_chat(&self) -> Option<String> {
        let page = self.crew_chat_session().filter(|_| !super::shell::hiring(self) && self.about_member_id().is_none());
        page.or_else(|| self.work_on_screen().map(str::to_owned))
    }

    /// The chat notifier pings for this chat, or the user is looking at the request.
    fn crew_request_covered(&self, request: &ApprovalRequest) -> bool {
        let session = request.session_id.as_str();
        let loaded = self.session.chat.acp.sessions.get(session);
        if loaded.and_then(|s| s.rest.get("projectId")).and_then(Value::as_str).is_some_and(|project| !project.is_empty()) {
            return true;
        }
        // The user looks at the chat in its own window.
        #[cfg(not(target_arch = "wasm32"))]
        if crate::thread_window::native::watched(self).as_deref() == Some(session) {
            return true;
        }
        let on_screen = || {
            self.crew_viewed_chat().as_deref() == Some(session)
                || self.asks_on_screen(session)
                || self.asked_in_group_on_screen(session, &request.request_id)
        };
        self.crew_lists_requests() || (self.window_watched() && on_screen())
    }

    /// The user is looking at the list of what waits for them: Today, or Crew's page in Code. That
    /// page has no list before the crew loads, and Today has none under the people Master Crew suggests.
    pub(super) fn crew_lists_requests(&self) -> bool {
        let home = || {
            self.code_home_on()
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

    /// Whether the chat notifier says nothing of this. A teammate's work for a group ends in the
    /// group, whose row says that it is unread, and what it asks there needs no ping while it is on
    /// screen.
    /// The same holds for a turn in a group that ran in the teammate's own chat.
    pub(crate) fn crew_keeps_quiet(&self, event: &ChatEvent) -> bool {
        let chat = event.session_id();
        let theirs = self.crew.only_to_read(chat);
        match event {
            ChatEvent::TurnFinished { .. } | ChatEvent::TurnFinishDeferred { .. } => theirs,
            ChatEvent::NeedsApproval { request_id: asked, .. } | ChatEvent::HasQuestion { question_id: asked, .. } => {
                self.window_watched() && (theirs && self.asks_on_screen(chat) || self.asked_in_group_on_screen(chat, asked))
            }
        }
    }

    /// The list on screen has this request, or gets it with the next ledger: a loaded chat can
    /// hear of its request first.
    pub(crate) fn crew_request_listed(&self, session: &str, request: &str) -> bool {
        self.crew_lists_requests()
            && (self.crew.seat(session).is_some_and(|seat| seat.on_crew())
                || self.crew_ui.approvals.pending().any(|r| r.request_id == request))
    }

    /// A click on a notice about `session`, in the workspace on screen: the group its request was
    /// made in, else its member's chat, else the list of what waits when it is in a chat that is
    /// no member's own. False when it is not Crew's.
    pub(crate) fn open_crew_notice(&mut self, session: &str) -> bool {
        if self.crew.only_to_read(session) {
            log::info!("[crew] a notification click opens the place of {session}", session = model::log_ids::redact_session_id(session));
            self.route = crate::Route::Workspace;
            let opened = self.open_chat_in_place(session);
            let asked = self.crew_ui.approvals.pending().find(|r| r.session_id == session);
            let entry = |r: &ApprovalRequest| r.entry_id.clone().or_else(|| Some(r.turn_id.as_deref()?.strip_prefix("crew-")?.to_owned()));
            let turn = asked.and_then(entry);
            let group = self.chat_group(session).map(|group| group.id.clone());
            if let (Some(group), Some(turn)) = (group, turn) {
                self.jump_to_group_turn(&group, turn);
            }
            return opened;
        }
        let member = self.crew.members.iter().find(|m| m.chat_id.as_deref() == Some(session)).map(|m| m.id.clone());
        let approvals = &self.crew_ui.approvals;
        let asked: Vec<_> = approvals.pending().filter(|r| r.member_id.is_some() && r.session_id == session).collect();
        if member.is_none() && asked.is_empty() {
            // Code has no tab for a chat of the crew that is nobody's own, as a routine's.
            let crews = self.session.chats.get(session).is_some_and(model::chats::Chat::is_crew);
            if !crews || self.crew.mode == WorkspaceMode::Code {
                return false;
            }
            log::info!("[crew] a notification click opens its chat");
            self.route = crate::Route::Workspace;
            self.open_crew_chat(session);
            return true;
        }
        let group = asked.into_iter().find_map(|r| self.request_group(r)).filter(|id| self.group_named(id).is_some());
        self.route = crate::Route::Workspace;
        if let Some(id) = group {
            log::info!("[crew] a notification click opens its group");
            self.open_group_here(&id);
        } else if let Some(id) = member {
            log::info!("[crew] a notification click opens its member");
            self.open_member_here(&id);
        } else if self.crew.mode == WorkspaceMode::Code {
            log::info!("[crew] a notification click opens Crew's page in Code");
            self.open_crew_home();
        } else {
            log::info!("[crew] a notification click opens Today");
            self.open_crew_page(CrewPage::Today);
        }
        true
    }
}
