//! The When of the routine dialog: which of the three ways starts it, and what that way asks.

use model::crew_routine_when::{Repeat, WEEK, WEEKDAYS};
use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h, pressed_toggle};
use ui::overlay::{DateTimeField, FieldMenu, Minute};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Segmented};

use super::{DATE, REPEAT, UNIT, edit, page_view};
use crate::State;
use crate::crew::form_rows::{choices_for, error, line, note, pressed, ringed, small_button, under, value};
use crate::crew::page::is_small_phone;
use crate::crew::routine_draft::{Draft, Field, Start};
use crate::crew::routine_parts::{device_zone, picker};
use crate::crew::routines::who;
use crate::crew::routines::whose::Owner;
use crate::crew::{app_source_view, local_time, routine_event_view};

/// A trigger that this client can't read: it has only the host's words.
fn unread(draft: &Draft) -> bool {
    match draft.start {
        Start::Clock => false,
        Start::App => !draft.event.picker.picked() && !draft.when_label.is_empty(),
        Start::Page => draft.page.unread(),
    }
}

/// The schedule in words, or what the host calls it.
fn when_words(draft: &Draft) -> String {
    match draft.start {
        _ if unread(draft) => return draft.when_label.clone(),
        Start::App => return draft.event.short_words(),
        Start::Page => return draft.page.short_words(),
        Start::Clock => {}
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

/// "At a time", "From an app" or, where the host can watch one, "A web page". Each side keeps what
/// was typed until the dialog closes.
fn start_switch(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> El {
    let ways: [(Start, &str); 3] = match (touch, is_small_phone()) {
        (false, _) => [(Start::Clock, "At a time"), (Start::App, "From an app"), (Start::Page, "A web page")],
        (true, false) => [(Start::Clock, "At a time"), (Start::App, "From an app"), (Start::Page, "A page")],
        (true, true) => [(Start::Clock, "Time"), (Start::App, "App"), (Start::Page, "Page")],
    };
    let pages = s.crew_ui.routines.list.watches_pages() || draft.is_page();
    let ways = if pages { ways.as_slice() } else { &ways[..2] };
    let names: Vec<&str> = ways.iter().map(|(_, name)| *name).collect();
    let starts: Vec<Start> = ways.iter().map(|(start, _)| *start).collect();
    let at = starts.iter().position(|start| *start == draft.start).unwrap_or(0);
    let mut switch = Segmented::new("What starts it", &names, at).page(&[]);
    if touch {
        switch = switch.touch(sans(15.0, 500.0, 20.0));
    }
    switch.build(t, "crew-routine-start", false, move |s: &mut State, n| {
        if let Some(draft) = s.crew_ui.routines.dialog.as_mut().filter(|draft| draft.saving.is_none()) {
            draft.set_start(starts[n]);
        }
    })
}

/// What starts it, whole: the question, and for an app or a page what is looked at there. Second,
/// what of that is for More.
#[allow(clippy::too_many_arguments)]
pub(super) fn when_part(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    owner: Owner,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> (El, Vec<El>) {
    let words = when_words(draft);
    let fixed = draft.start == Start::Clock && draft.when.repeat == Repeat::Custom;
    let mut head = line(t, "When", touch);
    if draft.fresh && owner.group().is_some() {
        head = head.py(0.0).min_h(who::when_height(touch));
    }
    // A phone has no room for it beside the title, and the days come last.
    let below = (fixed && touch).then(|| under(note(t, &words, true).color(t.colors.foreground).key("crew-routine-when-fixed")));
    if fixed {
        head = head.children((!touch).then(|| value(t, &words, false).key("crew-routine-when-fixed")));
    } else if !draft.fresh {
        // What an app is checked for can be looked at from a device that can't change it.
        let still = locked && draft.start == Start::Clock;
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
        // Apps are a teammate's own, so a group has nothing to switch.
        if !s.routines_locked() && owner.group().is_none() {
            out = out.child(row().w_full().px(14.0).pb(10.0).child(start_switch(s, t, draft, touch)));
        }
        if draft.is_page() {
            out = out.children(page_view::rows(s, t, draft, locked, touch));
        } else if draft.is_app() && let Owner::Member(m) = owner {
            let rows = routine_event_view::source_rows(s, t, draft, m, locked, touch, menus);
            out = out.children(rows.first);
            folded = rows.more;
        } else {
            out = out.child(when_picker(s, t, draft, locked, touch, menus));
        }
    } else if draft.is_page() {
        out = out.children(page_view::folded(s, t, draft, locked, touch));
    } else if draft.is_app() {
        let event = &draft.event;
        let looks = app_source_view::looks_for_words(&event.picker);
        out = out.children(looks.map(|words| under(note(t, &words, touch).key("crew-routine-sentence-when"))));
        // Whoever approves it sees all that the app is asked with, and under More by which name.
        out = out.children(event.details().map(|words| under(note(t, &words, touch).key("crew-routine-details-when"))));
    }
    if draft.is_app() && draft.proposed {
        folded.extend(draft.event.raw_name().map(|words| under(note(t, &words, touch).key("crew-routine-raw-name")).pt(10.0)));
    }
    if let Some(next) = next_words(draft) {
        out = out.child(under(note(t, &next, touch).key("crew-routine-next")));
    }
    let skipped = draft.picked().ok().filter(|_| draft.start == Start::Clock).and_then(|when| when.skipped());
    out = out.children(skipped.map(|words| under(note(t, &words, touch).key("crew-routine-skipped"))));
    // For an app and a page, When is wrong only about the hours, further down.
    if let Some((Field::When, why)) = draft.error.as_ref().filter(|_| draft.start == Start::Clock) {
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

fn edit_time(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.time)
}
fn edit_dates(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.dates)
}
fn edit_every(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.every)
}
