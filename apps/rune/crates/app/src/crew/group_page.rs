//! A group's page: who is in it and the way to its settings. The conversation goes under the
//! header.

use model::crew::CrewPage;
use model::crew_groups::CrewGroupView;
use rune::{El, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

pub(super) fn pane(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> El {
    let about = s.crew_ui.groups.about;
    let mut out = col().key("crew-group-page").grow(1.0).w_full().min_h(0.0);
    if ui::workspace::swapped("crew-group-pane", format!("{id}:{about}")) {
        out = out.instant_changes();
    }
    let Some(group) = s.shown_group(id) else {
        if let Some(reason) = &s.crew.unavailable {
            return out.child(super::member_view::unavailable(t, reason, phone).px(16.0).py(16.0));
        }
        return out.child(quiet(t, "Loading crew…", phone));
    };
    if about {
        return out.child(super::group_settings::page(s, t, &group, phone, layer));
    }
    out.child(header(s, t, &group, phone))
        .children(phone.then(|| super::member_view::banner(s, t, true)))
        .child(quiet(t, "Messages in groups are coming soon.", phone))
}

fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    col().key("crew-group-quiet").grow(1.0).w_full().min_h(0.0).px(16.0).center().child(
        text(words.to_owned())
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
            .color(t.colors.muted_foreground)
            .wrap(),
    )
}

/// Faces, name and "4 members · Nina leads" on the left, About this group on the right.
fn header(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool) -> El {
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 18.0) } else { (12.0, 16.0) };
    let name = text(group.name.clone()).font(sans(size, 500.0, line)).color(c.foreground).single_line().truncate().min_w(0.0);
    let who = text(group.summary(&s.crew.members))
        .font(sans(size, 400.0, line))
        .color(c.muted_foreground)
        .single_line()
        .truncate()
        .min_w(0.0);
    let id = group.id.clone();
    let about = if phone {
        Button::icon_only(&i::INFO, "About this group", ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t).min_w(44.0)
    } else {
        Button::new("About this group").variant(ButtonVariant::Ghost).size(ButtonSize::Xs).build(t)
    }
    .min_h(if phone { 44.0 } else { 28.0 })
    .key("crew-group-about")
    .on_press(move |s: &mut State| s.open_group_about(&id));
    let mut head = row()
        .key("crew-group-head")
        .w_full()
        .min_h(if phone { ui::mobile::HEADER } else { ui::shell::TOP_ROW })
        .px(if phone { 8.0 } else { 16.0 })
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    if phone {
        head = head.child(
            Button::icon_only(&i::CHEVRON_LEFT, "Back to Today", ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .build(t)
                .min_w(44.0)
                .min_h(44.0)
                .key("crew-group-back")
                .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today)),
        );
    }
    head = head.child(super::group_faces::faces(s, group, if phone { 32.0 } else { 24.0 }, c.background));
    // A phone stacks who is in it under the name.
    head = if phone {
        head.child(col().grow(1.0).min_w(0.0).child(name).child(who))
    } else {
        head.child(name).child(who).child(el().grow(1.0).h_full().window_drag())
    };
    head.child(about)
}
