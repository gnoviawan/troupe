//! "Done without asking" on Today (mockup 73), its page on a phone (77) and the menu of a row.
//! There is no Undo: Troupe cannot take back what an app did. State is in `done_alone`.

use model::crew::CrewMemberView;
use model::crew_offers::DoneAlone;
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::{Menu, MenuItem};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::page::Page;
use super::routine_parts::{read_failed, time};
use super::schedule::quiet;
use super::today_routines::{Line, button, line, section as block, under};
use super::{local_time, member_view};
use crate::State;

const MENU: &str = "crew-done-menu";
pub(super) const TITLE: &str = "Done without asking";
const ROWS: usize = 4;
/// The button of a row and the space before it.
const MORE: f32 = 28.0;

/// What the crew did, without those who left since.
fn groups(s: &State) -> Vec<(&DoneAlone, &CrewMemberView)> {
    let member = |id: &str| s.crew.members.iter().find(|m| m.id == id);
    s.crew_ui.done.groups.iter().filter_map(|group| Some((group, member(&group.member_id)?))).collect()
}

fn total(groups: &[(&DoneAlone, &CrewMemberView)]) -> usize {
    groups.iter().map(|(group, _)| group.count).sum()
}

fn more(s: &State, t: &'static Tokens, group: &DoneAlone, m: &CrewMemberView, phone: bool) -> El {
    let key = group.key();
    let side = if phone || ui::pointer::coarse() { 44.0 } else { 24.0 };
    let open = s.crew_ui.done.menu.as_ref() == Some(&key);
    let button = Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {}: {}", m.name, group.title()), ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(format!("crew-done-more-{key}"))
        .min_w(side)
        .min_h(side)
        .on_press(move |s: &mut State| s.crew_ui.done.menu = Some(key.clone()));
    // Quiet until the row is hovered or focused; a finger has neither, so it stays visible.
    let rest = if open || phone || ui::pointer::coarse() { 1.0 } else { 0.0 };
    row().shrink_by(0.0).group_opacity(rest, 1.0).child(button)
}

/// Beside the page on a desktop window, under it on a phone. None while there is nothing.
pub(super) fn section(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let groups = groups(s);
    if groups.is_empty() && !s.crew_ui.done.failed {
        return None;
    }
    let out = block(t, "crew-today-alone", TITLE, total(&groups), phone);
    if s.crew_ui.done.failed {
        let words = "Could not read what was done without asking.";
        return Some(out.child(read_failed(t, "crew-done-failed", words, phone, State::retry_done_alone)));
    }
    let touch = phone || ui::pointer::coarse();
    let rows = groups.iter().take(ROWS).map(|(group, m)| {
        let member = m.id.clone();
        let said = Line {
            words: group.title(),
            under: Some(group.times()),
            at: local_time::clock(group.last_at),
        };
        let line = line(s, t, format!("crew-done-{}", group.key()), *m, said, phone);
        let line = line.w(0.0).grow(1.0).min_w(0.0).on_press(move |s: &mut State| s.open_crew_member(&member));
        // The button is beside the column, so that the time ends where the times of the other
        // blocks do. The row reaches over it: the pointer on the button shows it too, and what is
        // not shown takes no press.
        let row = row().gap(4.0).items_center().hover_group();
        let row = if touch { row.w_full() } else { row.mr(-MORE) };
        row.child(line).child(more(s, t, group, m, phone))
    });
    let all = button(t, "crew-done-all", "Show all", phone)
        .on_press(move |s: &mut State| if phone { s.show_done_page(true) } else { s.open_done_in_activity() });
    Some(out.children(rows).child(under(all, phone)))
}

