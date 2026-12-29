//! "Let Mia go?" (mockup 25): what stops, what is kept, and the pause that may be enough.

use model::crew::CrewMemberView;
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, DialogKind};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::crew::form_rows::pressed;
use crate::crew::local_time;

/// How many letters of a name half of a phone's row has room for, between "Let" and "go".
const SHORT_NAME: usize = 10;

pub(in crate::crew) fn dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(id) = &s.crew_ui.let_go else {
        return;
    };
    let member = s.crew.members.iter().find(|m| &m.id == id);
    let name = member.map_or(id.as_str(), |m| m.name.as_str());
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let line = |glyph: &'static rune::Icon, words: String| {
        row()
            .w_full()
            .gap(10.0)
            .items_start()
            // Beside the first of two lines.
            .child(icon(glyph, 14.0).color(t.colors.muted_foreground).mt(if phone { 4.0 } else { 3.0 }).a11y_hidden())
            .child(
                text(words)
                    .font(if phone { sans(15.0, 400.0, 22.0) } else { sans(14.0, 400.0, 20.0) })
                    .color(t.colors.secondary_foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
    };
    let mut dialog = Dialog::new("crew-let-go", format!("Let {name} go?"))
        .kind(DialogKind::Alert)
        .width(540.0)
        .child(
            col()
                .key("crew-let-go-list")
                .w_full()
                .gap(if phone { 8.0 } else { 12.0 })
                .children(
                    crate::crew::routine_parts::stops_words(s, id).map(|words| line(&i::CALENDAR_X, words)),
                )
                .children(
                    model::crew_groups::leaving_words(&s.crew.groups, &s.crew.members, id, name)
                        .into_iter()
                        .map(|words| line(&i::USERS, words)),
                )
                .child(line(
                    &i::PAUSE,
                    format!("{name} leaves your crew. Tasks from groups and teammates stop, also what is under way."),
                ))
                .child(line(&i::SHIELD_CHECK, format!("What {name} may do without asking is forgotten.")))
                .child(line(&i::CHAT, format!("Your chat with {name} is kept.")))
                .child(line(
                    &i::ARCHIVE,
                    format!("{name}'s folder is archived, not deleted."),
                )),
        );
    let since = member.map(|m| job_line(m, crate::ids::now_ms() as i64)).unwrap_or_default();
    let face = member.map(|m| {
        crate::crew::member_view::avatar(s, m, if phone { 48.0 } else { 40.0 }, ui::crew_face::Motion::Ambient)
    });
    dialog = dialog.description(since.clone()).header(header(t, face, name, since, phone));
    if let Some(m) = member.filter(|m| !m.paused) {
        dialog = dialog.child(pause_card(t, &m.id, name, phone, locked));
    }
    let cancel = Button::new("Cancel").variant(ButtonVariant::Outline);
    // Half a phone has no room for a long name, which the title says too.
    let go = format!("Let {name} go");
    let short = phone && name.chars().count() > SHORT_NAME;
    let confirm = Button::new(if short { "Let go".to_owned() } else { go.clone() })
        .variant(ButtonVariant::Destructive)
        .disabled(locked);
    // The red of the shared question, which is another one on a phone.
    let confirm = if phone { confirm.fill(t.colors.destructive).ink(t.colors.primary_foreground) } else { confirm };
    let size = |button: Button| {
        // A phone's questions have two buttons of one width.
        if phone { button.size(ButtonSize::Touch).build(t).radius(10.0).grow(1.0) } else { button.size(ButtonSize::Sm).build(t) }
    };
    let (cancel, confirm) = (size(cancel), size(confirm));
    dialog
        .footer(cancel.key("crew-let-go-cancel").on_press(|s: &mut State| s.crew_ui.let_go = None))
        .footer(
            confirm
                .key("crew-let-go-confirm")
                .label(go)
                .on_press(|s: &mut State| s.let_go_crew_member()),
        )
        .open(true)
        .on_close(|s: &mut State| s.crew_ui.let_go = None)
        .build(t, layer);
}

/// "Inbox · on your crew since 1 Dec", or the half of it that is known.
fn job_line(m: &CrewMemberView, now: i64) -> String {
    let hired = m.rest.get("createdAt").and_then(Value::as_f64).filter(|ms| *ms > 0.0);
    let since = hired.map(|ms| local_time::day_and_year(ms as i64, now)).filter(|day| !day.is_empty());
    match since {
        Some(day) if m.job.is_empty() => format!("On your crew since {day}"),
        Some(day) => format!("{} · on your crew since {day}", m.job),
        None => m.job.clone(),
    }
}

/// The face, the question and under it who this is. A header of its own also puts the dialog on the
/// surface that Crew's other dialogs have: without one an alert is as dark as the window under it.
fn header(t: &Tokens, face: Option<El>, name: &str, since: String, phone: bool) -> El {
    let c = &t.colors;
    let question = text(format!("Let {name} go?"))
        .font(if phone { sans(17.0, 500.0, 25.5) } else { sans(14.0, 500.0, 20.0) })
        .color(c.foreground)
        .role("heading")
        .wrap();
    let under = (!since.is_empty()).then(|| {
        text(since)
            .key("crew-let-go-since")
            .font(if phone { sans(15.0, 400.0, 22.5) } else { sans(12.0, 400.0, 18.0) })
            .color(c.muted_foreground)
            .wrap()
    });
    let words = col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(question).children(under);
    row().key("header").w_full().gap(12.0).items_center().children(face).child(words)
}

/// The pause that may be enough. A phone stacks it: beside a button its words break after each
/// one.
fn pause_card(t: &'static Tokens, id: &str, name: &str, phone: bool, locked: bool) -> El {
    let c = &t.colors;
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(format!("Just need a break from {name}?"))
                .font(if phone { sans(15.0, 500.0, 20.0) } else { sans(14.0, 500.0, 20.0) })
                .color(c.foreground)
                .wrap(),
        )
        .child(
            text("Pausing keeps everything and holds new work.")
                .font(if phone { sans(15.0, 400.0, 20.0) } else { sans(12.0, 400.0, 18.0) })
                .color(c.muted_foreground)
                .wrap(),
        );
    let said = row()
        .gap(12.0)
        .items_center()
        .child(icon(&i::PAUSE, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(words);
    let member = id.to_owned();
    let pause = Button::new(format!("Pause {name}"))
        .variant(ButtonVariant::Outline)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(locked)
        .build(t)
        .key("crew-let-go-pause");
    let pause = pressed(pause, locked, move |s| {
        s.crew_ui.let_go = None;
        s.pause_crew_member(&member);
    });
    let card = if phone { col().items_stretch() } else { row().items_center() };
    let card = card.key("crew-let-go-pause-card").w_full().gap(12.0).px(14.0).py(12.0).radius(10.0).border(1.0, c.border);
    if phone { card.child(said).child(pause.w_full()) } else { card.child(said.grow(1.0).min_w(0.0)).child(pause.shrink_by(0.0)) }
}

#[cfg(test)]
#[path = "about_let_go_tests.rs"]
mod tests;
