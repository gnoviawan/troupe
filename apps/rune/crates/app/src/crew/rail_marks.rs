//! What a row of the crew list says of its member or group: how many things need you, that work
//! goes on, that something is unread, or when it last moved. An open row says it at its right
//! side. The folded rail has a dot on the face and says the rest in the hover help.

use model::chat_activity::{chat_needs_you, needs_you_label, LiveState};
use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_works_told::how_far;
use rune::{el, icon, row, text, Color, El};
use theme::icons as i;
use theme::Tokens;
use ui::base::diff_stat_counts::tabular;
use ui::type_::sans;

use super::local_time::{clock, day_date, days_from, weekday};
use super::rail::count_pill;
use super::works_today::Whose;
use crate::State;

/// The ring that keeps a dot apart from what it lies on.
const RING: f32 = 1.5;

/// What one row says.
pub(super) struct Marks {
    /// The row's key. The marks' own keys start with it.
    key: String,
    name: String,
    waiting: usize,
    working: bool,
    /// The job they go on with, and how far it is: "Five suppliers, 2 of 5".
    job: Option<String>,
    unread: bool,
    paused: bool,
    fresh: bool,
    /// When something was last said there. None for one where nothing was written, or an older host.
    at: Option<i64>,
}

impl Marks {
    pub fn of_member(s: &State, member: &CrewMemberView) -> Marks {
        let activity = &s.rail.live.activity;
        let chat = member.chat_id.as_deref();
        let record = chat.and_then(|chat| activity.get(chat));
        Marks {
            key: format!("crew-member-{}", member.id),
            name: member.name.clone(),
            waiting: member_waiting(s, member),
            working: s.member_works(member),
            job: s.job_running(Whose::Member(&member.id)).map(how_far),
            unread: record.is_some_and(|r| r.unread)
                && chat.is_some_and(|chat| !s.viewing().contains(chat)),
            paused: is_paused(s, member),
            fresh: just_hired(s, member),
            at: written_at(s, member).max(chat.and_then(|chat| s.rail.live.answered_at.get(chat)).copied()),
        }
    }

    /// The same for a group. An older host does not say how far one was read, and then it is never
    /// called unread.
    pub fn of_group(s: &State, group: &CrewGroupView) -> Marks {
        let rooms = &s.crew_ui.rooms;
        Marks {
            key: format!("crew-rail-group-{}", group.id),
            name: group.name.clone(),
            waiting: s.group_waiting(&group.id),
            working: s.group_works(&group.id),
            job: s.job_running(Whose::Group(&group.id)).map(how_far),
            unread: s.group_unread(&group.id),
            paused: false,
            fresh: false,
            at: rooms.last_at(&group.id),
        }
    }

    /// The weight of the row's name: heavier while something in it is unread.
    pub fn weight(&self) -> f32 {
        if self.unread {
            600.0
        } else {
            500.0
        }
    }

    /// The row's name for a reader: "Mia, 1 needs you".
    pub fn label(&self) -> String {
        self.said(", ")
    }

    /// The hover help of a folded row: "Mia · 1 needs you".
    pub fn help(&self) -> String {
        self.said(" · ")
    }

    /// An open row, whose hover help says what the spinner on it stands for.
    pub fn explained(&self, row: El) -> El {
        match &self.job {
            Some(job) => row.help(job.clone()).help_side(rune::Side::Right),
            None => row,
        }
    }

    fn said(&self, between: &str) -> String {
        let mut parts = vec![self.name.clone()];
        if self.paused {
            parts.push("paused".into());
        }
        if self.waiting > 0 {
            parts.push(needs_you_label(self.waiting));
        }
        match &self.job {
            Some(job) => parts.push(format!("working on {job}")),
            None if self.working => parts.push("working".into()),
            None => {}
        }
        if self.unread {
            parts.push("unread".into());
        }
        parts.join(between)
    }

    /// The moon beside the name of a paused member. The right side stays free for what waits.
    pub fn moon(&self, t: &Tokens) -> Option<El> {
        self.paused.then(|| {
            row()
                .key(format!("{}-paused", self.key))
                .role("img")
                .label("Paused")
                .shrink_by(0.0)
                .child(
                    icon(&i::MOON, 12.0)
                        .color(t.colors.muted_foreground)
                        .a11y_hidden(),
                )
        })
    }

