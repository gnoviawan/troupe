//! The routine dialog: check what a member set up, write a new routine, or edit one. It asks when,
//! what, and for an app how often to look. The name is its title, and everything else is folded
//! under More. A centred dialog on a desktop window and a bottom sheet on a phone.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_app_source::{plain, readable};
use model::crew_routine_when::{Repeat, WEEK, WEEKDAYS};
use model::crew_routines::{MAX_MESSAGE_BYTES, Missed};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h, panel_field_state, pressed_toggle};
use ui::overlay::{DateTimeField, Dialog, FieldMenu, Minute, MobileSheet};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Segmented, Textarea};

use super::form_rows::{choices_for, error, line, more, note, pressed, ringed, small_button, under, value};
use super::keep_draft::{self, CHANGES, Form, NEW};
use super::routine_draft::{Draft, Field};
use super::routine_parts::{ASLEEP, MISSED_LABELS, device_zone, missed_at, picker};
use super::routines::Then;
use super::{app_source_view, local_time, routine_event_view};
use crate::State;

/// Overlay key of the member menu.
const WHO: &str = "crew-routine-who";
const REPEAT: &str = "crew-routine-repeat";
const UNIT: &str = "crew-routine-unit";
const MISSED: &str = "crew-routine-missed";
const DATE: &str = "crew-routine-date";
/// How much room is left is said from here on.
const NEAR_CAP: usize = 200;

/// What of the window's height is not the form's: the margins, the header, the buttons and the gaps.
const AROUND: f32 = 32.0 + 50.0 + 50.0 + 36.0 + 32.0;

/// The dialog as a form that is not lost by one wrong press.
pub(super) static FORM: Form = Form {
    key: "crew-routine-throw-away",
    title: |s| {
        s.crew_ui.routines.dialog.as_ref().map_or(NEW, |draft| if draft.routine.is_some() { CHANGES } else { NEW })
    },
    lost,
    filled: |s| s.crew_ui.routines.dialog.as_ref().is_some_and(Draft::filled),
    close,
};

/// What throwing it away costs. A routine the host has stays there as it was, a proposal too.
fn lost(s: &State) -> String {
    let Some(draft) = &s.crew_ui.routines.dialog else { return String::new() };
    match draft.proposal_of() {
        Some(member) => format!("{}'s proposal stays.", s.crew_name(member)),
        None if draft.routine.is_some() => "The routine stays as it was.".to_owned(),
        None if draft.unanswered => "It may be saved already. What is in this form is lost.".to_owned(),
        None => "It isn't saved yet, and what you filled in is lost.".to_owned(),
    }
}

/// A way out that can be pressed by mistake: Escape, a press beside it, the ✕ and a phone's Back.
/// While a save is on the wire there is nothing to ask, and a refusal still finds the words.
pub(super) fn leave(s: &mut State) {
    if s.crew_ui.routines.dialog.as_ref().is_some_and(|draft| draft.saving.is_some()) {
        put_aside(s);
    } else {
        keep_draft::leave(s, &FORM);
    }
}

/// The page under the dialog went. What was filled in waits for the next time it opens.
pub(super) fn put_aside(s: &mut State) {
    let filled = s.crew_ui.routines.dialog.take().filter(Draft::filled);
    close(s);
    s.park_routine(filled);
}

/// Close the dialog and every menu it can open. A save on the wire still lands.
pub(super) fn close(s: &mut State) {
    keep_draft::closed(s);
    s.crew_ui.routines.dialog = None;
    let own = [WHO, REPEAT, UNIT, MISSED, DATE, routine_event_view::EVERY];
    for menu in own.into_iter().chain(app_source_view::MENUS) {
        s.close(menu);
    }
}

