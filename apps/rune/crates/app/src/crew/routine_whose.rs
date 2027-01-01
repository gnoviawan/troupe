//! Whose a routine is, for everything that shows one: the teammate or the group, its face, who
//! answers there, and why it would do nothing.

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_routines::{CrewRoutine, RoutineRun, Who, Whose};
use rune::{Color, El};
use theme::Tokens;
use ui::ButtonVariant;

use super::RunsOf;
use crate::State;
use crate::crew::activity_state::answer_of;
use crate::crew::schedule::small;
use crate::crew::{group_faces, member_view, routine_parts};
use crate::ids::now_ms;

/// The teammate or the group a routine or a run belongs to, as the crew has them now.
#[derive(Clone, Copy)]
pub(crate) enum Owner<'a> {
    Member(&'a CrewMemberView),
    Group(&'a CrewGroupView),
}

impl<'a> From<&'a CrewMemberView> for Owner<'a> {
    fn from(member: &'a CrewMemberView) -> Self {
        Owner::Member(member)
    }
}

impl<'a> From<&'a CrewGroupView> for Owner<'a> {
    fn from(group: &'a CrewGroupView) -> Self {
        Owner::Group(group)
    }
}

impl<'a> Owner<'a> {
    /// None for somebody who left, and for a group that is gone.
    pub(crate) fn of(s: &'a State, whose: &Whose) -> Option<Self> {
        match whose {
            Whose::Member(id) => s.crew.members.iter().find(|m| m.id == *id).map(Owner::Member),
            Whose::Group(id) => s.crew.groups.iter().find(|group| group.id == *id).map(Owner::Group),
        }
    }

    pub(crate) fn name(self) -> &'a str {
        match self {
            Owner::Member(member) => &member.name,
            Owner::Group(group) => &group.name,
        }
    }

    /// The same teammate, or the same group.
    pub(crate) fn is(self, other: Self) -> bool {
        match (self, other) {
            (Owner::Member(one), Owner::Member(two)) => one.id == two.id,
            (Owner::Group(one), Owner::Group(two)) => one.id == two.id,
            _ => false,
        }
    }

    pub(crate) fn group(self) -> Option<&'a CrewGroupView> {
        match self {
            Owner::Group(group) => Some(group),
            Owner::Member(_) => None,
        }
    }

    /// One face, or the two of a group in the same space. `ground` is what they stand on.
    pub(crate) fn face(self, s: &State, side: f32, ground: Color) -> El {
        match self {
            Owner::Member(member) => member_view::avatar(s, member, side, ui::crew_face::Motion::Still),
            Owner::Group(group) => group_faces::faces(s, group, side, ground),
        }
    }

    /// The list its runs are in. A group has no page with a list of its own: its routines stand on
    /// Schedule, which reads everyone's.
    pub(crate) fn runs(self) -> RunsOf {
        match self {
            Owner::Member(member) => RunsOf::Member(member.id.clone()),
            Owner::Group(_) => RunsOf::Week,
        }
    }
}

/// Whom the words about `run` speak of. `home` is what its teammate or its group is called. Who worked
/// in a group is known from the conversation, or from the chat it was in.
pub(crate) fn who_ran<'a>(s: &'a State, home: &'a str, run: &RoutineRun) -> Who<'a> {
    let Some(group) = run.whose.group() else { return Who::Member(home) };
    let answered = || {
        let room = &s.crew_ui.rooms.group(group)?.room;
        Some(room.turn(answer_of(room, &run.run_id)?)?.member_name.as_str())
    };
    let worked = || s.crew.seat(run.chat_id.as_deref()?)?.name;
    let member = answered().or_else(worked).filter(|name| !name.trim().is_empty());
    Who::Group { group: home, member }
}

/// The teammate who answers: the member it belongs to, or in a group the one picked for it, else the
/// group's leader. None when that one left the group or the crew. Nobody else is picked silently.
pub(crate) fn answers<'a>(s: &'a State, routine: &CrewRoutine) -> Option<&'a CrewMemberView> {
    match Owner::of(s, &routine.whose)? {
        Owner::Member(member) => Some(member),
        Owner::Group(group) => who_answers(s, group, routine.answers.as_ref()),
    }
}

/// [`answers`] in `group`, for a routine that names `picked` or leaves it to the leader.
pub(crate) fn who_answers<'a>(s: &'a State, group: &CrewGroupView, picked: Option<&String>) -> Option<&'a CrewMemberView> {
    let id = picked.or(group.lead.as_ref())?;
    s.crew.members.iter().find(|m| m.id == *id && group.members.contains(id))
}

/// Why a routine that is on does nothing at some moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Still {
    /// Its group is archived.
    Archived,
    /// Nobody answers in its group.
    Nobody,
    /// The one who answers is paused.
    Paused(String),
    /// The whole crew is.
    Crew,
}

impl Still {
    /// At the end of a row.
    pub(crate) fn short(&self) -> &'static str {
        match self {
            Still::Nobody => "Nobody answers",
            Still::Archived | Still::Paused(_) | Still::Crew => "Paused",
        }
    }

    /// After how it went last: "Ran 08:05 · Leo is paused".
    pub(crate) fn words(&self) -> String {
        match self {
            Still::Archived => "the group is archived".to_owned(),
            Still::Nobody => "nobody answers".to_owned(),
            Still::Paused(name) => format!("{name} is paused"),
            Still::Crew => "your crew is paused".to_owned(),
        }
    }
}

/// None when it would run at `at`, and for a routine whose teammate or group is gone.
pub(crate) fn still(s: &State, routine: &CrewRoutine, at: i64) -> Option<Still> {
    if Owner::of(s, &routine.whose)?.group().is_some_and(|group| group.archived) {
        return Some(Still::Archived);
    }
    match answers(s, routine) {
        None => Some(Still::Nobody),
        Some(who) if who.paused => Some(Still::Paused(who.name.clone())),
        Some(who) => routine_parts::held(s, &who.id, at).then_some(Still::Crew),
    }
}

/// Whether nothing of it happens at `at`.
pub(crate) fn held(s: &State, routine: &CrewRoutine, at: i64) -> bool {
    Owner::of(s, &routine.whose).is_none() || still(s, routine, at).is_some()
}

/// Whether it is on and stops at every slot, because nobody answers in its group any more.
pub(crate) fn nobody(s: &State, routine: &CrewRoutine) -> bool {
    let now = now_ms() as i64;
    routine.enabled && !routine.proposed && !routine.spent(now) && still(s, routine, now) == Some(Still::Nobody)
}

/// **Edit** beside "Nobody answers", where a teammate can be picked.
pub(crate) fn pick_button(s: &State, t: &'static Tokens, routine: &CrewRoutine, key: String, phone: bool) -> Option<El> {
    if s.routines_locked() || !nobody(s, routine) {
        return None;
    }
    let id = routine.id.clone();
    let out = small(t, "Edit", ButtonVariant::Secondary, phone).label(format!("Edit: {}", routine.name)).key(key);
    Some(out.on_press(move |s: &mut State| s.edit_routine(&id)))
}
