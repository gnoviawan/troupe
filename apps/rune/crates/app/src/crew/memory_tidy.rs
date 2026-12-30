//! "Ask Mia to tidy up" in Memory. The host says with the notes whether there is so much of them
//! that it is offered (`canTidy`), and the answer comes as a turn in the member's own chat.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsError;

use super::about::button;
use super::about_state::{AboutTab, MemoryStatus};
use super::members::Call;
use super::routine_commands::{RETRY_MS, words};
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

/// A press the host has not answered.
struct Asked {
    /// The same one after a lost link, so the teammate is asked once.
    command: String,
    at: f64,
    /// None once the link dropped.
    call: Option<u64>,
}

#[derive(Default)]
pub(crate) struct TidyUi {
    /// The member whose Memory is open, and whether the button stands there. It is settled as the
    /// notes come on screen and stays so until the page is left: a list that is read again under the
    /// person's finger moves nothing.
    seen: Option<(String, bool)>,
    asked: BTreeMap<String, Asked>,
}

impl State {
    /// Memory of `member` is on screen, or no Memory is.
    pub(super) fn look_at_tidying(&mut self, member: Option<&str>) {
        let seen = self.crew_ui.memory.tidy.seen.as_ref().map(|(seen, _)| seen.as_str());
        if seen == member && seen.is_some() {
            return;
        }
        let settled = member.and_then(|id| Some((id.to_owned(), self.can_tidy(id)?)));
        self.crew_ui.memory.tidy.seen = settled;
    }

    /// What the host says of the notes of `member`. None while they are not read.
    fn can_tidy(&self, member: &str) -> Option<bool> {
        let memory = &self.crew_ui.memory;
        match &memory.status {
            MemoryStatus::Ready(view) if memory.member.as_deref() == Some(member) => Some(view.can_tidy),
            _ => None,
        }
    }

    pub(crate) fn ask_to_tidy(&mut self, id: &str) {
        if self.tidying_waits(id) {
            return;
        }
        let now = now_ms();
        let lost = self.crew_ui.memory.tidy.asked.remove(id).filter(|lost| now - lost.at < RETRY_MS);
        let command = lost.map_or_else(crate::ids::uuid, |lost| lost.command);
        let member = id.to_owned();
        log::info!("[crew.about] asking a teammate to tidy the notes");
        let call = self.raw_call_with_command_id("crew_member_memory_tidy", json!({"memberId": id}), command.clone(), |call| {
            Pending::Crew(Call::Tidy(member, call))
        });
        self.crew_ui.memory.tidy.asked.insert(id.to_owned(), Asked { command, at: now, call: Some(call) });
    }

    /// Whether a press does nothing now: nobody can change the crew from here, there is no longer
    /// enough to tidy, or the last press is on its way.
    fn tidying_waits(&self, id: &str) -> bool {
        let on_its_way = self.crew_ui.memory.tidy.asked.get(id).is_some_and(|asked| asked.call.is_some());
        self.crew.read_only || on_its_way || self.can_tidy(id) != Some(true)
    }

    /// The host answered `call`: the chat opens, or a notice says why nothing began.
    pub(super) fn tidy_answered(&mut self, id: &str, call: u64, result: &Result<Option<Value>, WsError>) {
        let asked = &mut self.crew_ui.memory.tidy.asked;
        let Some(on_its_way) = asked.get_mut(id).filter(|asked| asked.call == Some(call)) else { return };
        if matches!(result, Err(e) if e.code == CLOSED) {
            on_its_way.call = None;
        } else {
            asked.remove(id);
        }
        let Err(error) = result else {
            // Somebody who went on to something else is not taken away from it.
            if self.crew_ui.about_tab == AboutTab::Memory && self.about_member_id().as_deref() == Some(id) {
                self.open_member_here(id);
            }
            return;
        };
        log::warn!("[crew.about] a teammate was not asked to tidy: {}", error.code);
        let name = self.crew_name(id);
        let (title, why) = match error.code.as_str() {
            "CREW_MEMBER_BUSY" => (format!("{name} is at work"), format!("Ask again when {name} is done.")),
            "CREW_PAUSED" => (format!("{name} is paused"), format!("Ask again when {name} is working again.")),
            _ => (format!("Could not ask {name} to tidy up"), words(error)),
        };
        self.toast_error(&title, &why);
    }
}

/// The button, where there is enough to tidy.
pub(super) fn ask(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Option<El> {
    let settled = s.crew_ui.memory.tidy.seen.as_ref().filter(|(seen, _)| *seen == m.id).map(|(_, stands)| *stands);
    let id = m.id.clone();
    settled.or_else(|| s.can_tidy(&m.id)).unwrap_or(false).then(|| {
        button(t, "crew-memory-tidy", &format!("Ask {} to tidy up", m.name), phone, s.tidying_waits(&m.id), move |s| s.ask_to_tidy(&id))
    })
}

#[cfg(test)]
#[path = "memory_tidy_tests.rs"]
mod tests;
