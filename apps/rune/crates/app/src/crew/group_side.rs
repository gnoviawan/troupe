//! "About this group" beside the conversation, on a wide window: who is in it and who answers.
//! Everything else about the group is on its settings page.

use model::crew::CrewMemberView;
use model::crew_groups::{Change, CrewGroupView};
use model::crew_hearing::leads_note;
use model::crew_rooms::TurnState;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_parts::{ANSWERS as WHO_ANSWERS, ANSWERS_NOTE, Answerers, At, LEAD as WHO_LEADS};
use super::group_settings::{add_menu, can_add};
use super::group_turn::deciding;
use super::groups::{ADD, ANSWERS, LEAD};
use super::page::Page;
use super::routine_parts::FADE;
use super::routines::here;
use crate::State;

const WIDTH: f32 = 300.0;
/// A narrower window keeps its room for the conversation.
const WIDE: f32 = 1100.0;
const ADD_BUTTON: &str = "crew-group-side-add";
/// The side of the button that hides and shows the panel, and its distance from the page's edge:
/// it stays under the pointer when the panel goes.
const TOGGLE: f32 = 28.0;
pub(super) const TOGGLE_INSET: f32 = 8.0;

/// Where "About this group" is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Open,
    /// The user closed it on this device.
    Closed,
    /// A phone, a narrow window, or two groups side by side in Code: its menus are one of each.
    NoRoom,
}

