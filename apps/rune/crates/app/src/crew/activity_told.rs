//! What Activity tells beside requests, runs, hand-offs and jobs, gathered from what the host named
//! with a time: the notes (`remembered`), the skills (`skills`), the chats of the crew with the one
//! each goes on from, and the last answer of a teammate's own chat that this app has read.
//!
//! What a group keeps to itself is told in that group, and has no row here.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_activity::{self as activity, Row};
use model::crew_activity_told::{How, Learned, Limited, Moved, Noted, Told, with_told};
use model::crew_handoffs::HandOffs;
use model::crew_places::Place;
use model::crew_requests::ApprovalRequest;
use model::crew_routines::RoutineRun;
use model::crew_skills::Status as Skills;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkillChange, CrewSkillChangeKind, CrewWorkWhy};

use super::failures::Failure;
use crate::State;

impl State {
    /// Whether the feed is on screen: its page in either workspace, or the end of it on Crew's page
    /// in Code.
    pub(super) fn activity_on_screen(&self) -> bool {
        let page = self.in_crew() && self.crew.crew_page == CrewPage::Activity;
        page || self.code_activity_on() || self.code_home_on()
    }

    /// The whole feed, newest first, of everybody or of the member `whose`.
    pub(super) fn activity_feed<'a>(
        &'a self,
        requests: &'a [ApprovalRequest],
        runs: &'a [RoutineRun],
        hand_offs: &'a HandOffs<'a>,
        told: &'a Told<'a>,
        now: i64,
        whose: Option<&str>,
    ) -> Vec<Row<'a>> {
        let owner = |r: &ApprovalRequest| self.crew_approval_member(r).map(|m| m.id.as_str());
        let rows = activity::feed(requests, runs, hand_offs, now, whose, owner);
        with_told(self.activity_with_jobs(rows, now, whose), told, now, whose)
    }

    /// What the feed's own rows are made from.
    pub(super) fn crew_told(&self) -> Told<'_> {
        let on_crew = |id: &str| self.crew.members.iter().any(|m| m.id == id);
        let noted = self.crew_ui.remembered.list.all().iter();
        let noted = noted.filter(|change| on_crew(&change.member_id) && !self.stays_in_a_group(&change.from, &change.only_in));
        let learned = self.crew_ui.skills.list.changes().iter().filter(|change| on_crew(&change.member_id));
        let learned = learned.filter_map(|change| Some((change, self.came_from(change)?)));
        Told {
            noted: Noted::of(noted),
            learned: Learned::of(learned),
            moved: self.moves(),
            limited: self.crew.members.iter().filter_map(|m| self.limited(m)).collect(),
        }
    }

    /// Whether the feed still waits for the first word of the notes or the skills.
    pub(super) fn told_waits(&self) -> bool {
        !self.crew_ui.remembered.heard || self.crew_ui.skills.list.status == Skills::Loading
    }

    /// Whether what a teammate got to know at `from` is a matter of one group. The host names the
    /// groups in `only_in`; an older one does not, and then the group itself says so.
    fn stays_in_a_group(&self, from: &CrewNoteFrom, only_in: &[String]) -> bool {
        let group = from.place.as_ref().and_then(CrewPlace::group).and_then(|id| self.group_named(id));
        !only_in.is_empty() || group.is_some_and(|group| group.told_elsewhere() == Some(false))
    }

    /// Whom a skill came from. None for a change that has no row: what a person wrote, changed or
    /// deleted, and what a group keeps to itself, also when the skill is gone and nobody can say.
    fn came_from(&self, change: &CrewSkillChange) -> Option<How> {
        let is_new = change.kind == CrewSkillChangeKind::Learned;
        if !is_new && change.kind != CrewSkillChangeKind::Changed {
            return None;
        }
        let skill = self.crew_ui.skills.list.skill(&change.member_id, &change.skill_id);
        let only_in = skill.and_then(|skill| skill.only_in.as_ref()).map_or(&[][..], std::slice::from_ref);
        if self.stays_in_a_group(&change.from, only_in) {
            return None;
        }
        match change.from.by {
            CrewNoteBy::Member => {
                let there = change.from.place.as_ref().and_then(CrewPlace::group);
                let unknown = skill.is_none() && there.is_some_and(|id| self.group_named(id).is_none());
                (!unknown).then_some(How::Own)
            }
            CrewNoteBy::User if is_new => {
                let skill = skill?;
                if self.stays_in_a_group(&skill.from, &[]) {
                    return None;
                }
                if let Some(giver) = &skill.given_by {
                    return Some(How::Given(self.crew.members.iter().find(|m| m.id == *giver).map(|m| m.name.clone())));
                }
                // The words of a suggestion stay the teammate's when the person keeps it.
                (skill.from.by == CrewNoteBy::Member).then_some(How::Yes)
            }
            CrewNoteBy::User | CrewNoteBy::Unclear => None,
        }
    }

    /// Each time a teammate went on with another AI. The new chat names the one it goes on from, and
    /// the crew says that this one was the teammate's own. It began as the change was made. A new topic
    /// changes no AI.
    fn moves(&self) -> Vec<Moved> {
        let chats = self.session.chats.list().iter();
        chats
            .filter_map(|chat| {
                let before = self.crew.seat(chat.continued_from.as_deref()?).filter(|seat| seat.place == Place::Earlier && !seat.new_topic)?;
                let member = before.member?;
                let seat = self.crew.seat(&chat.session_id)?;
                let own = matches!(seat.place, Place::Personal | Place::Earlier) && seat.member.is_some_and(|m| m.id == member.id);
                let ai = self.chat_ai(&chat.session_id)?;
                let had = self.chat_ai(before.chat).filter(|had| *had != ai);
                let at = chat.created_at as i64;
                (own && at > 0).then(|| Moved { member: member.id.clone(), chat: chat.session_id.clone(), at, ai, before: had })
            })
            .collect()
    }

    /// The limit that stopped the teammate in their own chat. The host keeps no time of it, so it
    /// stands where the chat ended, and one that was not read on this device since has none. A job
    /// that a limit holds up says so in its own row.
    fn limited(&self, member: &CrewMemberView) -> Option<Limited> {
        let chat = member.chat_id.as_deref().filter(|chat| self.session.chat.loaded.contains(*chat))?;
        let last = self.session.chat.acp.messages.get(chat)?.last()?;
        let has_job = || self.jobs().any(|job| job.work.chat_id == chat && job.work.why == Some(CrewWorkWhy::AiLimit));
        if !self.stopped_by_limit(member, chat) || has_job() {
            return None;
        }
        let at = last.timestamp as i64;
        let on = self.goes_on_words(&member.name, chat);
        Some(Limited { member: member.id.clone(), chat: chat.to_owned(), at, ai: self.chat_ai(chat), on })
    }

    /// Whether the last answer of this chat ended at the limit of its AI, or waits there.
    fn stopped_by_limit(&self, member: &CrewMemberView, chat: &str) -> bool {
        let Some(session) = self.session.chat.acp.sessions.get(chat) else { return false };
        let said = session.last_error.as_ref().and_then(Option::as_deref).filter(|said| !said.is_empty());
        let (code, data) = (session.last_error_code.flatten(), session.last_error_data.as_ref().and_then(Option::as_ref));
        let failed = said.is_some_and(|said| self.member_failure(member, said, code, data) == Failure::AiLimit);
        failed || self.at_usage_limit(chat) && self.is_unanswered(chat)
    }
}
