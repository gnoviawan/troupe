//! The head of a teammate's page: who this is, the way to the chat, and the way to change the name
//! and the face.

use model::crew::CrewMemberView;
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::column_width;
use crate::State;
use crate::crew::form_rows::pressed;

/// The column from which the button that changes the name has room for its words beside a name.
const WORDS_FROM: f32 = 480.0;

pub(super) fn head(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let face = crate::crew::member_view::avatar(s, m, if phone { 48.0 } else { 56.0 }, ui::crew_face::Motion::Ambient);
    let job = super::does::job_line(&m.name, &m.job, s.crew.roles.get(&m.id).map_or("", String::as_str));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(m.name.clone())
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground)
                .role("heading")
                .single_line()
                .truncate(),
        )
        .children((!job.is_empty()).then(|| {
            text(job.clone())
                .key("crew-about-title")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 18.0 }))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate()
                .help_when_truncated(job)
        }));
    let who = row().key("crew-about-head").w_full().gap(14.0).items_center().child(face).child(words);
    // Beside a face and a name a phone has no room for words. The last picture ends where the column does.
    let ways = row().key("ways").gap(if phone { 0.0 } else { 8.0 }).mr(if phone { -14.0 } else { 0.0 }).items_center().shrink_by(0.0);
    let chat = (!phone || back_leads_elsewhere(s)).then(|| open_chat(t, m, phone));
    who.child(ways.children(chat).child(edit(s, t, m, phone)))
}

/// A phone's way back is one press away, so the chat has a button only where that leads elsewhere.
fn back_leads_elsewhere(s: &State) -> bool {
    s.leave_crew_page_words() != "Back to the chat"
}

/// The teammate's own chat where the rail opens it: on the page in Crew, in a tab in Code.
fn open_chat(t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let label = "Open chat";
    let button = if phone {
        Button::icon_only(&i::CHAT, label, ButtonSize::IconLg).variant(ButtonVariant::Ghost)
    } else {
        Button::new(label).size(ButtonSize::Xs)
    };
    let id = m.id.clone();
    button.build(t).key("crew-about-open-chat").shrink_by(0.0).on_press(move |s: &mut State| {
        s.save_about_role();
        s.open_member_here(&id);
    })
}

fn edit(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let label = "Edit name and face";
    let narrow = !phone && column_width(s.crew_ui.pane_width.get()) < WORDS_FROM;
    let button = if phone {
        Button::icon_only(&i::EDIT, label, ButtonSize::IconLg).variant(ButtonVariant::Ghost)
    } else if narrow {
        Button::icon_only(&i::EDIT, label, ButtonSize::IconXs).side(28.0).variant(ButtonVariant::Outline)
    } else {
        Button::new(label).size(ButtonSize::Xs).icon(&i::EDIT).variant(ButtonVariant::Outline)
    };
    let edit = button.disabled(locked).build(t).key("crew-member-edit").shrink_by(0.0);
    let edit = if narrow { edit.help(label) } else { edit };
    let id = m.id.clone();
    pressed(edit, locked, move |s| s.edit_crew_member(Some(&id)))
}
