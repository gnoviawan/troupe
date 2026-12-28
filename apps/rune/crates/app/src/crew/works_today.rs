//! The jobs that teammates go on with, in the places that tell of them in one line: Today, the marks
//! of the rail and Activity. A job stands once in each, whatever its rounds do: what would say the
//! same beside it, such as its chat at work or a part it handed on, is left out.

use std::collections::BTreeSet;

use model::crew::{CrewMemberView, TodayRow};
use model::crew_activity::{self as activity, Row};
use model::crew_groups::CrewGroupView;
use model::crew_rooms::TurnState;
use model::crew_works::{self as works, About};
use model::crew_works_told::{self as told, Stand};
use troupe_protocol::ws::{CrewWork, CrewWorkWhy as Why};

use super::handoffs::Of;
use super::routine_parts::held;
use super::{today, works_card};
use crate::State;
use crate::ids::now_ms;

/// A job of somebody on the crew, and where it stands now.
#[derive(Clone, Copy)]
pub(super) struct Job<'a> {
    pub work: &'a CrewWork,
    pub member: &'a CrewMemberView,
    /// The group it is for. Without one it is in the teammate's own chat.
    pub group: Option<&'a CrewGroupView>,
    pub stand: Stand,
}

/// Whose row a job is counted on: a group has its own, so the teammate's does not say it too.
#[derive(Clone, Copy)]
pub(super) enum Whose<'a> {
    Member(&'a str),
    Group(&'a str),
}

impl Job<'_> {
    fn belongs_to(&self, whose: Whose<'_>) -> bool {
        match whose {
            Whose::Member(id) => self.group.is_none() && self.member.id == id,
            Whose::Group(id) => self.group.is_some_and(|group| group.id == id),
        }
    }

    /// Whether another row that tells of its beginning or of its parts would say the same again.
    pub fn speaks_for_its_rounds(&self) -> bool {
        !matches!(self.stand, Stand::Quiet | Stand::Left)
    }

    /// Why it stands where it does, in the words of its card.
    pub fn line(&self, s: &State) -> String {
        let now = now_ms() as i64;
        let next = self.work.next_at.map(|at| works_card::when(told::ms(at), now));
        let ai = works_card::ai_name(s, self.member);
        let paused = held(s, &self.member.id, now);
        let about = About { name: &self.member.name, ai: ai.as_deref(), paused, now, next: next.as_deref() };
        let words = if self.stand == Stand::NeedsYou { told::reason(self.work, &about) } else { works::line(self.work, &about) };
        // Its row says already that it is done.
        let rest = words.strip_prefix("Done, ").or_else(|| words.strip_prefix("Done. "));
        rest.filter(|_| self.stand == Stand::Done).map(str::to_owned).unwrap_or(words)
    }
}

/// "Working now": the jobs, and the chats at work that are no part of one.
pub(super) struct Working<'a> {
    pub jobs: Vec<Job<'a>>,
    pub chats: Vec<TodayRow<'a>>,
}

impl Working<'_> {
    pub fn len(&self) -> usize {
        self.jobs.len() + self.chats.len()
    }
}

pub(super) fn working(s: &State) -> Working<'_> {
    let mut chats = today::board(s).working;
    let mut jobs = s.jobs();
    jobs.retain(|job| {
        if job.stand != Stand::Works {
            return false;
        }
        let its = s.chats_of(job.work);
        chats.retain(|row| !its.contains(row.session_id));
        // While all it can do is wait for the person, "Needs you" has it.
        let waits = |chat: &&str| s.chat_waiting(chat) > 0;
        its.iter().any(|chat| s.busy_in(chat) && !waits(chat)) || !its.iter().any(waits)
    });
    Working { jobs, chats }
}

impl State {
    /// Whether the page on screen has a place that tells of jobs: Crew, or Code beside its Crew
    /// section. Each of those leads to the card.
    pub(super) fn jobs_on_page(&self) -> bool {
        self.in_crew() || !self.crew.members.is_empty()
    }

