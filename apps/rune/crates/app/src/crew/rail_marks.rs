//! What a row of the crew list says of its member or group: how many things need you, that work
//! goes on, that something is unread, or when it last moved. An open row says it at its right
//! side. The folded rail has a dot on the face and says the rest in the hover help.

use model::chat_activity::{chat_needs_you, needs_you_label, LiveState};
use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_requests::ApprovalRequest;
use rune::{el, icon, row, text, Color, El};
use theme::icons as i;
use theme::Tokens;
use ui::base::diff_stat_counts::tabular;
use ui::type_::sans;

use super::local_time::{clock, day_date, days_from, weekday};
use super::rail::count_pill;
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
    unread: bool,
    paused: bool,
    fresh: bool,
    /// When the chat last moved. None for one where nothing was written, or an older host.
    at: Option<i64>,
}

impl Marks {
    pub fn of_member(s: &State, member: &CrewMemberView) -> Marks {
        let now = crate::ids::now_ms();
        let activity = &s.rail.live.activity;
        let chat = member.chat_id.as_deref();
        let record = chat.and_then(|chat| activity.get(chat));
        let paused = is_paused(s, member);
        Marks {
            key: format!("crew-member-{}", member.id),
            name: member.name.clone(),
            waiting: member_waiting(s, member),
            working: record.is_some_and(|r| r.busy),
            unread: record.is_some_and(|r| r.unread)
                && chat.is_some_and(|chat| !s.viewing().contains(chat)),
            paused,
            fresh: !paused && model::crew_intro::is_new(member, activity, now as u64),
            // The host opens a chat with both times the same, so a later one means that somebody wrote.
            at: chat
                .and_then(|chat| s.session.chats.get(chat))
                .filter(|chat| chat.last_activity_at > chat.created_at)
                .map(|chat| chat.last_activity_at as i64),
        }
    }

    /// The host keeps no "read up to here" for a group, so a group is never called unread. The dot
    /// has its place in [`Marks::trail`] for when it does.
    pub fn of_group(s: &State, group: &CrewGroupView) -> Marks {
        let rooms = &s.crew_ui.rooms;
        Marks {
            key: format!("crew-rail-group-{}", group.id),
            name: group.name.clone(),
            waiting: s.group_waiting(&group.id),
            working: rooms.running(&group.id) > 0,
            unread: false,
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

    fn said(&self, between: &str) -> String {
        let mut parts = vec![self.name.clone()];
        if self.paused {
            parts.push("paused".into());
        }
        if self.waiting > 0 {
            parts.push(needs_you_label(self.waiting));
        }
        if self.working {
            parts.push("working".into());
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
            ui::shell::rail_chat_trail(t, LiveState::Done, "").key(format!("{}-unread", self.key))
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

/// This member's share of [`super::today::things_waiting`]: their requests, plus their home
/// chat when it needs the user for something else.
pub(super) fn member_waiting(s: &State, member: &CrewMemberView) -> usize {
    let approvals = &s.crew_ui.approvals;
    let asked = approvals
        .pending()
        .filter(|r| s.crew_approval_member(r).is_some_and(|m| m.id == member.id))
        .count();
    let chat = member.chat_id.as_deref().is_some_and(|chat| {
        !approvals.pending().any(|r| r.session_id == chat)
            && s.rail
                .live
                .activity
                .get(chat)
                .is_some_and(|record| chat_needs_you(Some(record), None))
    });
    asked + usize::from(chat)
}

impl State {
    /// How many things in a group wait for the user.
    pub(super) fn group_waiting(&self, id: &str) -> usize {
        let Some(group) = self.crew.groups.iter().find(|group| group.id == id) else {
            return 0;
        };
        let rooms = &self.crew_ui.rooms;
        match rooms.group(id).filter(|_| rooms.follows(id)) {
            Some(shown) => {
                shown
                    .room
                    .turns()
                    .filter(|turn| self.turn_needs(turn))
                    .count()
                    + self.stray_requests(group).count()
            }
            // What is read of the others can be old. The requests are not.
            None => {
                let pending = self.crew_ui.approvals.pending();
                pending
                    .filter(|r| self.request_group(r).as_deref() == Some(id))
                    .count()
            }
        }
    }

    /// The group whose turn made a request, as far as this window knows. The host says the turn
    /// and not the group.
    pub(super) fn request_group(&self, request: &ApprovalRequest) -> Option<String> {
        let turn = request.turn_id.as_deref()?.strip_prefix("crew-")?;
        if let Some(id) = self.crew_ui.rooms.group_of(turn) {
            return Some(id.to_owned());
        }
        let hand_offs = &self.crew_ui.hand_offs;
        if let Some(listed) = hand_offs.group_of(turn) {
            return listed.map(str::to_owned);
        }
        // Every hand-off is known and this turn is none, so somebody wrote it in a group.
        let member = self
            .crew_approval_member(request)
            .filter(|_| hand_offs.complete())?;
        let mut theirs = self
            .crew
            .groups
            .iter()
            .filter(|group| group.members.contains(&member.id));
        theirs
            .next()
            .filter(|_| theirs.next().is_none())
            .map(|group| group.id.clone())
    }
}
