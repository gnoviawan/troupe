//! The rows of a routine an app starts, under its When: what is checked, how often, and between
//! which hours.

use model::crew::CrewMemberView;
use model::crew_routine_event::{CADENCES, every_words};
use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h};
use ui::overlay::FieldMenu;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::app_source_view;
use super::form_rows::{choices, error, line, note, picker, under};
use super::routine_dialog::edit;
use super::routine_draft::{Draft, Field};
use super::routine_event::HOST;
use super::routine_parts::device_zone;
use crate::State;

/// Overlay key of the "Check every" menu.
pub(super) const EVERY: &str = "crew-routine-check-every";

pub(super) fn rows(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    m: &CrewMemberView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> Vec<El> {
    let source = &draft.event.picker;
    let mut out = app_source_view::rows(s, t, HOST, source, &m.name, locked, touch, menus);
    if source.differs() {
        let words = "Troupe takes note of what is there first. Only newer items start it.";
        out.push(row().key("crew-routine-source-differs").role("status").w_full().px(14.0).py(10.0).child(note(t, words, touch)));
    }
    out.push(every_row(s, t, draft, locked, touch, menus));
    out.push(hours_row(t, draft, locked, touch));
    out
}

fn every_row(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    let every = draft.event.every_ms;
    let mut offered = CADENCES.to_vec();
    // A member may have set another one up. It stays until a person picks one of these.
    if !offered.contains(&every) {
        offered.push(every);
        offered.sort_unstable();
    }
    let names: Vec<String> = offered.iter().map(|ms| every_words(*ms)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let at = offered.iter().position(|ms| *ms == every);
    choices(s, t, EVERY, "crew-routine-every-pick", "Check every", &names, at, menus, move |s, n| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            draft.event.every_ms = offered[n];
            draft.error = None;
        }
    });
    line(t, "Check every", touch).child(
        picker(t, "crew-routine-every-pick", "Check every", &every_words(every), s.overlays.is_open(EVERY), locked, touch)
            .on_press(|s: &mut State| s.overlays.open(EVERY)),
    )
}

fn hours_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let event = &draft.event;
    let on = event.between;
    let head = line(t, "Only between", touch).child(
        Switch::new(on)
            .size(if touch { SwitchSize::Default } else { SwitchSize::Sm })
            .label("Only between two times")
            .disabled(locked)
            .build(t)
            .key("crew-routine-between")
            .on_press(move |s: &mut State| {
                if let Some(draft) = &mut s.crew_ui.routines.dialog {
                    draft.event.between = !on;
                    draft.error = None;
                }
            }),
    );
    let mut out = col().key("crew-routine-between-row").w_full().child(head);
    if on {
        let field = |value: &TextEdit, label: &str, key: &str, get: fn(&mut Draft) -> &mut TextEdit| {
            let field = panel_field_h(t, value, "08:00", touch, if touch { 44.0 } else { 28.0 }).label(label.to_owned());
            let field = if locked {
                panel_field_disabled(t, field)
            } else {
                field.on_edit_menu(move |s: &mut State| edit(s, get)).on_input_change(|s: &mut State, _| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.error = None;
                    }
                })
            };
            field.key(key.to_owned()).w(72.0)
        };
        let to = text("to").font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground);
        let device = device_zone();
        let away = event.zone.as_ref().filter(|zone| **zone != device);
        out = out.child(
            row()
                .w_full()
                .px(14.0)
                .pb(10.0)
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(field(&event.from, "From", "crew-routine-from", |draft| &mut draft.event.from))
                .child(to)
                .child(field(&event.to, "To", "crew-routine-to", |draft| &mut draft.event.to))
                .children(away.map(|zone| note(t, &format!("in {zone}"), touch).key("crew-routine-hours-zone"))),
        );
        if away.is_some() && !device.is_empty() {
            out = out.child(under(
                Button::new("Use this device's time zone")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .disabled(locked)
                    .build(t)
                    .key("crew-routine-hours-here")
                    .min_h(if touch { 44.0 } else { 28.0 })
                    .on_press(move |s: &mut State| {
                        if let Some(draft) = &mut s.crew_ui.routines.dialog {
                            draft.event.zone = Some(device.clone());
                        }
                    }),
            ));
        }
    }
    if let Some((Field::When, why)) = &draft.error {
        out = out.child(under(error(t, why, touch)));
    }
    out
}
