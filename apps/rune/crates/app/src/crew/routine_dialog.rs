//! The routine dialog (mockup 34): check what a member set up, write a new routine, or edit
//! one. A centred dialog on a desktop window and a bottom sheet on a phone.

use model::crew::{CrewMemberView, CrewPage};
use model::crew_routine_when::{Repeat, WEEK, WEEKDAYS};
use model::crew_routines::{MAX_MESSAGE_BYTES, MAX_NAME_CHARS, Missed};
use rune::{El, ScrollSpec, TextEdit, col, el, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::base::panel_styles::{panel_field_h, panel_field_state, pressed_toggle};
use ui::overlay::{DateTimeField, Dialog, FieldMenu, Minute, MobileSheet};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Segmented, Textarea};

use super::form_rows::{error, line, note, under, value};
use super::routine_draft::{Draft, Field};
use super::routine_parts::{FADE, MISSED_LABELS, choices, device_zone, missed_at, picker};
use super::routines::Then;
use super::{app_source_view, local_time, routine_event_view};
use crate::State;

/// Overlay key of the member menu.
const WHO: &str = "crew-routine-who";
const REPEAT: &str = "crew-routine-repeat";
const UNIT: &str = "crew-routine-unit";
const MISSED: &str = "crew-routine-missed";
const DATE: &str = "crew-routine-date";
/// The message counter shows once the text is this near the cap.
const NEAR_CAP: usize = MAX_MESSAGE_BYTES - 1024;

/// What of the window's height is not the form's: the margins, the header, the buttons and the gaps.
const AROUND: f32 = 32.0 + 50.0 + 24.0 + 36.0 + 32.0;

/// Close the dialog and every menu it can open. A save on the wire still lands.
pub(super) fn close(s: &mut State) {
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
    let body = body(s, t, draft, member, touch, menus);
    let [try_it, cancel, save] = buttons(s, t, draft, touch);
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
                // The sheet's own title already says "New routine", and Who names the member.
                .children((!draft.fresh).then(|| header(s, t, draft, member, true)))
                .children(body)
                .thin_bar(t);
            // Under the form, not in it: a long one scrolls and these stay in reach.
            let foot = col()
                .w_full()
                .px(28.0)
                .pt(12.0)
                .gap(8.0)
                .children(try_note(t, draft, true))
                // On a narrow phone the three do not fit in one row: the last two take the next.
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(8.0)
                        .items_center()
                        .child(try_it)
                        .child(row().grow(1.0).gap(8.0).items_center().justify_end().child(cancel).child(save)),
                );
            let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
            MobileSheet::new("crew-routine", title)
                .open(true)
                .fill()
                .child(col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot))
                .on_close(close)
                .build(t, window, layer);
        }
        None => {
            let mut dialog = Dialog::new("crew-routine", title).width(560.0).header(header(s, t, draft, member, false));
            if draft.from_app && draft.when_open {
                // Taller than most windows: it scrolls between the title and the buttons.
                let window = rune::memo::layout_size("overlay-root").map_or(900.0, |[_, h]| h);
                let form = col().key("crew-routine-form").w_full().max_h((window - AROUND).max(240.0)).gap(16.0);
                dialog = dialog.child(form.scroll(ScrollSpec { stick_bottom: false }).children(body).thin_bar(t));
            } else {
                for part in body {
                    dialog = dialog.child(part);
                }
            }
            dialog
                .footer(row().grow(1.0).min_w(0.0).gap(8.0).items_center().child(try_it).children(try_note(t, draft, false)))
                .footer(cancel)
                .footer(save)
                .open(true)
                .on_close(close)
                .build(t, layer);
        }
    }
}

/// A run nobody waited for has nothing from the app in it.
fn try_note(t: &Tokens, draft: &Draft, touch: bool) -> Option<El> {
    draft.from_app.then(|| note(t, "Runs once without an item.", touch).key("crew-routine-try-note").shrink().min_w(0.0))
}