/// `phone` is the window on a phone. Menus go in `menus`, over every surface.
pub(super) fn build(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>, menus: &mut Vec<El>) {
    let Some(draft) = &s.crew_ui.routines.dialog else { return };
    let Some(member) = s.crew.members.iter().find(|m| m.id == draft.member) else { return };
    let touch = phone.is_some();
    let title = if draft.fresh { "New routine" } else { "Routine" };
    let head = header(s, t, draft, member, touch, menus);
    let body = body(s, t, draft, member, touch, menus);
    let Buttons { try_it, no, cancel, save } = buttons(s, t, draft, touch);
    match phone {
        Some(window) => {
            let form = col()
                .key("crew-routine-form")
                .w_full()
                .shrink()
                .min_h(0.0)
                .gap(16.0)
                .px(28.0)
                .pt(4.0)
                .pb(16.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(head)
                .children(body)
                .thin_bar(t);
            // Under the form, not in it: a long one scrolls and these stay in reach. The sheet's
            // own ✕ is the way out.
            let foot = col()
                .key("crew-routine-foot")
                .w_full()
                .px(28.0)
                .pt(12.0)
                .gap(8.0)
                .children(try_note(t, draft, true))
                .child(row().w_full().gap(8.0).items_center().child(try_it).child(save.grow(1.0)))
                .children(no.map(El::w_full));
            let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
            MobileSheet::new("crew-routine", title)
                .open(true)
                .fill()
                .close_button()
                .child(col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot))
                .on_close(leave)
                .build(t, window, layer);
        }
        None => {
            // It may be taller than the window: it scrolls between the title and the buttons.
            let window = rune::memo::layout_size("overlay-root").map_or(900.0, |[_, h]| h);
            let form = col().key("crew-routine-form").w_full().max_h((window - AROUND).max(240.0)).gap(16.0);
            Dialog::new("crew-routine", title)
                .width(560.0)
                .header(head)
                .child(form.scroll(ScrollSpec { stick_bottom: false }).children(body).thin_bar(t))
                .footer(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .items_center()
                        .child(try_it)
                        .children(no)
                        .children(try_note(t, draft, false)),
                )
                .footer(cancel)
                .footer(save)
                .open(true)
                .on_close(leave)
                .build(t, layer);
        }
    }
    keep_draft::question(s, t, &FORM, touch, menus);
}

/// A run nobody waited for has nothing from the app in it.
fn try_note(t: &Tokens, draft: &Draft, touch: bool) -> Option<El> {
    let words = "Runs once, with nothing from the app.";
    draft.from_app.then(|| note(t, words, touch).key("crew-routine-try-note").shrink().min_w(0.0))
}

/// The name, which is the title, and under it who the routine is for or who suggests it.
fn header(s: &State, t: &'static Tokens, draft: &Draft, m: &CrewMemberView, touch: bool, menus: &mut Vec<El>) -> El {
    let locked = s.routines_locked() || draft.saving.is_some() || draft.looking();
    let failed = match &draft.error {
        Some((Field::Name, why)) => Some(error(t, why, touch)),
        _ => None,
    };
    let title = if draft.naming { name_field(t, draft, locked, touch) } else { name_line(t, draft, locked, touch) };
    row()
        .key("crew-routine-head")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(super::member_view::avatar(s, m, if touch { 40.0 } else { 32.0 }, ui::crew_face::Motion::Still))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(title)
                .children(failed)
                .child(who_line(s, t, draft, m, locked, touch, menus)),
        )
}

/// The name as the title. A new routine takes its name from what it has to do, until a person
/// gives it another one.
fn name_line(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let c = &t.colors;
    let name = draft.name.text.trim();
    let (words, ink) = match name {
        // The sheet's own title already says "New routine".
        "" if touch => ("Named after what you write", c.muted_foreground),
        "" => ("New routine", c.foreground),
        name => (name, c.foreground),
    };
    let size = if touch { ButtonSize::IconLg } else { ButtonSize::IconXs };
    let rename = Button::icon_only(&i::EDIT, "Rename", size).variant(ButtonVariant::Ghost).disabled(locked).build(t);
    let rename = rename.key("crew-routine-rename");
    let rename = if locked {
        rename
    } else {
        rename.on_press(|s: &mut State, tx: &mut Tx| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.naming = true;
                tx.focus_when_shown("crew-routine-name", false);
            }
        })
    };
    row()
        .key("crew-routine-name-row")
        .w_full()
        .min_h(if touch { 44.0 } else { 28.0 })
        .gap(6.0)
        .items_center()
        .child(
            text(words.to_owned())
                .key("crew-routine-title")
                .role("heading")
                .font(sans(if touch { 16.0 } else { 14.0 }, 500.0, 20.0))
                .color(ink)
                .wrap_anywhere()
                .max_lines(3)
                .shrink()
                .min_w(0.0),
        )
        .child(rename)
}

