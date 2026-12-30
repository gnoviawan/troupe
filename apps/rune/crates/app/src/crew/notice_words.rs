//! What this app's own notices say of a teammate: how the answer begins, what became of a job, and what
//! the teammate needs. The words are those of the computer's push (`model::crew_notice_words`), so a
//! person reads the same whichever of the two their device shows. No log and no error gets them.

use model::acp::types::Role;
use model::crew::CrewMemberView;
use model::crew_made;
use model::crew_notice_words::{self as words, Says};
use model::crew_requests::ApprovalRequest;
use model::notify::chat::Event as ChatEvent;
use model::notify::{Notice, Target, clean, sanitize};
use serde_json::Value;
use troupe_protocol::ws::CrewWork;
use ui::chat::message_text;

use crate::State;
use crate::crew::remembered::steered;
use crate::crew::today::link_live;
use crate::push::HIDDEN_TITLE;

/// How long a notice waits at most for what the computer still says of its event, in seconds. A push
/// waits as long on the computer.
const WAIT: f64 = 2.0;
/// The most letters of a notice. The words are shorter, but for the names of many files.
const MOST: usize = 200;

impl State {
    /// The notice of something in a teammate's chat. None for a chat of nobody on the crew, which has
    /// the words that every chat has.
    pub(crate) fn crew_notice(&self, event: &ChatEvent) -> Option<Notice> {
        let chat = event.session_id();
        let member = self.crew.seat(chat)?.member?;
        let says = match event {
            ChatEvent::TurnFinished { .. } | ChatEvent::TurnFinishDeferred { .. } => self.turn_says(chat, member),
            ChatEvent::NeedsApproval { request_id, .. } => match self.listed_request(request_id) {
                Some(request) => self.request_says(member, request),
                // The computer has not said whether somebody has to look at it first.
                None => {
                    let hidden = words::question(&member.name, None).hidden;
                    Says::new(hidden.clone(), hidden)
                }
            },
            ChatEvent::HasQuestion { question_id, .. } => {
                let mut waiting = self.session.chat.acp.pending_questions.values();
                let asked = waiting.find(|question| question.question_id == *question_id);
                words::question(&member.name, asked.and_then(|asked| asked.question.as_str()))
            }
        };
        let title = self.crew_chat_name(chat).unwrap_or_else(|| member.name.clone());
        Some(self.notice_saying(&title, Target::Chat(chat.to_owned()), &self.for_everywhere(chat, says)))
    }

    /// The notice of a request in the ledger. `title` says who asks and where. None when that is
    /// nobody on the crew any more.
    pub(super) fn crew_request_notice(&self, title: &str, request: &ApprovalRequest) -> Option<Notice> {
        let member = self.crew_approval_member(request)?;
        let chat = &request.session_id;
        let says = self.for_everywhere(chat, self.request_says(member, request));
        Some(self.notice_saying(title, Target::Chat(chat.clone()), &says))
    }

    /// `says` of what happened in `chat`, without its words when that is a chat of a group that keeps to
    /// itself: a notification shows on a locked phone and over whatever else is open.
    fn for_everywhere(&self, chat: &str, says: Says) -> Says {
        let group = self.crew.seat(chat).and_then(|seat| seat.place.group());
        if group.is_some_and(|id| self.is_kept_in(id)) { says.kept() } else { says }
    }

    /// Whether nothing of the group `id` is told outside it. Nobody knows any more how one was that is
    /// gone.
    fn is_kept_in(&self, id: &str) -> bool {
        self.group_named(id).is_none_or(|group| group.told_elsewhere() == Some(false))
    }

    /// The notice of a job. None when its teammate is not on the crew any more.
    pub(in crate::crew) fn crew_work_notice(&self, title: &str, work: &CrewWork) -> Option<Notice> {
        let member = self.crew.members.iter().find(|member| member.id == work.member_id)?;
        let says = words::job(&member.name, work);
        let is_kept = work.group_id.as_deref().is_some_and(|id| self.is_kept_in(id));
        Some(self.notice_saying(title, Target::Chat(work.chat_id.clone()), &if is_kept { says.kept() } else { says }))
    }

    pub(in crate::crew) fn notice_saying(&self, title: &str, target: Target, says: &Says) -> Notice {
        let hides = self.push.hide_content;
        Notice {
            title: if hides { HIDDEN_TITLE.to_owned() } else { clean(title) },
            body: sanitize(says.on(hides), MOST),
            target: Some(target),
            id: None,
        }
    }

    fn listed_request(&self, id: &str) -> Option<&ApprovalRequest> {
        self.crew_ui.approvals.pending().find(|request| request.request_id == id)
    }

    fn request_says(&self, member: &CrewMemberView, request: &ApprovalRequest) -> Says {
        let asked = self.session.chat.acp.pending_permissions.get(&request.request_id);
        let call = asked.and_then(|asked| asked.tool_call.as_ref());
        words::request(&member.name, request, call.and_then(|call| call.get("title")).and_then(Value::as_str))
    }