    /// The right side of an open row: the first of these that is true.
    pub fn trail(&self, t: &Tokens, phone: bool) -> Option<El> {
        let words = |what: &str, size: f32, key: &str| {
            text(what.to_owned())
                .key(format!("{}-{key}", self.key))
                .font(tabular(sans(size, 400.0, 16.0)))
                .color(t.colors.muted_foreground)
                .single_line()
        };
        let mark = if self.waiting > 0 {
            count_pill(t, self.waiting, &format!("{}-count", self.key), phone)
        } else if self.working {
            self.spinner(t, 12.0)
        } else if self.unread {
            ui::shell::rail_chat_trail(t, LiveState::Done, "", false).key(format!("{}-unread", self.key))
        } else if self.fresh {
            words("New", if phone { 15.0 } else { 12.0 }, "new")
        } else {
            let at = moved(self.at?, crate::ids::now_ms() as i64);
            words(&at, if phone { 13.0 } else { 12.0 }, "time")
        };
        Some(mark.shrink_by(0.0))
    }

    fn spinner(&self, t: &Tokens, size: f32) -> El {
        ui::Spinner::new()
            .size(size)
            .label(format!("{} is working", self.name))
            .build(t.colors.muted_foreground, false)
            .key(format!("{}-busy", self.key))
    }

    /// `face`, `side` wide, as the folded rail shows it: with a dot at its top right for what
    /// [`Marks::trail`] would say. Not the time, and a member who is paused sleeps.
    pub fn on_face(&self, t: &Tokens, face: El, side: f32) -> El {
        let ground = t.colors.rail_ground;
        let mark = if self.waiting > 0 {
            Some(dot(t.colors.warning, ground, side).key(format!("{}-dot", self.key)))
        } else if self.working {
            Some(
                corner(side, 13.0)
                    .center()
                    .fill(ground)
                    .child(self.spinner(t, 10.0)),
            )
        } else if self.unread {
            Some(dot(t.colors.primary, ground, side).key(format!("{}-dot", self.key)))
        } else {
            None
        };
        el().size(side, side)
            .shrink_by(0.0)
            .child(face)
            .children(mark)
    }
}

/// A round place `size` wide on the top right corner of something `side` wide.
fn corner(side: f32, size: f32) -> El {
    row()
        .absolute(side - size + 2.0, -2.0)
        .size(size, size)
        .radius(size / 2.0)
}

/// The 8 px dot on the corner of a face or a glyph `side` wide, ringed in the colour under it.
pub(super) fn dot(fill: Color, ground: Color, side: f32) -> El {
    corner(side, 8.0 + 2.0 * RING)
        .fill(fill)
        .border(RING, ground)
        .a11y_hidden()
}

/// When somebody last wrote in a member's own chat, as the chat list has it: while an answer is
/// written, and until the list is read again, that is when its turn began. The host opens a chat with both times the same,
/// so a later one means that somebody wrote.
pub(super) fn written_at(s: &State, member: &CrewMemberView) -> Option<i64> {
    let chat = s.session.chats.get(member.chat_id.as_deref()?)?;
    (chat.last_activity_at > chat.created_at).then_some(chat.last_activity_at as i64)
}

/// Hired today, and nobody wrote in their chat yet. The host forgets that a turn ended once it was
/// read, so the times of the chat say it too.
pub(super) fn unmet(s: &State, member: &CrewMemberView) -> bool {
    let now = crate::ids::now_ms() as u64;
    written_at(s, member).is_none() && model::crew_intro::is_new(member, &s.rail.live.activity, now)
}

/// Whether a member is called new: unmet, and not paused.
pub(super) fn just_hired(s: &State, member: &CrewMemberView) -> bool {
    !is_paused(s, member) && unmet(s, member)
}

/// Whether a member is paused, alone or with the whole crew.
pub(super) fn is_paused(s: &State, member: &CrewMemberView) -> bool {
    member.paused || s.crew.paused_at(crate::ids::now_ms() as u64)
}

/// When a chat last moved: "10:10" today, "Fri" in the week before, then "19 Dec".
fn moved(at: i64, now: i64) -> String {
    match days_from(at, now) {
        0.. => clock(at),
        -6..=-1 => weekday(at).chars().take(3).collect(),
        _ => day_date(at),
    }
}

/// This member's share of [`super::today::things_waiting`]: their requests, the jobs that stand
/// still, plus their home chat when it needs the user for something else. The same for their chats
/// that no list has: the home chat says where those are.
pub(super) fn member_waiting(s: &State, member: &CrewMemberView) -> usize {
    let approvals = &s.crew_ui.approvals;
    let asked = approvals
        .pending()
        .filter(|r| s.asks_in_own_chat(r, member))
        .count();
    let chat = member.chat_id.as_deref().is_some_and(|chat| {
        !approvals.pending().any(|r| r.session_id == chat)
            && s.rail
                .live
                .activity
                .get(chat)
                .is_some_and(|record| chat_needs_you(Some(record), None))
    });
    asked + usize::from(chat) + s.waiting_apart(&member.id) + s.jobs_waiting(Some(Whose::Member(&member.id)))
}