/// The title while it is changed. The member reads the name with every run.
fn name_field(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let field = panel_field_state(t, &draft.name, "What to call it", touch, locked);
    let field = if locked { field } else { ringed(t, field) };
    row().key("crew-routine-name-row").w_full().min_h(if touch { 44.0 } else { 28.0 }).child(
        field
            .key("crew-routine-name")
            .label("Name")
            .grow(1.0)
            .min_w(0.0)
            .on_edit_menu(edit_name)
            .on_input_change(|s: &mut State, _| {
                if let Some(draft) = &mut s.crew_ui.routines.dialog {
                    draft.name_changed();
                }
            })
            .on_input_key(|s: &mut State, key, tx| {
                let done = key.key == rune::Key::Enter;
                if let Some(draft) = s.crew_ui.routines.dialog.as_mut().filter(|_| done) {
                    draft.naming = draft.name.text.trim().is_empty();
                    if !draft.naming {
                        tx.focus_when_shown("crew-routine-rename", true);
                    }
                }
                done
            }),
    )
}

/// "for Mia", or how the routine came about. Schedule and Today are everyone's, so there another
/// member can be picked until the routine is turned on; a member's own tab is about them.
#[allow(clippy::too_many_arguments)]
fn who_line(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    m: &CrewMemberView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> El {
    let name = &m.name;
    // Only a routine that answers this person's own sentence is from what they wrote.
    let from = match draft.proposed && draft.replaces().is_none() {
        true if draft.sentence.is_some() => Some(format!("{name} set this up from what you wrote")),
        true => Some(format!("{name} suggests this routine")),
        false => None,
    };
    let words = |words: String| {
        text(words)
            .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 }))
            .color(t.colors.muted_foreground)
            .wrap()
            .shrink()
            .min_w(0.0)
    };
    let out = row().key("crew-routine-for").w_full().gap(6.0).items_center().flex_wrap();
    if !matches!(s.crew.crew_page, CrewPage::Schedule | CrewPage::Today) || !draft.can_move() || s.crew.members.len() < 2 {
        return out.child(words(from.unwrap_or_else(|| format!("for {name}"))));
    }
    let ids: Vec<String> = s.crew.members.iter().map(|m| m.id.clone()).collect();
    let names: Vec<&str> = s.crew.members.iter().map(|m| m.name.as_str()).collect();
    let picked = ids.iter().position(|id| *id == m.id);
    choices_for(s, t, WHO, "crew-routine-who-pick", "Who", &names, picked, touch, menus, move |s, n| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.set_member(&ids[n]);
        }
    });
    let pick = picker(t, "crew-routine-who-pick", "Who", name, s.overlays.is_open(WHO), locked, touch, |s| s.overlays.open(WHO));
    out.child(words(from.map_or_else(|| "for".to_owned(), |from| format!("{from}, for")))).child(pick)
}

