//! A group's page: the conversation with its composer, and beside it on a wide window who is in
//! the group and how it works. The group's settings are a page of their own inside this one.

use model::crew_groups::CrewGroupView;
use model::crew_routines::Status;
use rune::{El, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

const UNSUPPORTED: &str = "Group chats need a newer Troupe server";

pub(super) fn pane(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> El {
    let about = s.crew_ui.groups.about.as_deref() == Some(id);
    let out = col().key("crew-group-page").grow(1.0).w_full().min_h(0.0);
    let Some(group) = s.shown_group(id) else {
        if let Some(reason) = &s.crew.unavailable {
            return out.child(super::member_view::unavailable(t, reason, phone).px(16.0).py(16.0));
        }
        return out.child(quiet(t, "Loading crew…", phone));
    };
    if about {
        return out.child(super::group_settings::page(s, t, &group, phone, layer));
    }
    let side = super::group_side::fits(s, phone);
    let main = col()
        .key("crew-group-main")
        .grow(1.0)
        .min_w(0.0)
        .child(header(s, t, &group, side, phone))
        .children(phone.then(|| super::member_view::banner(s, t, true)))
        .child(conversation(s, t, &group, phone))
        .children(foot(s, t, &group, phone));
    if !side {
        return out.child(main.w_full().min_h(0.0));
    }
    out.child(
        row()
            .key("crew-group-columns")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(main.h_full())
            .child(super::group_side::panel(s, t, &group, layer)),
    )
}

/// The transcript, or why there is none yet.
fn conversation(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> El {
    let rooms = &s.crew_ui.rooms;
    if rooms.unsupported {
        return quiet(t, UNSUPPORTED, phone);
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

/// Faces, name and "4 members · Nina leads" on the left, Simple or Detailed on the right. The way
/// to the settings is here only where the panel beside the conversation has no room. In Code the
/// tab over the page has the faces and the name.
fn header(s: &State, t: &'static Tokens, group: &CrewGroupView, side: bool, phone: bool) -> El {
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let name = text(group.name.clone()).font(sans(size, 500.0, line)).color(c.foreground).single_line().truncate().min_w(0.0);
    let id = group.id.clone();
    let about = if phone {
        Button::icon_only(&i::USERS, "About this group", ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t).min_w(44.0)
    } else {
        Button::new("About this group").variant(ButtonVariant::Ghost).size(ButtonSize::Xs).build(t)
    }
    .min_h(if phone { 44.0 } else { 28.0 })
    .key("crew-group-about")
    .on_press(move |s: &mut State| s.open_group_about(&id));
    let faces = super::group_faces::faces(s, group, 24.0, c.background);
    let head = row()
        .key("crew-group-head")
        .w_full()
        .min_h(if phone { ui::mobile::HEADER } else { ui::shell::TOP_ROW })
        .px(if phone { 8.0 } else { 16.0 })
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    if phone {
        let back = group.id.clone();
        return head
            .child(
                Button::icon_only(&i::CHEVRON_LEFT, s.leave_crew_page_words(), ButtonSize::IconXs)
                    .variant(ButtonVariant::Ghost)
                    .build(t)
                    .min_w(44.0)
                    .min_h(44.0)
                    .key("crew-group-back")
                    .on_press(move |s: &mut State| s.leave_group_page(&back)),
            )
            .child(faces)
            .child(name.grow(1.0))
            .child(about);
    }
    let who = text(group.summary(&s.crew.members))
        .font(sans(size, 400.0, line))
        .color(c.muted_foreground)
        .single_line()
        .truncate()
        .min_w(0.0);
    let modes = ui::Segmented::new("Transcript detail", &["Simple", "Detailed"], usize::from(s.crew.detailed)).build(
        t,
        "crew-mode",
        false,
        |s: &mut State, i| {
            s.crew.detailed = i == 1;
            s.persist_crew();
        },
    );
    let rest = el().grow(1.0).h_full();
    let (named, rest) = if s.group_has_tab() { (Vec::new(), rest) } else { (vec![faces, name], rest.window_drag()) };
    head.children(named)
        .child(who)
        .child(rest)
        .children((!side).then_some(about))
        .child(modes)
}
