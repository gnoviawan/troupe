//! What the teammates know how to do, as the host tells it: the lazy `skills` watch. About →
//! Abilities lists the skills (`about_skills`), a talk says what was learned in it (`learned`), and
//! Today has what waits for a yes (`skill_offer`).

use model::crew_skills::{self as skills, Skills, Status};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};

use crate::State;

#[derive(Default)]
pub(crate) struct SkillsUi {
    pub list: Skills,
    /// This link was asked for the scope.
    watched: bool,
    pub learned: super::learned::LearnedUi,
    pub offers: super::skill_offer::OffersUi,
}

impl SkillsUi {
    /// The link was replaced: watch again. What was asked settles as `closed`.
    pub fn relink(&mut self) {
        self.watched = false;
        self.learned.relink();
        if self.list.status != Status::Ready {
            self.list.status = Status::Loading;
        }
    }
}

impl State {
    /// Watch the skills while a page that tells about them is on screen. Never at boot.
    pub(crate) fn crew_skills_tick(&mut self) {
        if self.crew_ui.skills.watched || self.session.status != client::link::Status::Live || !self.crew.loaded {
            return;
        }
        if !self.crew_talk_on() && !self.on_today() && !self.activity_on_screen() && self.about_member_id().is_none() {
            return;
        }
        self.crew_ui.skills.watched = true;
        self.send(client::ws::Command::Watch { watch: WsWatchName::Crew, scope: skills::SCOPE.to_owned() });
    }

    /// "Try again" and "Check again".
    pub(crate) fn retry_skills(&mut self) {
        self.crew_ui.skills.list.status = Status::Loading;
        self.crew_ui.skills.watched = false;
        self.crew_skills_tick();
    }

    /// A frame of the scope: the whole list.
    pub(crate) fn crew_skills_watched(&mut self, frame: &Value) {
        let list = &mut self.crew_ui.skills.list;
        list.replace(frame);
        if list.status == Status::Ready {
            self.crew_ui.skill_work.told();
            self.settle_lost_deletes();
        } else {
            log::info!("[crew.skills] this host's skills can't be shown: {:?}", list.status);
        }
    }

    pub(crate) fn crew_skills_refused(&mut self, error: &WsError) {
        self.crew_ui.skills.list.refuse(error);
    }

    /// Whether this device may only look.
    pub(super) fn skills_locked(&self) -> bool {
        self.crew.read_only || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly)
    }
}