fn body(s: &State, t: &'static Tokens, draft: &Draft, m: &CrewMemberView, touch: bool, menus: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let size = if touch { 15.0 } else { 14.0 };
    let mut out = Vec::new();
    if let Some(sentence) = &draft.sentence {
        out.push(
            col().key("crew-routine-sentence").w_full().px(12.0).py(10.0).radius(8.0).fill(c.muted).child(
                text(format!("\"{sentence}\"")).font(sans(size, 400.0, 22.0)).color(c.muted_foreground).wrap(),
            ),
        );
    }
    let locked = s.routines_locked() || draft.saving.is_some() || draft.looking();
    let (when, folded) = when_part(s, t, draft, m, locked, touch, menus);
    let mut rows = vec![when, what_row(t, draft, locked, touch)];
    if draft.from_app {
        rows.push(routine_event_view::how_often(s, t, draft, locked, touch, menus));
    }
    let open = draft.event.picker.more;
    rows.push(more(t, "crew-routine-rest", open, Some(more_words(draft)), touch, |s| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.event.picker.more = !draft.event.picker.more;
        }
    }));
    if open {
        rows.extend(folded);
        rows.push(asleep_row(s, t, draft, locked, touch, menus));
        rows.push(line(t, "Where the answer goes", touch).child(value(t, &format!("{}'s chat", m.name), touch)));
    }
    out.push(card(t, "crew-routine-card", rows));
    let say = |key: &str, words: String| {
        text(words).key(key.to_owned()).role("status").font(sans(size, 400.0, 20.0)).color(c.muted_foreground).wrap()
    };
    if draft.off() {
        let words = if draft.turns_on {
            "This routine is off until you turn it on."
        } else {
            "This routine is off. Saving doesn't turn it on."
        };
        out.push(say("crew-routine-off", words.to_owned()));
    }
    if draft.brings_back() {
        out.push(note(t, "Your earlier changes are here.", touch).key("crew-routine-resumed").role("status"));
    }
    if draft.from_app && (draft.saving.is_some() || draft.looking()) {
        let app = draft.event.picker.app_name().unwrap_or("the app");
        let words = format!("Checking with {app}. This can take a few seconds.");
        out.push(note(t, &words, touch).key("crew-routine-saving").role("status"));
    }
    if let Some((Field::Form, why)) = &draft.error {
        out.push(error(t, why, touch).key("crew-routine-error"));
    } else if draft.tried {
        out.push(say("crew-routine-tried", format!("Running now. It posts in {}'s chat.", m.name)));
    }
    out
}

/// How what is under More stands: "Limit: 20 · Run when it wakes".
fn more_words(draft: &Draft) -> String {
    let given = if draft.from_app { draft.event.picker.other_details() } else { Vec::new() };
    let given = given.iter().map(|given| format!("{}: {}", readable(&given.name), plain(&given.value)));
    let asleep = missed_at(draft.missed).map(|at| format!("If asleep: {}", MISSED_LABELS[at].to_lowercase()));
    given.chain(asleep).collect::<Vec<_>>().join(" · ")
}

/// What happens to a run that came due while the computer slept.
fn asleep_row(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    choices_for(
        s,
        t,
        MISSED,
        "crew-routine-missed-pick",
        ASLEEP,
        &MISSED_LABELS,
        missed_at(draft.missed),
        touch,
        menus,
        |s, n| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.missed = Missed::ALL[n];
            }
        },
    );
    let open = s.overlays.is_open(MISSED);
    line(t, ASLEEP, touch).child(
        picker(t, "crew-routine-missed-pick", ASLEEP, draft.missed.label(), open, locked, touch, |s| s.overlays.open(MISSED)),
    )
}

pub(super) fn edit(s: &mut State, get: fn(&mut Draft) -> &mut TextEdit) -> &mut TextEdit {
    let ui = &mut s.crew_ui.routines;
    match &mut ui.dialog {
        Some(draft) => get(draft),
        // The dialog closed under a key press already on its way.
        None => &mut ui.scratch,
    }
}

fn edit_name(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.name)
}
fn edit_time(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.time)
}
fn edit_dates(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.dates)
}
fn edit_every(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.every)
}
fn edit_message(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.message)
}

/// An app's trigger that this client can't read: it has only the host's words.
fn unread(draft: &Draft) -> bool {
    draft.from_app && !draft.event.picker.picked() && !draft.when_label.is_empty()
}

/// The schedule in words, or what the host calls it.
fn when_words(draft: &Draft) -> String {
    if draft.from_app {
        return if unread(draft) { draft.when_label.clone() } else { draft.event.short_words() };
    }
    match draft.picked() {
        Ok(when) => when.words(&device_zone(), local_time::date_at).unwrap_or_else(|| {
            let custom = when.repeat == Repeat::Custom;
            if custom { format!("Custom · {}", draft.when_label) } else { when.repeat.label().to_owned() }
        }),
        Err(_) => draft.when.repeat.label().to_owned(),
    }
}

/// When it runs next, so a schedule can be checked against the calendar.
fn next_words(draft: &Draft) -> Option<String> {
    let now = crate::ids::now_ms() as i64;
    let slots = draft.next(now)?;
    if slots.is_empty() {
        return Some("No runs in the next 7 days".to_owned());
    }
    let lead = if draft.off() { "Once it's on" } else { "Next" };
    Some(format!("{lead}: {}", local_time::slots_ahead(&slots, now)))
}