    /// The jobs of everybody on the crew, the oldest first.
    pub(super) fn jobs(&self) -> Vec<Job<'_>> {
        let now = now_ms() as i64;
        let all = self.crew_ui.works.list.all().iter();
        all.filter_map(|work| {
            let member = self.crew.members.iter().find(|m| m.id == work.member_id)?;
            let group = match &work.group_id {
                Some(id) => Some(self.group_named(id)?),
                None => None,
            };
            let stand = match told::stand(work, held(self, &member.id, now), now) {
                // The person has answered, and the teammate reads it.
                Stand::NeedsYou if work.why == Some(Why::Asks) && self.busy_in(&work.chat_id) => Stand::Works,
                stand => stand,
            };
            Some(Job { work, member, group, stand })
        })
        .collect()
    }

    /// How many jobs stand still until the person answers on their cards. One whose round asks for
    /// something is not among them: that request is counted already.
    pub(super) fn jobs_waiting(&self, whose: Option<Whose<'_>>) -> usize {
        let ours = |job: &&Job<'_>| job.stand == Stand::NeedsYou && whose.is_none_or(|whose| job.belongs_to(whose));
        self.jobs().iter().filter(ours).count()
    }

    pub(super) fn job_running(&self, whose: Whose<'_>) -> Option<&CrewWork> {
        self.jobs().into_iter().find(|job| job.stand == Stand::Works && job.belongs_to(whose)).map(|job| job.work)
    }

    /// Whether a teammate is at work outside the groups. Between two rounds of a job they still are.
    pub(super) fn member_works(&self, member: &CrewMemberView) -> bool {
        member.chat_id.as_deref().is_some_and(|chat| self.busy_in(chat))
            || self.works_apart(&member.id)
            || self.job_running(Whose::Member(&member.id)).is_some()
    }

    /// The same for a group.
    pub(super) fn group_works(&self, group: &str) -> bool {
        self.crew_ui.rooms.running(group) > 0 || self.job_running(Whose::Group(group)).is_some()
    }

    /// The chats where a job is at work: its own, and those of the parts it handed on that run now.
    fn chats_of<'a>(&'a self, work: &'a CrewWork) -> BTreeSet<&'a str> {
        let turns = self.crew_ui.hand_offs.rows(&Of::Everyone);
        let parts = told::handed_on(turns, work);
        let run = turns.iter().filter(|turn| turn.state == TurnState::Running && parts.contains(turn.id.as_str()));
        run.filter_map(|turn| turn.chat_id.as_deref()).chain([work.chat_id.as_str()]).collect()
    }

    /// Open the chat with the card of a job, at the answer it stands under.
    pub(super) fn open_job(&mut self, id: &str) {
        let Some(work) = self.crew_ui.works.list.get(id) else { return };
        // A group finds its turns by their own ids, and a teammate's chat by the chat's.
        let of_group = work.turn_id.strip_prefix("crew-").filter(|_| work.group_id.is_some());
        let (chat, turn) = (work.chat_id.clone(), of_group.unwrap_or(&work.turn_id).to_owned());
        if self.open_chat_in_place(&chat) {
            self.jump_to_turn(Some(turn));
        }
    }

    /// The rows of Activity with a row for each job, and without those its rounds would add.
    pub(super) fn activity_with_jobs<'a>(&'a self, rows: Vec<Row<'a>>, now: i64, whose: Option<&str>) -> Vec<Row<'a>> {
        let ours = self.jobs().into_iter().filter(|job| whose.is_none_or(|id| job.member.id == id));
        let jobs: Vec<(&CrewWork, Stand)> = ours.map(|job| (job.work, job.stand)).collect();
        activity::with_jobs(rows, &jobs, self.crew_ui.hand_offs.rows(&Of::Everyone), now)
    }
}
