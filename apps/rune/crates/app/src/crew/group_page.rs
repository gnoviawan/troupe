//! A group's page: the conversation with its composer, and beside it on a wide window who is in
//! the group and who answers. The group's settings are a page of their own inside this one.

use model::crew_groups::CrewGroupView;
use model::crew_routines::Status;
use rune::{El, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_side::{Panel, TOGGLE_INSET};
use super::groups::MENU;
use super::page::Page;
use crate::State;

pub(super) fn pane(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> Page {
    let out = Page::new("crew-group-page");
    // In Code the row over the page moves the window, so a page that waits needs no empty bar.
    let out = if phone || s.in_crew() { out } else { out.bar(el()) };
    let Some(group) = s.shown_group(id) else {
        if let Some(reason) = &s.crew.unavailable {
            return out.child(super::member_view::unavailable(t, reason, phone).px(16.0).py(16.0));
        }
        return out.child(quiet(t, "Loading crew…", phone));
    };
    if s.crew_ui.groups.about.as_deref() == Some(id) {
        return super::group_settings::page(s, t, &group, phone, layer);
    }
    if let Some(work) = s.work_in(id) {
        return super::work_view::page(s, t, &group, work, phone);
    }
    let panel = super::group_side::panel(s, phone);
    let bar = if phone { phone_header(s, t, &group, layer) } else { header(s, t, &group, panel) };
    let out = out.strip().bar(bar).children(super::apart_row::over_group(s, t, &group, phone)).child(conversation(s, t, &group, phone)).children(foot(s, t, &group, phone));
    if panel == Panel::Open { super::group_side::beside(out, s, t, &group, layer) } else { out }
}

/// A computer whose Troupe does not know groups, by its name when it is not this one.
fn older(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> El {
    let computer = s.session.remote_host.as_ref().map(|host| host.display_name.trim()).filter(|name| !name.is_empty());
    let id = group.id.clone();
    quiet(t, &format!("{} has an older Troupe. Update it to use groups.", computer.unwrap_or("Your computer")), phone)
        .gap(8.0)
        .child(
            Button::new("Check again")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                .build(t)
                .key("crew-group-check-again")
                .on_press(move |s: &mut State| s.check_groups_again(&id)),
        )
}

/// The transcript, or why there is none yet.
fn conversation(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> El {
    let rooms = &s.crew_ui.rooms;
    if rooms.unsupported {
        return older(s, t, group, phone);
    }
    let loading = || quiet(t, "Loading messages…", phone);
    let Some(room) = rooms.group(&group.id) else { return loading() };
    if room.room.loaded {
        return super::group_transcript::view(s, t, group, room, phone);
    }
    let Status::Error(why) = &room.status else { return loading() };
    let id = group.id.clone();
    quiet(t, "The messages didn't load.", phone).gap(8.0).child(note(t, why, phone)).child(
        Button::new("Try again")
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .key("crew-group-reload")
            .on_press(move |s: &mut State| s.reload_room(&id)),
    )
}

/// The composer, or for a group nobody can write in, why and the way back.
fn foot(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> Option<El> {
    let c = &t.colors;
    let locked = s.groups_locked();
    if group.archived {
        let id = group.id.clone();
        return Some(
            bar(phone).key("crew-group-archived").child(note(t, "This group is archived.", phone)).child(
                Button::new("Bring back")
                    .variant(ButtonVariant::Secondary)
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .disabled(locked.is_some() || s.group_deleting(&group.id))
                    .build(t)
                    .key("crew-group-bring-back")
                    .on_press(move |s: &mut State| s.archive_group(&id, false)),
            ),
        );
    }
    if s.crew_ui.rooms.unsupported {
        return None;
    }
    if let Some(why) = locked {
        // The banner already says why a read-only record cannot change.
        return (!s.crew.read_only).then(|| {
            bar(phone).key("crew-group-view-only").border_sides([1.0, 0.0, 0.0, 0.0], c.border).child(note(t, &why, phone).role("status"))
        });
    }
    let room = s.crew_ui.rooms.group(&group.id)?;
    Some(super::group_composer::view(s, t, group, room, phone))
}

fn bar(phone: bool) -> El {
    row().w_full().min_h(if phone { 60.0 } else { 48.0 }).px(16.0).gap(12.0).items_center().justify_center()
}

fn note(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    col().key("crew-group-quiet").grow(1.0).w_full().min_h(0.0).px(16.0).center().child(note(t, words, phone))
}

fn open_settings(id: String) -> impl Fn(&mut State) + 'static {
    move |s: &mut State| s.open_group_about(&id)
}

fn show_steps(s: &mut State, every: bool) {
    s.crew.detailed = every;
    s.persist_crew();
}

fn name(t: &Tokens, group: &CrewGroupView, size: f32, line: f32) -> El {
    text(group.name.clone()).font(sans(size, 500.0, line)).color(t.colors.foreground).single_line().truncate().min_w(0.0)
}

/// Faces, name and "4 teammates · Nina leads" on the left, Simple or Detailed on the right, and
/// last the way to what is about the group: the button that brings the panel back, or one to the
/// settings where the panel has no room. In Code the tab over the page has the faces and the name.
fn header(s: &State, t: &'static Tokens, group: &CrewGroupView, panel: Panel) -> El {
    let c = &t.colors;
    let who = text(group.summary(&s.crew.members))
        .font(sans(12.0, 400.0, 16.0))
        .color(c.muted_foreground)
        .single_line()
        .truncate()
        .min_w(0.0);
    let modes = ui::Segmented::new("Transcript detail", &["Simple", "Detailed"], usize::from(s.crew.detailed)).page(&[]).build(
        t,
        "crew-mode",
        false,
        |s: &mut State, i| show_steps(s, i == 1),
    );
    let rest = el().grow(1.0).h_full();
    let rest = if s.in_crew() { rest.window_drag() } else { rest };
    let faces = super::group_faces::faces(s, group, 24.0, c.background);
    let named = if s.group_has_tab() { Vec::new() } else { vec![faces.shrink_by(0.0), name(t, group, 12.0, 16.0)] };
    let about = (panel == Panel::NoRoom).then(|| {
        super::member_view::about_button(s, t, &i::USERS, "About this group".to_owned(), false)
            .min_h(28.0)
            .key("crew-group-about")
            .on_press(open_settings(group.id.clone()))
    });
    row()
        .key("crew-group-head")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .pl(16.0)
        .pr(if panel == Panel::Closed { TOGGLE_INSET } else { 16.0 })
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .children(named)
        .child(who)
        .child(rest)
        .child(modes.shrink_by(0.0))
        .children(about)
        .children((panel == Panel::Closed).then(|| super::group_side::toggle(t, false)))
}

/// The way back, the group, which opens its settings, and the menu with what a desktop window has
/// in its bar.
fn phone_header(s: &State, t: &'static Tokens, group: &CrewGroupView, layer: &mut Vec<El>) -> El {
    const MORE: &str = "crew-group-more";
    let c = &t.colors;
    let back = group.id.clone();
    let square = |glyph: &'static rune::Icon, words: &str| {
        Button::icon_only(glyph, words, ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t).min_w(44.0).min_h(44.0).shrink_by(0.0)
    };
    let about = row()
        .key("crew-group-about")
        .role("button")
        .label(format!("About {}", group.name))
        .grow(1.0)
        .min_w(0.0)
        .min_h(44.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .press(c.row_hover)
        .child(super::group_faces::faces(s, group, 24.0, c.background).shrink_by(0.0))
        .child(name(t, group, 15.0, 20.0).shrink())
        .on_press(open_settings(group.id.clone()));
    if s.overlays.is_open(MENU) {
        let every = s.crew.detailed;
        let settings = open_settings(group.id.clone());
        Menu::new(MENU)
            .name(group.name.clone())
            .open(true)
            .touch(true)
            .placement(Placement::BottomEnd)
            .on_close(|s: &mut State| s.close(MENU))
            .item(MenuItem::new("About this group").icon(&i::USERS).on_select(move |s: &mut State| {
                s.close(MENU);
                settings(s);
            }))
            .item(MenuItem::new("Show every step").icon(&i::LIST).switch(every).on_select(move |s: &mut State| {
                s.close(MENU);
                show_steps(s, !every);
            }))
            .overlay(t, layer, MORE);
    }
    row()
        .key("crew-group-head")
        .w_full()
        .min_h(ui::mobile::HEADER)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            square(&i::CHEVRON_LEFT, s.leave_crew_page_words())
                .key("crew-group-back")
                .on_press(move |s: &mut State| s.leave_group_page(&back)),
        )
        .child(about)
        .child(square(&i::MORE_HORIZONTAL, "More").key(MORE).on_press(|s: &mut State| s.overlays.open(MENU)))
}