/// "At a time" or "From an app". Each side keeps what was typed until the dialog closes.
fn start_switch(t: &'static Tokens, draft: &Draft, touch: bool) -> El {
    let mut switch = Segmented::new("What starts it", &["At a time", "From an app"], usize::from(draft.from_app)).page(&[]);
    if touch {
        switch = switch.touch(sans(15.0, 500.0, 20.0));
    }
    switch.build(t, "crew-routine-start", false, |s: &mut State, n| {
        if let Some(draft) = s.crew_ui.routines.dialog.as_mut().filter(|draft| draft.saving.is_none()) {
            draft.set_from_app(n == 1);
        }
    })
}

/// What starts it, whole: the question, and for an app what is checked there. Second, what of that
/// is for More.
#[allow(clippy::too_many_arguments)]
fn when_part(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    m: &CrewMemberView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> (El, Vec<El>) {
    let words = when_words(draft);
    let fixed = !draft.from_app && draft.when.repeat == Repeat::Custom;
    let mut head = line(t, "When", touch);
    // A phone has no room for it beside the title, and the days come last.
    let below = (fixed && touch).then(|| under(note(t, &words, true).color(t.colors.foreground).key("crew-routine-when-fixed")));
    if fixed {
        head = head.children((!touch).then(|| value(t, &words, false).key("crew-routine-when-fixed")));
    } else if !draft.fresh {
        // What an app is checked for can be looked at from a device that can't change it.
        let still = locked && !draft.from_app;
        let toggle = |s: &mut State| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.toggle_when();
            }
        };
        // Unfolded, the rows under it say it. A trigger only the host can read is said nowhere else.
        head = head.child(if draft.when_open && !unread(draft) {
            let fold = Button::icon_only(&i::CHEVRONS_UP_DOWN, format!("When: {words}"), ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .side(if touch { 44.0 } else { 28.0 })
                .glyph(14.0)
                .disabled(still)
                .build(t);
            pressed(fold.key("crew-routine-when").expanded(true), still, toggle)
        } else {
            picker(t, "crew-routine-when", "When", &words, draft.when_open, still, touch, toggle)
        });
    }
    let mut out = col().key("crew-routine-when-row").w_full().child(head).children(below);
    let mut folded = Vec::new();
    if draft.when_open && !fixed {
        if !s.routines_locked() {
            out = out.child(row().w_full().px(14.0).pb(10.0).child(start_switch(t, draft, touch)));
        }
        if draft.from_app {
            let rows = routine_event_view::source_rows(s, t, draft, m, locked, touch, menus);
            out = out.children(rows.first);
            folded = rows.more;
        } else {
            out = out.child(when_picker(s, t, draft, locked, touch, menus));
        }
    } else if draft.from_app {
        let event = &draft.event;
        let looks = app_source_view::looks_for_words(&event.picker);
        out = out.children(looks.map(|words| under(note(t, &words, touch).key("crew-routine-sentence-when"))));
        // Whoever approves it sees all that the app is asked with, and under More by which name.
        out = out.children(event.details().map(|words| under(note(t, &words, touch).key("crew-routine-details-when"))));
    }
    if draft.from_app && draft.proposed {
        folded.extend(draft.event.raw_name().map(|words| under(note(t, &words, touch).key("crew-routine-raw-name")).pt(10.0)));
    }
    if let Some(next) = next_words(draft) {
        out = out.child(under(note(t, &next, touch).key("crew-routine-next")));
    }
    let skipped = draft.picked().ok().filter(|_| !draft.from_app).and_then(|when| when.skipped());
    out = out.children(skipped.map(|words| under(note(t, &words, touch).key("crew-routine-skipped"))));
    // For an app, When is wrong only about its hours, further down.
    if let Some((Field::When, why)) = draft.error.as_ref().filter(|_| !draft.from_app) {
        out = out.child(under(error(t, why, touch)));
    }
    (out, folded)
}