    fn turn_says(&self, chat: &str, member: &CrewMemberView) -> Says {
        let name = member.name.as_str();
        if let Some(failed) = self.session.chat.acp.last_failure(chat) {
            return match failed.in_circles {
                Some(circles) => circles.notice(name),
                None if failed.at_limit => words::at_limit(name),
                None => words::failed(name),
            };
        }
        let Some(answer) = self.newest_words(chat) else { return words::unknown(name) };
        self.answer_says(name, &answer, self.session.chat.acp.ended_turn(chat).map(|turn| (chat, turn)))
    }

    /// What tells of a turn that ended well and said `answer`: how that begins, else what it made. `at`
    /// is its chat and its own id there.
    pub(in crate::crew) fn answer_says(&self, name: &str, answer: &str, at: Option<(&str, &str)>) -> Says {
        if let Some(says) = words::answer(name, answer) {
            return says;
        }
        let list = &self.crew_ui.made.list;
        let Some(at) = at.filter(|(chat, turn)| list.has_looked(chat, turn)) else { return words::unknown(name) };
        crew_made::in_notice(name, &list.under(at, |_| false, &[], None)).unwrap_or_else(|| words::silent(name))
    }

    /// What the agent said last in the turn that ended in `chat`: after a tool or a thought begins a new
    /// message. Empty when it said nothing, and None when this device does not know that chat's words.
    fn newest_words(&self, chat: &str) -> Option<String> {
        let messages = self.session.chat.acp.messages.get(chat)?;
        let of_turn = messages.iter().rev().take_while(|message| message.role != Role::User || steered(message));
        let mut said = of_turn.filter(|message| message.role == Role::Agent).map(message_text);
        Some(said.find(|said| !said.trim().is_empty()).unwrap_or_default())
    }

    /// Whether the notice of `event` waits: the computer is about to tell what it says.
    pub(crate) fn crew_notice_waits(&mut self, event: &ChatEvent, now: f64) -> bool {
        if !self.crew_words_come(event) {
            return false;
        }
        let waits = &mut self.notify.crew_waits;
        waits.retain(|(had, _)| had != event);
        waits.push((event.clone(), now + WAIT));
        true
    }

    fn crew_words_come(&self, event: &ChatEvent) -> bool {
        let chat = event.session_id();
        if !link_live(self) || self.crew.seat(chat).is_none_or(|seat| seat.member.is_none()) {
            return false;
        }
        match event {
            ChatEvent::TurnFinished { .. } | ChatEvent::TurnFinishDeferred { .. } => {
                let acp = &self.session.chat.acp;
                let looks = || acp.ended_turn(chat).is_some_and(|turn| self.made_can_come(chat, turn));
                acp.last_failure(chat).is_none() && looks() && self.newest_words(chat).is_some_and(|said| said.trim().is_empty())
            }
            ChatEvent::NeedsApproval { request_id, .. } => self.crew_ui.approvals.loaded && self.listed_request(request_id).is_none(),
            ChatEvent::HasQuestion { .. } => false,
        }
    }

    /// The events that need not wait any longer, without those that the person saw meanwhile and those
    /// that are over.
    pub(crate) fn crew_waits_due(&mut self, now: f64) -> Vec<ChatEvent> {
        if self.notify.crew_waits.is_empty() {
            return Vec::new();
        }
        let waits = std::mem::take(&mut self.notify.crew_waits);
        let is_due = |(event, until): &(ChatEvent, f64)| *until <= now || !self.crew_words_come(event);
        let (due, rest): (Vec<_>, Vec<_>) = waits.into_iter().partition(is_due);
        self.notify.crew_waits = rest;
        let seen = self.watched_chat();
        let due = due.into_iter().map(|(event, _)| event);
        due.filter(|event| seen.as_deref() != Some(event.session_id()) && self.is_still_news(event)).collect()
    }

    fn is_still_news(&self, event: &ChatEvent) -> bool {
        let acp = &self.session.chat.acp;
        match event {
            ChatEvent::NeedsApproval { session_id, request_id } => {
                self.notifies_needs_you()
                    && acp.pending_permissions.contains_key(request_id)
                    && !self.crew_request_listed(session_id, request_id)
                    && !self.crew_keeps_quiet(event)
            }
            _ => self.notifies_finished() && acp.sessions.get(event.session_id()).is_some_and(|session| !session.turn_busy()),
        }
    }

    /// When the next one is due, for the poll's wake.
    pub(crate) fn crew_waits_next(&self) -> Option<f64> {
        self.notify.crew_waits.iter().map(|(_, until)| *until).reduce(f64::min)
    }
}

#[cfg(test)]
#[path = "notice_words_tests.rs"]
mod tests;
