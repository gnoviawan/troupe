//! A job is told of once, as the computer does with its pushes: its rounds end without a notice, and
//! one says that it is done or that it needs the person.

use std::collections::BTreeMap;

use model::crew_works::{self as works, News, Works};
use model::notify::chat::{Event as ChatEvent, turn_end_seq};
use troupe_protocol::ws::{CrewWork, CrewWorkState};

use crate::State;

/// How many seconds the answer to a message waits for the word of a job. The computer says what the
/// answer did to the job right after it.
const WORD: f64 = 3.0;

/// The ends of turns that a job tells of, by chat.
#[derive(Default)]
pub(super) struct Ends {
    /// The end that the job has told of already, or that is none of the person's business.
    told: BTreeMap<String, u64>,
    /// When an end is told after all, because the job said nothing.
    held: BTreeMap<String, f64>,
}

impl State {
    /// Whether the end of this turn is not told now: it was a round of a job, or its job may still
    /// say what came of it.
    pub(crate) fn crew_job_tells(&mut self, event: &ChatEvent, now: f64) -> bool {
        let ChatEvent::TurnFinished { session_id: chat, .. } = event else { return false };
        let end = turn_end_seq(&self.session.chat.acp, chat);
        let ui = &mut self.crew_ui.works;
        let jobs = || ui.list.all().iter().filter(move |work| work.chat_id == *chat);
        if ui.ends.told.get(chat) == Some(&end) || jobs().any(|work| work.state == CrewWorkState::Working) {
            return true;
        }
        let waits = jobs().any(works::hears_answers);
        if waits {
            ui.ends.held.insert(chat.clone(), now + WORD);
        }
        waits
    }

    /// The ends that no job told of in time.
    pub(crate) fn crew_ends_due(&mut self, now: f64) -> Vec<ChatEvent> {
        let held = &mut self.crew_ui.works.ends.held;
        let due: Vec<String> = held.iter().filter(|(_, at)| **at <= now).map(|(chat, _)| chat.clone()).collect();
        held.retain(|_, at| *at > now);
        if due.is_empty() || !self.notifies_finished() {
            return Vec::new();
        }
        let seen = self.watched_chat();
        due.into_iter().filter(|chat| seen.as_ref() != Some(chat)).map(|session_id| ChatEvent::TurnFinished { session_id, deferred: false }).collect()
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
            let round_ended = was.state == CrewWorkState::Working && work.state != CrewWorkState::Working;
            Some((work.clone(), works::news(was, work), round_ended))
        });
        let changed: Vec<_> = changed.collect();
        for (work, news, round_ended) in changed {
            let chat = &work.chat_id;
            self.crew_ui.works.ends.held.remove(chat);
            if round_ended || news.is_some() {
                // This device may hear only later that the turn ended.
                let open = self.session.chat.acp.sessions.get(chat).is_some_and(|session| session.turn_busy());
                let end = turn_end_seq(&self.session.chat.acp, chat) + u64::from(open);
                self.crew_ui.works.ends.told.insert(chat.clone(), end);
            }
            if let Some(news) = news {
                self.crew_tell_work(&work, news);
            }
        }
    }

    fn crew_tell_work(&mut self, work: &CrewWork, news: News) {
        let session_id = work.chat_id.clone();
        let (event, wanted, listed) = match news {
            News::Done => (ChatEvent::TurnFinished { session_id, deferred: false }, self.notifies_finished(), false),
            News::Asks => (ChatEvent::HasQuestion { session_id, question_id: work.id.clone() }, self.notifies_needs_you(), self.crew_lists_requests()),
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
        self.post_notice(crate::push::chat_notice(&event, None, Some(&name), self.push.hide_content));
    }
}

#[cfg(test)]
#[path = "works_notices_tests.rs"]
mod tests;