/// The phone's page, under the shell's header with the way back.
pub(super) fn page(s: &State, t: &'static Tokens) -> Page {
    let groups = groups(s);
    let mut body = col().w_full().px(16.0).pt(16.0).pb(24.0).gap(12.0);
    if groups.is_empty() {
        body = body.child(quiet(t, "crew-done-empty", "Nobody did anything without asking today.", true));
    } else {
        body = body.child(time(t, format!("Today · {}", total(&groups)), true).key("crew-done-total"));
        body = body.child(card(t, "crew-done-card", groups.iter().map(|(group, m)| page_row(s, t, group, m)).collect()));
    }
    let each = Button::new("See each one in Activity")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Touch)
        .build(t)
        .key("crew-done-activity")
        .w_full()
        .on_press(|s: &mut State| s.open_done_in_activity());
    let scroller = col().key("crew-done-scroll").grow(1.0).w_full().min_h(0.0);
    let scroller = scroller.scroll(rune::ScrollSpec { stick_bottom: false }).child(body.child(each)).thin_bar(t);
    Page::new("crew-done-page").child(scroller)
}

fn page_row(s: &State, t: &'static Tokens, group: &DoneAlone, m: &CrewMemberView) -> El {
    let c = &t.colors;
    let member = m.id.clone();
    let under = format!("{} · {} · last {}", m.name, group.times(), local_time::clock(group.last_at));
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(text(group.title()).font(sans(15.0, 400.0, 20.0)).color(c.foreground).wrap_anywhere())
        .child(text(under.clone()).font(sans(15.0, 400.0, 20.0)).color(c.muted_foreground).wrap_anywhere());
    let open = row()
        .key(format!("crew-done-{}", group.key()))
        .role("button")
        .label(format!("{}, {under}", group.title()))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .min_h(58.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(member_view::avatar(s, m, 28.0, ui::crew_face::Motion::Still))
        .child(words)
        .on_press(move |s: &mut State| s.open_crew_member(&member));
    row().w_full().pl(14.0).pr(4.0).gap(4.0).items_center().child(open).child(more(s, t, group, m, true))
}

/// The open menu, over Today or the phone's page.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let done = &s.crew_ui.done;
    let Some(group) = done.menu.as_ref().filter(|_| s.on_today()).and_then(|key| done.group(key)) else { return };
    let Some(m) = s.crew.members.iter().find(|m| m.id == group.member_id) else { return };
    let member = m.id.clone();
    let mut menu = Menu::new(MENU)
        .name(TITLE)
        .open(true)
        .touch(phone)
        .on_close(|s: &mut State| s.crew_ui.done.menu = None);
    let settings = &s.crew_ui.approval_settings;
    // Without the list, the rule may still be on.
    let on = |rule: &String| {
        settings.rules_support != model::crew_rules::Support::Yes || settings.shown_rules().any(|(r, on)| r.id == *rule && on)
    };
    let stops = group.rule_id.as_ref().filter(|rule| on(rule)).cloned();
    // The row has the rule's label, which can be the one request it was made from.
    let covers = || settings.rules.iter().find(|rule| Some(&rule.id) == group.rule_id.as_ref())?.covers();
    let note = match (&group.rule_id, &stops) {
        (Some(_), None) if m.just_does_it() => {
            Some(format!("Stopped. {} asks only in groups that ask first.", m.name))
        }
        (Some(_), None) => Some(format!("Stopped. {} asks again.", m.name)),
        _ => covers(),
    };
    if let Some(note) = note {
        menu = menu.width(240.0).note(note).separator();
    }
    menu = menu.item(MenuItem::new("Open the chat").on_select(move |s: &mut State| s.open_crew_member(&member)));
    if let Some(rule) = stops.filter(|_| !s.ideas_locked()) {
        menu = menu.item(MenuItem::new("Ask me again").on_select(move |s: &mut State| s.stop_allowing(&rule)));
    }
    if m.just_does_it() {
        let member = m.id.clone();
        menu = menu.item(MenuItem::new("Open Brain").on_select(move |s: &mut State| s.open_member_brain(&member)));
    }
    menu.overlay(t, layer, &format!("crew-done-more-{}", group.key()));
}