/// The picker that folds out under When: how often, then the fields that mode needs.
fn when_picker(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    let repeat = draft.when.repeat;
    let height = if touch { 44.0 } else { 28.0 };
    let field = |edit: &TextEdit, label: &str, hint: &str, width: f32| {
        let field = panel_field_h(t, edit, hint, touch, height).label(label.to_owned()).w(width);
        if locked { panel_field_disabled(t, field) } else { ringed(t, field) }
    };
    let word = |words: &str| {
        text(words.to_owned())
            .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0))
            .color(t.colors.muted_foreground)
    };
    let labels: Vec<&str> = Repeat::PICKS.iter().map(|r| r.label()).collect();
    choices_for(
        s,
        t,
        REPEAT,
        "crew-routine-repeat-pick",
        "How often",
        &labels,
        Repeat::PICKS.iter().position(|r| *r == repeat),
        touch,
        menus,
        |s, n| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.when.repeat = Repeat::PICKS[n];
                draft.error = None;
            }
        },
    );
    let mut fields = row().w_full().gap(8.0).items_center().flex_wrap().child(
        picker(
            t,
            "crew-routine-repeat-pick",
            "How often",
            repeat.label(),
            s.overlays.is_open(REPEAT),
            locked,
            touch,
            |s| s.overlays.open(REPEAT),
        ),
    );
    if repeat == Repeat::Month {
        fields = fields.child(word("on the")).child(
            field(&draft.dates, "Dates", "1, 15", 96.0).key("crew-routine-dates").on_edit_menu(edit_dates),
        );
    }
    match repeat {
        Repeat::Day | Repeat::Weekdays | Repeat::Week | Repeat::Month => {
            fields = fields.child(word("at")).child(
                field(&draft.time, "Time", "08:00", 72.0).key("crew-routine-time").on_edit_menu(edit_time),
            );
        }
        Repeat::Every => {
            let unit = if draft.when.every_hours { "hours" } else { "minutes" };
            choices_for(
                s,
                t,
                UNIT,
                "crew-routine-unit-pick",
                "Minutes or hours",
                &["minutes", "hours"],
                Some(usize::from(draft.when.every_hours)),
                touch,
                menus,
                |s, n| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.when.every_hours = n == 1;
                    }
                },
            );
            fields = fields
                .child(word("every"))
                .child(field(&draft.every, "How many", "30", 64.0).key("crew-routine-every").on_edit_menu(edit_every))
                .child(
                    picker(
                        t,
                        "crew-routine-unit-pick",
                        "Minutes or hours",
                        unit,
                        s.overlays.is_open(UNIT),
                        locked,
                        touch,
                        |s| s.overlays.open(UNIT),
                    ),
                );
        }
        Repeat::Once | Repeat::Custom => {}
    }
    let mut out = col().key("crew-routine-when-picker").w_full().px(14.0).pb(12.0).gap(10.0).child(fields);
    if repeat == Repeat::Week {
        out = out.child(row().key("crew-routine-days").role("group").label("Days").w_full().gap(6.0).flex_wrap().children(
            WEEK.iter().map(|day| {
                let day = *day;
                let on = draft.when.days.contains(&day);
                let chip = pressed_toggle(t, &WEEKDAYS[usize::from(day)][..3], on).key(format!("crew-routine-day-{day}"));
                if locked {
                    return chip.disabled(true).opacity(0.6);
                }
                chip.on_press(move |s: &mut State| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog
                        && !draft.when.days.remove(&day)
                    {
                        draft.when.days.insert(day);
                    }
                })
            }),
        ));
    }
    let device = device_zone();
    if !device.is_empty() && draft.when.other_zone(&device).is_some() {
        let here = Button::new("Use this device's time zone").variant(ButtonVariant::Ghost).disabled(locked);
        out = out.child(
            small_button(t, here, touch)
                .key("crew-routine-zone")
                .self_start()
                .on_press(move |s: &mut State| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.when.use_zone(&device);
                    }
                }),
        );
    }
    if repeat == Repeat::Once {
        let at = DateTimeField::new("crew-routine-at")
            .value(local_time::minute(draft.when.at))
            .label("Date and time")
            .day_first()
            .touch(touch)
            .open(!locked && s.overlays.is_open(DATE))
            .on_open(|s: &mut State| s.overlays.open(DATE))
            .on_change(|s: &mut State, next: Minute| {
                if let Some(draft) = &mut s.crew_ui.routines.dialog
                    && let Some(at) = local_time::moment_toward(next, draft.when.at)
                {
                    draft.when.at = at;
                }
            })
            .on_close(|s: &mut State| s.close(DATE))
            .build(t, menus);
        out = out.child(at);
    }
    out
}