/// Simple and Detailed have the same panel: reading more or less never moves the conversation.
pub(super) fn panel(s: &State, phone: bool) -> Panel {
    let record = &s.layout.record;
    let rail = if record.rail_expanded { record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    if phone || s.groups_on_screen().len() > 1 || s.crew_ui.pane_width.get() + rail < WIDE {
        Panel::NoRoom
    } else if s.crew.group_panel_closed {
        Panel::Closed
    } else {
        Panel::Open
    }
}

/// The one button that closes the panel and brings it back.
pub(super) fn toggle(t: &'static Tokens, open: bool) -> El {
    let words = if open { "Hide About this group" } else { "Show About this group" };
    Button::icon_only(&i::PANEL_RIGHT, words, ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .min_w(TOGGLE)
        .min_h(TOGGLE)
        .shrink_by(0.0)
        .key("crew-group-panel")
        .expanded(open)
        .on_press(move |s: &mut State| s.show_group_panel(!open))
}

/// `page` with the panel beside it.
pub(super) fn beside(page: Page, s: &State, t: &'static Tokens, group: &CrewGroupView, layer: &mut Vec<El>) -> Page {
    let c = &t.colors;
    let off = s.groups_locked().is_some() || s.group_deleting(&group.id);
    let heading = text("About this group")
        .font(sans(12.0, 500.0, 16.0))
        .color(c.foreground)
        .role("heading")
        .single_line()
        .truncate()
        .grow(1.0)
        .min_w(0.0);
    let title = row()
        .key("crew-group-side-title")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .pl(16.0)
        .pr(TOGGLE_INSET)
        // The button is pressed from 8 points around what is drawn.
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        // In Code this row is not the window's top.
        .child(if s.in_crew() { heading.window_drag() } else { heading })
        .child(toggle(t, true));
    let people = group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id));
    let add = (!off && can_add(s, group)).then(|| {
        add_menu(s, t, group, false, ADD_BUTTON, layer);
        Button::icon_only(&i::USER_PLUS, "Add someone", ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .rest_ink(c.muted_foreground)
            .build(t)
            .min_w(TOGGLE)
            .min_h(TOGGLE)
            .key(ADD_BUTTON)
            .on_press(|s: &mut State| s.overlays.open(ADD))
    });
    let members = section(t, "crew-group-side-members", "Who's in it", add, true)
        .child(col().key("people").w_full().px(8.0).gap(2.0).children(people.map(|m| member(s, t, group, m))));

    let who = Answerers::of(s, &group.members, group.who_answers(), group.lead.as_ref());
    let at = |menu, key| At { menu, key, locked: off, phone: false };
    let id = group.id.clone();
    let answers = who.pick(s, t, at(ANSWERS, "crew-group-side-answers"), layer, move |s, answers| {
        s.change_group(&id, Change::Answers(answers));
    });
    let id = group.id.clone();
    let lead = who.pick_lead(s, t, at(LEAD, "crew-group-side-lead"), layer, move |s, lead| {
        s.change_group(&id, Change::Lead(Some(lead)));
    });
    let small = |words: String| text(words).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground);
    let answers = col()
        .key("answers")
        .w_full()
        .px(16.0)
        .gap(8.0)
        .items_start()
        .child(answers.max_w(WIDTH - 32.0))
        .child(small(format!("{ANSWERS_NOTE}.\n{}", who.note())).wrap())
        .children(lead.map(|lead| {
            row().key("lead").w_full().gap(8.0).items_center().child(small(WHO_LEADS.to_owned()).single_line().shrink_by(0.0)).child(lead)
        }));

    let routines = here::side(s, t, group).map(|(add, rows)| section(t, "crew-group-side-routines", here::TITLE, add, false).child(rows));
    let read = col()
        .key("crew-group-side-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(members)
        .child(section(t, "crew-group-side-answers-section", WHO_ANSWERS, None, false).child(answers))
        .children(routines)
        .thin_bar(t);
    // The way to the rest keeps its place at the foot when the routines come in.
    let body = col().key("crew-group-side-all").w_full().grow(1.0).min_h(0.0).child(read).child(more(t, group));
    let column = col()
        .key("crew-group-side")
        .role("complementary")
        .label("About this group")
        .w(WIDTH)
        .h_full()
        .border_sides([0.0, 0.0, 0.0, 1.0], c.border);
    page.side(column, title, body)
}

fn section(t: &Tokens, key: &str, name: &str, end: Option<El>, first: bool) -> El {
    let c = &t.colors;
    let name = text(name.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).role("heading").grow(1.0).min_w(0.0);
    let heading = row().key("heading").w_full().min_h(TOGGLE).pl(16.0).pr(TOGGLE_INSET).items_center().child(name).children(end);
    let out = col().key(key.to_owned()).w_full().pt(8.0).pb(14.0).gap(2.0).items_start().child(heading);
    if first { out } else { out.border_sides([1.0, 0.0, 0.0, 0.0], c.border) }
}

/// The way to the rest: the name, what everyone here knows, when the user is asked, Archive.
fn more(t: &Tokens, group: &CrewGroupView) -> El {
    let c = &t.colors;
    let id = group.id.clone();
    let words = text("More about this group").font(sans(12.0, 400.0, 16.0)).color(c.foreground).grow(1.0).min_w(0.0);
    let open = row()
        .key("crew-group-about")
        .role("button")
        .label("More about this group")
        .w_full()
        .min_h(36.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(words)
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(move |s: &mut State| s.open_group_about(&id));
    col().key("crew-group-side-more").w_full().padding(8.0).border_sides([1.0, 0.0, 0.0, 0.0], c.border).child(open)
}

/// What a member does in this group, from the turns the plan card's rows are made of. Their own chat
/// knows nothing of it.
#[derive(Default)]
struct Here {
    works: bool,
    /// The turns that wait for the person, without those that ran in the member's own chat, which
    /// counts them itself.
    waiting: usize,
}

impl Here {
    fn of(s: &State, group: &CrewGroupView, m: &CrewMemberView) -> Self {
        let Some(room) = s.crew_ui.rooms.group(&group.id) else { return Self::default() };
        let mut here = Self::default();
        for turn in room.room.turns().filter(|turn| turn.member_id == m.id) {
            if s.turn_needs(turn) {
                here.waiting += usize::from(turn.chat_id != m.chat_id);
            } else {
                here.works |= turn.state == TurnState::Running && !deciding::only_reads(s, room, turn);
            }
        }
        here
    }
}

/// A face, the name and the job, then what the member waits for or that they work.
fn member(s: &State, t: &'static Tokens, group: &CrewGroupView, m: &CrewMemberView) -> El {
    let c = &t.colors;
    let leads = group.lead.as_ref() == Some(&m.id);
    let under = if leads { format!("Leads · {}", leads_note(group.who_answers()).to_lowercase()) } else { m.job.clone() };
    let line = |words: String, ink: rune::Color| {
        text(words).font(sans(12.0, 400.0, 16.0)).color(ink).single_line().truncate_fade_width(FADE)
    };
    let here = Here::of(s, group, m);
    let waiting = super::rail::member_waiting(s, m) + here.waiting;
    let busy = here.works || s.member_works(m);
    let badge = if m.paused {
        Some(line("Paused".to_owned(), c.muted_foreground))
    } else if waiting > 0 {
        Some(super::rail::count_pill(t, waiting, &format!("crew-group-side-member-{}-count", m.id), false))
    } else {
        busy.then(|| {
            ui::Spinner::new()
                .size(12.0)
                .label(format!("{} is working", m.name))
                .build(c.muted_foreground, false)
                .key(format!("crew-group-side-member-{}-busy", m.id))
        })
    };
    let id = m.id.clone();
    row()
        .key(format!("crew-group-side-member-{}", m.id))
        .role("button")
        .label(format!("Open {}'s chat", m.name))
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(super::member_view::avatar_on_page(s, m, 28.0, ui::crew_face::Motion::Still))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(line(m.name.clone(), c.foreground))
                .children((!under.is_empty()).then(|| line(under, c.muted_foreground))),
        )
        .children(badge)
        .on_press(move |s: &mut State| s.open_member_here(&id))
}
