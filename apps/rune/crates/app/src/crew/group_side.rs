//! "About this group" beside the conversation, on a wide window: who is in it and how it works.
//! Everything else about the group is on its settings page.

use model::crew::CrewMemberView;
use model::crew_groups::{Change, CrewGroupView, MIN_HOPS};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_parts::{ACTS as BEFORE_ACTS, ANSWERS as WHO_ANSWERS, Answerers, hop_labels, short_notes};
use super::groups::{ADD, ANSWERS};
use super::page::Page;
use super::routine_parts::{FADE, choices, picker};
use crate::State;

/// Overlay keys of the panel's own menus. Who answers shares the settings page's.
pub(super) const ACTS: &str = "crew-group-side-acts";
pub(super) const HOPS: &str = "crew-group-side-hops";

const WIDTH: f32 = 300.0;
/// A narrower window keeps its room for the conversation.
const WIDE: f32 = 1100.0;
const HOPS_NAME: &str = "Hand-offs before asking you";

/// Whether the panel shows. The rail and the page share the window. Detailed takes the whole
/// page, as the design does. Its menus are one of each, so two groups side by side in Code have
/// none.
pub(super) fn fits(s: &State, phone: bool) -> bool {
    let record = &s.layout.record;
    let rail = if record.rail_expanded { record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    !phone && !s.crew.detailed && s.groups_on_screen().len() < 2 && s.crew_ui.pane_width.get() + rail >= WIDE
}

/// `page` with the panel beside it.
pub(super) fn beside(page: Page, s: &State, t: &'static Tokens, group: &CrewGroupView, layer: &mut Vec<El>) -> Page {
    let c = &t.colors;
    let off = s.groups_locked().is_some() || s.group_deleting(&group.id);
    let about = group.id.clone();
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
        .pr(8.0)
        // The settings button is pressed from 8 points around what is drawn.
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        // In Code this row is not the window's top.
        .child(if s.in_crew() { heading.window_drag() } else { heading })
        .child(
            Button::icon_only(&i::SETTINGS, "Group settings", ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .rest_ink(c.muted_foreground)
                .build(t)
                .min_w(28.0)
                .min_h(28.0)
                .shrink_by(0.0)
                .key("crew-group-about")
                .on_press(move |s: &mut State| s.open_group_about(&about)),
        );
    let people = group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id));
    let adding = group.id.clone();
    let add = Button::icon_only(&i::USER_PLUS, "Add someone", ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .rest_ink(c.muted_foreground)
        .disabled(off)
        .build(t)
        .key("crew-group-side-add")
        .on_press(move |s: &mut State| {
            s.open_group_about(&adding);
            s.overlays.open(ADD);
        });
    let members = section(t, "crew-group-side-members", "Members", Some(add), true)
        .children(people.map(|m| member(s, t, group, m)).collect::<Vec<_>>());

    let who = Answerers::of(s, &group.members, group.lead.as_ref());
    let (id, ids) = (group.id.clone(), who.ids.clone());
    let answers = select(s, t, "crew-group-side-answers", WHO_ANSWERS, who.value(), ANSWERS, off);
    choices(s, t, ANSWERS, "crew-group-side-answers", WHO_ANSWERS, &who.options(), who.picked, layer, move |s, n| {
        s.change_group(&id, Change::Lead(ids[n].clone()));
    });

    // The host asks first unless the group says otherwise; an older one has no such setting.
    let acts = s.group_approvals_offered().then(|| {
        let options = ["Ask me first", "Just do it"];
        let picked = usize::from(group.just_do_it());
        let id = group.id.clone();
        choices(s, t, ACTS, ACTS, BEFORE_ACTS, &options, Some(picked), layer, move |s, n| {
            s.change_group(&id, Change::JustDoIt(n == 1));
        });
        section(t, "crew-group-side-acts-section", BEFORE_ACTS, None, false)
            .child(select(s, t, ACTS, BEFORE_ACTS, options[picked], ACTS, off))
            // About this group has the rest.
            .children(short_notes(s, group).into_iter().map(|(key, words)| {
                text(words).key(format!("{key}-side")).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap()
            }))
    });

    let labels = hop_labels();
    let options: Vec<&str> = labels.iter().map(String::as_str).collect();
    let picked = usize::from(group.hop_cap.saturating_sub(MIN_HOPS));
    let id = group.id.clone();
    let hops = select(s, t, HOPS, HOPS_NAME, options.get(picked).copied().unwrap_or_default(), HOPS, off);
    choices(s, t, HOPS, HOPS, HOPS_NAME, &options, Some(picked), layer, move |s, n| {
        s.change_group(&id, Change::Hops(MIN_HOPS + n as u8));
    });

    let body = col()
        .key("crew-group-side-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(members)
        .child(section(t, "crew-group-side-answers-section", WHO_ANSWERS, None, false).child(answers))
        .children(acts)
        .child(section(t, "crew-group-side-hops-section", HOPS_NAME, None, false).child(hops))
        .thin_bar(t);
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
    let out = col().key(key.to_owned()).w_full().px(16.0).py(16.0).gap(10.0).items_start().child(
        row()
            .key("heading")
            .w_full()
            .min_h(16.0)
            .items_center()
            .child(text(name.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).role("heading").grow(1.0).min_w(0.0))
            .children(end),
    );
    if first { out } else { out.border_sides([1.0, 0.0, 0.0, 0.0], c.border) }
}

fn select(s: &State, t: &'static Tokens, key: &str, name: &str, value: &str, overlay: &'static str, off: bool) -> El {
    picker(t, key, name, value, s.overlays.is_open(overlay), off, false, move |s| s.overlays.open(overlay))
}

/// A face, the name and the job, then what the member waits for or that they work.
fn member(s: &State, t: &'static Tokens, group: &CrewGroupView, m: &CrewMemberView) -> El {
    let c = &t.colors;
    let leads = group.lead.as_ref() == Some(&m.id);
    let under = if leads { "Leads · picks who answers".to_owned() } else { m.job.clone() };
    let line = |words: String, ink: rune::Color| {
        text(words).font(sans(12.0, 400.0, 16.0)).color(ink).single_line().truncate_fade_width(FADE)
    };
    let waiting = super::rail::member_waiting(s, m);
    let busy = m.chat_id.as_deref().and_then(|chat| s.rail.live.activity.get(chat)).is_some_and(|record| record.busy);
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
        .min_h(32.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .hover(c.row_hover)
        .child(super::member_view::avatar(s, m, 28.0, ui::crew_face::Motion::Still))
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
