//! The app's own notice of a group's routine that ended, for whoever is not looking at the group. The
//! words are those of the computer's push: the group's name, and "Plan for the week: " with how the
//! answer begins. No log gets them.

use model::crew_circles::Circles;
use model::crew_notice_words::{self as words, Says};
use model::crew_rooms::{Room, Turn};
use model::crew_routines_ended::{Ended, How, LastRuns};
use model::notify::{Notice, Target};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::Act;
use crate::State;
use crate::crew::activity_state::answer_of;
use crate::crew::members::Call;
use crate::sync::Pending;

/// How many entries of the conversation are read to find the answer.
const READ: usize = 50;
/// Who ran it, when the answer is not among those.
const SOMEBODY: &str = "A teammate";
/// The computer calls its push `routine-<run>`, and so does this app.
const PUSH: &str = "routine-";
/// Why a turn failed that ended with the computer. It sends no push for that.
const WITH_THE_HOST: &str = "host_stopped";

impl State {
    /// A frame of the `groups` scope. What had ended before the first one is no news.
    pub(in crate::crew) fn group_runs_ended(&mut self, value: &Value) {
        let before = self.crew_ui.routines.ended.take();
        let now = LastRuns::after(before.as_ref(), value, |id| self.group_named(id).is_some_and(|group| group.told_elsewhere() == Some(false)));
        let new: Vec<(String, Ended)> = before.iter().flat_map(|before| now.since(before)).map(|(group, run)| (group.to_owned(), run.clone())).collect();
        self.crew_ui.routines.ended = Some(now);
        for (group, run) in new {
            if run.how == How::Other || !self.group_run_is_news(&group) {
                continue;
            }
            let payload = json!({"groupId": group, "limit": READ});
            self.raw_call("crew_group_messages", payload, Pending::Crew(Call::Routine(Act::Told { group, run }, 0)));
        }
    }

    /// Whether the person wants to hear of it and has not read it here or on another device.
    fn group_run_is_news(&self, group: &str) -> bool {
        self.notifies_finished()
            && self.group_named(group).is_some_and(|group| group.told_elsewhere() != Some(false))
            && !(self.window_watched() && self.group_talk_on_screen(group))
            && !self.crew_ui.rooms.reads.is_read(group)
    }

    /// The conversation of `group` with the answer to `run` in it.
    pub(in crate::crew) fn group_run_read(&mut self, group: &str, run: &Ended, result: Result<Option<Value>, WsError>) {
        let value = match result {
            Ok(value) => value.unwrap_or_default(),
            Err(e) => return log::warn!("[crew.routines] what a run said was not read: {}", e.code),
        };
        if !self.group_run_is_news(group) {
            return;
        }
        let mut room = Room::default();
        room.newest(&value);
        let Some(turn) = answer_of(&room, &run.run_id).and_then(|id| room.turn(id)) else {
            log::info!("[crew.routines] a run ended whose answer is not among the newest");
            let says = words::routine(&run.name, ended_somehow(run));
            return self.tell_run(group, run, Target::Group(group.to_owned()), &says);
        };
        // As the computer does: nothing of a run that no teammate began, or that went with the computer.
        if turn.chat_id.is_none() || (run.how == How::Failed && turn.reason.as_deref() == Some(WITH_THE_HOST)) {
            return;
        }
        let says = words::routine(&run.name, self.group_run_says(run, turn));
        let chat = turn.chat_id.clone().unwrap_or_default();
        self.tell_run(group, run, Target::Chat(chat), &says);
    }

    fn tell_run(&mut self, group: &str, run: &Ended, target: Target, says: &Says) {
        let title = self.group_named(group).map(|group| group.name.clone()).unwrap_or_default();
        let id = Some(format!("{PUSH}{}", run.run_id));
        let notice = Notice { id, ..self.notice_saying(&title, target, says) };
        self.post_notice(notice);
    }

    fn group_run_says(&self, run: &Ended, turn: &Turn) -> Says {
        let name = turn.member_name.as_str();
        let chat = turn.chat_id.as_deref();
        if run.how == How::Failed {
            let of_turn = || Circles::named(turn.reason.as_deref(), turn.times);
            if let Some(circles) = Circles::named(run.reason.as_deref(), run.times).or_else(of_turn) {
                return circles.notice(name);
            }
            let failure = chat.and_then(|chat| self.session.chat.acp.last_failure(chat));
            return if failure.is_some_and(|failed| failed.at_limit) { words::at_limit(name) } else { words::failed(name) };
        }
        self.answer_says(name, turn.said().unwrap_or_default(), chat.zip(turn.chat_turn_id.as_deref()))
    }
}

/// How a run ended that nobody here knows more of. A device that hides the contents hears no name.
fn ended_somehow(run: &Ended) -> Says {
    if run.how == How::Failed {
        let why = Circles::named(run.reason.as_deref(), run.times).map(|circles| format!(" {}", circles.same_step()));
        Says::new(format!("Didn't finish.{}", why.unwrap_or_default()), words::failed(SOMEBODY).hidden)
    } else {
        Says::new("Is done.", words::unknown(SOMEBODY).hidden)
    }
}
