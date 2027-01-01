//! What stands over a teammate's message box after the host stopped them, because they did the same
//! step again and again: that they stopped, why, and "Go on", which asks them to try another way.

use model::acp::Event;
use model::crew::CrewMemberView;
use model::crew_circles::{ANOTHER_WAY, Circles};
use model::crew_posts::turn_id;
use model::crew_works::is_its_turn;
use rune::El;
use theme::Tokens;
use ui::chat::notice::{Actions, Spec, error_notice};

use crate::State;

impl State {
    /// How the last turn of a teammate's chat went in circles, and whose it is. None once the chat went
    /// on.
    pub(crate) fn chat_in_circles(&self, chat: &str) -> Option<(Circles, &CrewMemberView)> {
        let circles = self.last_circles(chat)?;
        Some((circles, self.crew_chat_member(chat)?))
    }

    fn last_circles(&self, chat: &str) -> Option<Circles> {
        self.session.chat.acp.sessions.get(chat)?.last_error_data.as_ref()?.as_ref().and_then(Circles::of)
    }

    /// Whether that turn is one of a job. Its card says how the job stands and has the button, and
    /// while the job goes on by itself nothing is to say.
    pub(crate) fn job_tells_of_circles(&self, chat: &str) -> bool {
        let turn = self.last_turn(chat).and_then(|asked| turn_id(&asked.id));
        turn.is_some_and(|turn| self.crew_ui.works.list.of_turn(chat, &turn).is_some_and(|work| is_its_turn(work, &turn)))
    }

    /// What a dismissed error is known by. Two turns that went in circles have the same words, and the
    /// second is news.
    pub(crate) fn error_mark(&self, chat: &str, raw: String) -> String {
        match self.last_circles(chat).and_then(|_| self.last_turn(chat)) {
            Some(asked) => format!("{raw} {}", asked.id),
            None => raw,
        }
    }

    /// The chat shows the error it has no more. Another one is news.
    pub(crate) fn dismiss_error(&mut self, chat: &str) {
        let Some(raw) = self.session.chat.acp.sessions.get(chat).and_then(|session| session.last_error.clone().flatten()) else { return };
        let mark = self.error_mark(chat, raw);
        self.session.chat.reader.dismissed_error.insert(chat.to_owned(), mark);
    }

    /// Whether this device can ask them to go on, and nobody did yet.
    fn can_go_another_way(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        let waits = acp.queued_to_go(chat) > 0;
        let busy = acp.sessions.get(chat).is_none_or(model::acp::types::Session::turn_busy);
        self.last_circles(chat).is_some() && !waits && !busy && !self.only_reads(chat) && !self.works_locked()
    }

    /// Sends it as an ordinary message. The draft in the box stays.
    fn go_another_way(&mut self, chat: &str) {
        if !self.can_go_another_way(chat) {
            return;
        }
        log::info!("[crew] a message that asks to try another way goes to {chat}", chat = model::log_ids::redact_session_id(chat));
        self.start_auto_resume(chat);
        self.reopen_for_send(chat);
        self.acp_step(Event::SendPrompt(chat.to_owned(), ANOTHER_WAY.to_owned()));
        // A chat that could not take it said so. The box has nothing of it to give back.
        self.session.composer.rejected = false;
    }
}

/// The notice of it, in the place and the size of every failed turn's. The words say all there is, so
/// it has no Details.
pub(crate) fn notice(s: &State, t: &'static Tokens, chat: &str, (circles, member): (Circles, &CrewMemberView), phone: bool) -> Option<El> {
    if s.chat_reopening(chat) || s.job_tells_of_circles(chat) {
        return None;
    }
    let title = format!("{} stopped.", member.name);
    let spec = Spec {
        key: format!("chat-error-{chat}"),
        title: &title,
        message: circles.same_step(),
        code: None,
        data: None,
        raw: None,
        details_open: false,
        retry: s.can_go_another_way(chat).then_some("Go on"),
        phone,
    };
    let (asked, dismissed) = (chat.to_owned(), chat.to_owned());
    let actions = Actions {
        details: Box::new(|_: &mut State| {}),
        retry: Box::new(move |s: &mut State| s.go_another_way(&asked)),
        dismiss: Box::new(move |s: &mut State| s.dismiss_error(&dismissed)),
        fix: None,
    };
    Some(error_notice(t, spec, actions))
}

#[cfg(test)]
#[path = "in_circles_tests.rs"]
mod tests;