fn what_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let c = &t.colors;
    let small = if touch { 15.0 } else { 12.0 };
    let left = MAX_MESSAGE_BYTES.saturating_sub(draft.message.text.len());
    let area = Textarea::new(&draft.message)
        .label("What to do")
        .placeholder("Total this week's sales and list the unpaid invoices")
        .rows(3)
        .coarse(touch)
        .disabled(locked)
        .build(t);
    let area = if locked { area } else { ringed(t, area) };
    let mut out = col()
        .key("crew-routine-what-row")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .child(text("What").font(sans(small, 500.0, 16.0)).color(c.foreground))
        .child(
            area.key("crew-routine-message")
                .w_full()
                .max_len(MAX_MESSAGE_BYTES)
                .on_edit_menu(edit_message)
                .on_input_change(|s: &mut State, _| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.message_changed();
                    }
                })
                .on_input_key(|s: &mut State, key, _| {
                    let send = key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd);
                    if send {
                        s.submit_routine(Then::Close);
                    }
                    send
                }),
        );
    if left <= NEAR_CAP {
        out = out.child(
            text(if left == 0 { "It can't be longer".to_owned() } else { format!("{left} characters left") })
                .key("crew-routine-message-count")
                .font(sans(if touch { 13.0 } else { 12.0 }, 400.0, 16.0))
                .color(if left == 0 { c.warning } else { c.muted_foreground })
                .self_end(),
        );
    }
    if let Some((Field::What, why)) = &draft.error {
        out = out.child(error(t, why, touch));
    }
    out
}

struct Buttons {
    try_it: El,
    /// "No thanks", while a suggestion waits.
    no: Option<El>,
    /// On a phone the sheet's ✕ is the Cancel.
    cancel: El,
    save: El,
}

fn buttons(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> Buttons {
    let looking = draft.waits.filter(|_| draft.looking());
    let locked = s.routines_locked() || draft.saving.is_some() || looking.is_some();
    let save = match (draft.saving, looking) {
        (Some(Then::Close), _) => "Saving…",
        (_, Some(Then::Close)) => "Checking…",
        _ if draft.turns_on => "Turn it on",
        _ => "Save",
    };
    let edited = !draft.turns_on && !draft.untouched();
    let try_it = match (draft.saving, looking) {
        (Some(Then::Try), _) => "Starting…",
        (_, Some(Then::Try)) => "Checking…",
        // Trying an edit stores it first, on a routine that may be on.
        _ if edited => "Save and try",
        _ => "Try it now",
    };
    // What is on its way to the host, or stored there already, is not taken back.
    let (way_out, go): (&str, fn(&mut State)) =
        if draft.saving.is_some() || draft.stored { ("Close", leave) } else { ("Cancel", close) };
    let button = |label: &str, variant: ButtonVariant| {
        Button::new(label).variant(variant).size(if touch { ButtonSize::Touch } else { ButtonSize::Sm })
    };
    let no = draft.waits_for_an_answer().then(|| {
        button("No thanks", ButtonVariant::Ghost)
            .disabled(locked)
            .build(t)
            .key("crew-routine-no")
            .on_press(|s: &mut State| s.decline_routine())
    });
    Buttons {
        try_it: button(try_it, ButtonVariant::Ghost)
            .disabled(locked)
            .build(t)
            .key("crew-routine-try")
            .on_press(|s: &mut State| s.submit_routine(Then::Try)),
        no,
        cancel: button(way_out, ButtonVariant::Secondary).build(t).key("crew-routine-cancel").on_press(go),
        save: button(save, ButtonVariant::Default)
            .disabled(locked)
            .build(t)
            .key("crew-routine-save")
            .on_press(|s: &mut State| s.submit_routine(Then::Close)),
    }
}