fn header(s: &State, t: &Tokens, draft: &Draft, m: &CrewMemberView, touch: bool) -> El {
    let c = &t.colors;
    let size = if touch { 15.0 } else { 12.0 };
    let stored = draft.routine.as_ref().and_then(|id| s.crew_ui.routines.list.get(id));
    let (lead, rest) = match stored {
        _ if draft.replaces().is_some() => ("New routine".to_owned(), format!("for {}", m.name)),
        // Only a routine that answers this person's own sentence is from what they wrote.
        _ if draft.proposed && draft.sentence.is_some() => {
            (m.name.clone(), "set this up from what you wrote".to_owned())
        }
        _ if draft.proposed => (m.name.clone(), "suggests this routine".to_owned()),
        Some(routine) if !draft.fresh => (routine.name.clone(), format!("· {}", m.name)),
        _ => ("New routine".to_owned(), format!("for {}", m.name)),
    };
    row()
        .key("crew-routine-head")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(super::member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(text(lead).font(sans(size, 500.0, 16.0)).color(c.foreground).single_line().truncate_fade_width(FADE).shrink().min_w(0.0))
                .child(text(rest).font(sans(size, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate_fade_width(FADE).shrink().min_w(0.0)),
        )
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
    let locked = s.routines_locked() || draft.saving.is_some();
    let who = who_row(s, t, draft, m, locked, touch, menus);
    let then = line(t, "Then", touch).child(value(t, &format!("Posts in {}'s chat", m.name), touch));
    let missed = line(t, "If this computer is asleep", touch).child(
        picker(
            t,
            "crew-routine-missed-pick",
            "If this computer is asleep",
            draft.missed.label(),
            s.overlays.is_open(MISSED),
            locked,
            touch,
            |s| s.overlays.open(MISSED),
        ),
    );
    choices(
        s,
        t,
        MISSED,
        "crew-routine-missed-pick",
        "If this computer is asleep",
        &MISSED_LABELS,
        missed_at(draft.missed),
        menus,
        |s, n| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.missed = Missed::ALL[n];
            }
        },
    );
    let mut rows = vec![who, name_row(t, draft, locked, touch), when_row(s, t, draft, m, locked, touch, menus)];
    if draft.from_app && draft.when_open {
        rows.extend(routine_event_view::rows(s, t, draft, m, locked, touch, menus));
    }
    rows.extend([what_row(t, draft, locked, touch), then, missed]);
    out.push(card(t, "crew-routine-card", rows));
    if draft.off() {
        let words = if draft.turns_on {
            "This routine is off until you turn it on."
        } else {
            "This routine is off. Saving doesn't turn it on."
        };
        out.push(
            text(words)
                .key("crew-routine-off")
                .role("status")
                .font(sans(size, 400.0, 20.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    if draft.brings_back() {
        out.push(note(t, "Your earlier changes are here.", touch).key("crew-routine-resumed").role("status"));
    }
    if draft.from_app && draft.saving.is_some() {
        let app = draft.event.picker.app_name().unwrap_or("the app");
        let words = format!("Checking with {app}. This can take a few seconds.");
        out.push(note(t, &words, touch).key("crew-routine-saving").role("status"));
    }
    if let Some((Field::Form, why)) = &draft.error {
        out.push(error(t, why, touch).key("crew-routine-error"));
    } else if draft.tried {
        out.push(
            text(format!("Running now. It posts in {}'s chat.", m.name))
                .key("crew-routine-tried")
                .role("status")
                .font(sans(size, 400.0, 20.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    out
}

/// Who it is for. Schedule and Today are everyone's, so there another member can be picked until the
/// routine is turned on; a member's own tab is about them.
fn who_row(s: &State, t: &'static Tokens, draft: &Draft, m: &CrewMemberView, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    let out = line(t, "Who", touch).child(super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still));
    if !matches!(s.crew.crew_page, CrewPage::Schedule | CrewPage::Today) || !draft.can_move() || s.crew.members.len() < 2 {
        return out.child(value(t, &m.name, touch));
    }
    let ids: Vec<String> = s.crew.members.iter().map(|m| m.id.clone()).collect();
    let names: Vec<&str> = s.crew.members.iter().map(|m| m.name.as_str()).collect();
    let picked = ids.iter().position(|id| *id == m.id);
    choices(s, t, WHO, "crew-routine-who-pick", "Who", &names, picked, menus, move |s, n| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.set_member(&ids[n]);
        }
    });
    out.child(
        picker(t, "crew-routine-who-pick", "Who", &m.name, s.overlays.is_open(WHO), locked, touch, |s| s.overlays.open(WHO)),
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

/// The schedule in words, or what the host calls it.
fn when_words(draft: &Draft) -> String {
    if draft.from_app {
        // A trigger this client can't read has only the host's words.
        let unread = !draft.event.picker.picked() && !draft.when_label.is_empty();
        return if unread { draft.when_label.clone() } else { draft.event.short_words() };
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
    let slots: Vec<String> = slots.into_iter().map(|at| local_time::slot(at, now)).collect();
    let lead = if draft.off() { "Once it's on" } else { "Next" };
    Some(format!("{lead}: {}", slots.join(", then ")))
}

/// The routine's name, which the member reads with every run. A long one is spelled out under
/// its field.
fn name_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let size = if touch { 15.0 } else { 12.0 };
    let field = panel_field_state(t, &draft.name, "What to call it", touch, locked)
        .key("crew-routine-name")
        .label("Name")
        .grow(1.0)
        .min_w(0.0)
        .on_edit_menu(edit_name)
        .on_input_change(|s: &mut State, _| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.name_changed();
            }
        });
    let mut out = col().key("crew-routine-name-row").w_full().child(
        row()
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .py(8.0)
            .gap(24.0)
            .items_center()
            .child(text("Name").font(sans(size, 500.0, 16.0)).color(t.colors.foreground).single_line())
            .child(field),
    );
    let fits = if touch { MAX_NAME_CHARS / 3 } else { MAX_NAME_CHARS * 3 / 4 };
    if draft.name.text.chars().count() > fits {
        out = out.child(under(
            text(draft.name.text.clone())
                .key("crew-routine-name-whole")
                .font(sans(size, 400.0, 18.0))
                .color(t.colors.muted_foreground)
                .wrap_anywhere(),
        ));
    }
    if let Some((Field::Name, why)) = &draft.error {
        out = out.child(under(error(t, why, touch)));
    }
    out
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

#[allow(clippy::too_many_arguments)]
fn when_row(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    m: &CrewMemberView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> El {
    let head = line(t, "When", touch);
    let words = when_words(draft);
    let fixed = !draft.from_app && draft.when.repeat == Repeat::Custom;
    let mut out = col().key("crew-routine-when-row").w_full();
    if fixed {
        out = out.child(head.child(value(t, &words, touch).key("crew-routine-when-fixed")));
    } else {
        out = out.child(
            // What an app is checked for can be looked at from a device that can't change it.
            head.child(picker(
                t,
                "crew-routine-when",
                "When",
                &words,
                draft.when_open,
                locked && !draft.from_app,
                touch,
                |s: &mut State| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.toggle_when();
                    }
                },
            )),
        );
    }
    if let Some(sentence) = draft.event.sentence(&m.name, &device_zone()).filter(|_| draft.from_app) {
        out = out.child(under(note(t, &sentence, touch).key("crew-routine-sentence-when")));
        // Unfolded, they are fields further down.
        if let Some(details) = draft.event.details(draft.proposed).filter(|_| !draft.when_open) {
            out = out.child(under(note(t, &details, touch).key("crew-routine-details-when")));
        }
    }
    if draft.when_open && !fixed {
        if !s.routines_locked() {
            out = out.child(row().w_full().px(14.0).pb(10.0).child(start_switch(t, draft, touch)));
        }
        if !draft.from_app {
            out = out.child(when_picker(s, t, draft, locked, touch, menus));
        }
    }
    if let Some(next) = next_words(draft) {
        out = out.child(under(
            text(next)
                .key("crew-routine-next")
                .font(sans(if touch { 13.0 } else { 12.0 }, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        ));
    }
    // With its rows unfolded, the cadence or the hours it is about are further down.
    let below = draft.from_app && draft.when_open;
    if let Some((Field::When, why)) = draft.error.as_ref().filter(|_| !below) {
        out = out.child(under(error(t, why, touch)));
    }
    out
}

/// The picker that folds out under When: how often, then the fields that mode needs.
fn when_picker(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    let repeat = draft.when.repeat;
    let height = if touch { 44.0 } else { 28.0 };
    let field = |edit: &TextEdit, label: &str, hint: &str, width: f32| {
        let mut field = panel_field_h(t, edit, hint, touch, height).label(label.to_owned()).w(width);
        if locked {
            field = field.disabled(true).opacity(0.6);
        }
        field
    };
    let word = |words: &str| {
        text(words.to_owned())
            .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0))
            .color(t.colors.muted_foreground)
    };
    let labels: Vec<&str> = Repeat::PICKS.iter().map(|r| r.label()).collect();
    choices(
        s,
        t,
        REPEAT,
        "crew-routine-repeat-pick",
        "How often",
        &labels,
        Repeat::PICKS.iter().position(|r| *r == repeat),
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
            choices(
                s,
                t,
                UNIT,
                "crew-routine-unit-pick",
                "Minutes or hours",
                &["minutes", "hours"],
                Some(usize::from(draft.when.every_hours)),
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
        out = out.child(
            Button::new("Use this device's time zone")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .disabled(locked)
                .build(t)
                .key("crew-routine-zone")
                .self_start()
                .min_h(height)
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
    let bytes = draft.message.text.len();
    let mut out = col()
        .key("crew-routine-what-row")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .child(text("What").font(sans(small, 500.0, 16.0)).color(c.foreground))
        .child(
            Textarea::new(&draft.message)
                .label("What to do")
                .placeholder("Total this week's sales and list the unpaid invoices")
                .rows(3)
                .coarse(touch)
                .disabled(locked)
                .build(t)
                .key("crew-routine-message")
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
    if bytes >= NEAR_CAP {
        out = out.child(
            text(format!("{bytes} of {MAX_MESSAGE_BYTES} bytes"))
                .key("crew-routine-message-count")
                .font(sans(if touch { 13.0 } else { 11.0 }, 400.0, 16.0))
                .color(if bytes >= MAX_MESSAGE_BYTES { c.warning } else { c.muted_foreground })
                .self_end(),
        );
    }
    if let Some((Field::What, why)) = &draft.error {
        out = out.child(error(t, why, touch));
    }
    out
}

/// Try it now, Cancel, and the button that finishes.
fn buttons(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> [El; 3] {
    let locked = s.routines_locked() || draft.saving.is_some();
    let height = if touch { 44.0 } else { 36.0 };
    let save = match draft.saving {
        Some(Then::Close) => "Saving…",
        _ if draft.turns_on => "Turn it on",
        _ => "Save",
    };
    let edited = !draft.turns_on && !draft.untouched();
    let try_it = match draft.saving {
        Some(Then::Try) => "Starting…",
        // Trying an edit stores it first, on a routine that may be on.
        _ if edited => "Save and try",
        _ => "Try it now",
    };
    // What is on its way to the host, or stored there already, is not taken back.
    let leave = if draft.saving.is_some() || draft.stored { "Close" } else { "Cancel" };
    [
        Button::new(try_it)
            .variant(ButtonVariant::Ghost)
            .disabled(locked)
            .build(t)
            .key("crew-routine-try")
            .min_h(height)
            .on_press(|s: &mut State| s.submit_routine(Then::Try)),
        Button::new(leave)
            .variant(ButtonVariant::Secondary)
            .build(t)
            .key("crew-routine-cancel")
            .min_h(height)
            .on_press(close),
        Button::new(save)
            .disabled(locked)
            .build(t)
            .key("crew-routine-save")
            .min_h(height)
            .on_press(|s: &mut State| s.submit_routine(Then::Close)),
    ]
}
