//! A job is told of once, as the computer does with its pushes: its rounds end without a notice, and
//! one says that it is done or that it needs the person. What a teammate answers in between is told
//! like any answer, unless the job tells what came of it. The turns are known by the host's ids, as
//! this device can hear of a turn and of its job in either order.

use std::collections::BTreeMap;

use model::crew_works::{self as works, News, Works};
use model::notify::chat::Event as ChatEvent;
use troupe_protocol::ws::{CrewWork, CrewWorkState};

use super::routine_parts::held as is_paused;
use crate::State;

/// How many seconds the end of an answer waits for the word of a job. The computer says what the
/// answer did to the job right after it.
const WORD: f64 = 3.0;

/// The answers to the person that a job may tell of, by chat.
#[derive(Default)]
pub(super) struct Ends {
    /// The last one that a job told of, or that made it wait. This device may hear only later that it
    /// ended.
    told: BTreeMap<String, String>,
    /// When the end of one is told after all, because no job said anything of it.
    held: BTreeMap<String, f64>,
}

impl State {
    /// Whether the end of this turn is not told now: it was a round of a job, or its job tells what
    /// came of it.
    pub(crate) fn crew_job_tells(&mut self, event: &ChatEvent, now: f64) -> bool {
        let ChatEvent::TurnFinished { session_id: chat, .. } = event else { return false };
        let ui = &self.crew_ui.works;
        let jobs = || ui.list.all().iter().filter(move |work| work.chat_id == *chat);
        let has_told = |turn: &str| ui.ends.told.get(chat).is_some_and(|told| told == turn);
        let turn = self.session.chat.acp.ended_turn(chat);
        if turn.is_some_and(|turn| has_told(turn) || jobs().any(|work| works::is_its_turn(work, turn))) {
            return true;
        }
        // Another round follows, but none while the teammate is paused.
        let goes_on = |work: &CrewWork| work.state == CrewWorkState::Working && !is_paused(self, &work.member_id, crate::ids::now_ms() as i64);
        if jobs().any(goes_on) {
            return true;
        }
        // What a paused teammate answers may end their job too.
        let waits = jobs().any(|work| works::goes_on(work) || works::hears_answers(work));
        if waits {
            self.crew_ui.works.ends.held.insert(chat.clone(), now + WORD);
        }
        waits
    }

    /// The answers that no job told of. What the teammate does since then tells of itself.
    pub(crate) fn crew_ends_due(&mut self, now: f64) -> Vec<ChatEvent> {
        let held = &mut self.crew_ui.works.ends.held;
        let due: Vec<String> = held.iter().filter(|(_, at)| **at <= now).map(|(chat, _)| chat.clone()).collect();
        held.retain(|_, at| *at > now);
        if due.is_empty() || !self.notifies_finished() {
            return Vec::new();
        }
        let seen = self.watched_chat();
        let is_busy = |chat: &String| self.session.chat.acp.sessions.get(chat).is_some_and(|session| session.turn_busy());
        let told = due.into_iter().filter(|chat| seen.as_ref() != Some(chat) && !is_busy(chat));
        told.map(|session_id| ChatEvent::TurnFinished { session_id, deferred: false }).collect()
    }

    /// When the next one is due, for the poll's wake.
    pub(crate) fn crew_ends_next(&self) -> Option<f64> {
        self.crew_ui.works.ends.held.values().copied().reduce(f64::min)
    }

    /// Tells what became of the jobs since the list was as `before`. None when nothing was known
    /// then: what was so already when the app started is not told.
    pub(super) fn crew_tell_works(&mut self, before: Option<Works>) {
        let Some(before) = before else { return };
        let changed = self.crew_ui.works.list.all().iter().filter_map(|work| {
            let was = before.get(&work.id).filter(|was| was.rev < work.rev)?;
            Some((was.clone(), work.clone()))
        });
        let changed: Vec<_> = changed.collect();
        for (was, work) in changed {
            let news = works::news(&was, &work);
            let held = &mut self.crew_ui.works.ends.held;
            if news.is_none() && works::stays(&was, &work) {
                // The answer did nothing to the job, so no other word of it comes.
                if let Some(at) = held.get_mut(&work.chat_id) {
                    *at = 0.0;
                }
                continue;
            }
            held.remove(&work.chat_id);
            if works::took_answer(&was, &work)
                && let Some(turn) = self.answer_before(&work)
            {
                self.crew_ui.works.ends.told.insert(work.chat_id.clone(), turn);
            }
            if let Some(news) = news {
                self.crew_tell_work(&work, news);
            }
        }
    }

    /// The answer to the person that the job speaks of: the last one that ended, or the one that this
    /// device takes for running still.
    fn answer_before(&self, work: &CrewWork) -> Option<String> {
        let acp = &self.session.chat.acp;
        let told = self.crew_ui.works.ends.told.get(&work.chat_id);
        let turns = [acp.ended_turn(&work.chat_id), acp.running_turn(&work.chat_id)];
        let answer = turns.into_iter().flatten().find(|turn| !works::is_its_turn(work, turn) && told.is_none_or(|told| told != turn));
        answer.map(str::to_owned)
    }

    fn crew_tell_work(&mut self, work: &CrewWork, news: News) {
        let session_id = work.chat_id.clone();
        let (event, wanted, listed) = match news {
            News::Done => (ChatEvent::TurnFinished { session_id, deferred: false }, self.notifies_finished(), false),
            News::Asks => {
                let listed = works::needs_you(work) && self.crew_lists_requests();
                (ChatEvent::HasQuestion { session_id, question_id: work.id.clone() }, self.notifies_needs_you(), listed)
            }
        };
        let group = work.group_id.as_deref();
        let in_group = || group.is_some_and(|group| self.window_watched() && self.group_talk_on_screen(group));
        if !wanted || listed || in_group() || self.watched_chat().as_ref() == Some(&work.chat_id) {
            return;
        }
        let name = self.crew_name(&work.member_id);
        let name = match group.and_then(|group| self.group_named(group)) {
            Some(group) => format!("{name} in {}", group.name),
            None => name,
        };
        let notice = self.crew_work_notice(&name, work);
        self.post_notice(notice.unwrap_or_else(|| crate::push::chat_notice(&event, None, Some(&name), self.push.hide_content)));
    }
}

#[cfg(test)]
#[path = "works_notices_tests.rs"]
mod tests;
