//! What the routine dialog asks when an app starts the routine: what is checked, and for an app or a
//! page how often to look, between which hours.

use model::crew::CrewMemberView;
use model::crew_routine_event::{CADENCES, often_words};
use model::crew_routine_page;
use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h};
use ui::overlay::FieldMenu;
use ui::type_::sans;
use ui::{Button, ButtonVariant, Switch, SwitchSize};

use super::app_source_view::{self, Rows};
use super::form_rows::{choices_for, error, line, note, part, picker, pressed, ringed, small_button, under};
use super::routine_dialog::edit;
use super::routine_draft::{Draft, Field};
use super::routine_event::{HOST, Rhythm};
use super::routine_parts::device_zone;
use crate::State;

/// Overlay key of the "How often to look" menu.
pub(super) const EVERY: &str = "crew-routine-check-every";
const HOW_OFTEN: &str = "How often to look";

/// "Every 10 minutes", "Every hour", "Once a day".
fn cadence_words(ms: u64) -> String {
    let mut words = often_words(ms);
    words[..1].make_ascii_uppercase();
    words
}

/// What is checked, for the When, and what of it is folded under More.
pub(super) fn source_rows(
    s: &State,
    t: &'static Tokens,
    draft: &Draft,
    m: &CrewMemberView,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> Rows {
    let source = &draft.event.picker;
    let mut out = app_source_view::rows(s, t, HOST, source, &m.name, locked, touch, menus);
    if source.differs() {
        let words = "Troupe takes note of what is there first. Only newer items start it.";
        out.first.push(under(note(t, words, touch).key("crew-routine-source-differs").role("status")));
    }
    out
}

/// The rhythm of the side on screen.
fn rhythm(draft: &Draft) -> &Rhythm {
    if draft.is_page() { &draft.page.rhythm } else { &draft.event.rhythm }
}

fn rhythm_of(draft: &mut Draft) -> &mut Rhythm {
    if draft.is_page() { &mut draft.page.rhythm } else { &mut draft.event.rhythm }
}

/// How often the app or the page is looked at, and between which hours: one question.
pub(super) fn how_often(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool, menus: &mut Vec<El>) -> El {
    let every = rhythm(draft).every_ms;
    let mut offered = if draft.is_page() { crew_routine_page::CADENCES.to_vec() } else { CADENCES.to_vec() };
    // A member may have set another one up. It stays until a person picks one of these.
    if !offered.contains(&every) {
        offered.push(every);
        offered.sort_unstable();
    }
    let names: Vec<String> = offered.iter().map(|ms| cadence_words(*ms)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let at = offered.iter().position(|ms| *ms == every);
    choices_for(s, t, EVERY, "crew-routine-every-pick", HOW_OFTEN, &names, at, touch, menus, move |s, n| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            rhythm_of(draft).every_ms = offered[n];
            draft.error = None;
        }
    });
    let words = cadence_words(every);
    let open = s.overlays.is_open(EVERY);
    let pick = picker(t, "crew-routine-every-pick", HOW_OFTEN, &words, open, locked, touch, |s| s.overlays.open(EVERY));
    col()
        .key("crew-routine-often-row")
        .w_full()
        .child(line(t, HOW_OFTEN, touch).child(pick))
        .child(hours_row(t, draft, locked, touch))
}

fn hours_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let rhythm = rhythm(draft);
    let on = rhythm.between;
    let switch = Switch::new(on)
        .size(if touch { SwitchSize::Default } else { SwitchSize::Sm })
        .label("Only between two times")
        .disabled(locked)
        .build(t)
        .key("crew-routine-between");
    let head = part(t, "Only between two times", touch).child(pressed(switch, locked, move |s| {
        if let Some(draft) = &mut s.crew_ui.routines.dialog {
            rhythm_of(draft).between = !on;
            draft.error = None;
        }
    }));
    let mut out = col().key("crew-routine-between-row").w_full().child(head);
    if on {
        let field = |value: &TextEdit, label: &str, key: &str, get: fn(&mut Draft) -> &mut TextEdit| {
            let field = panel_field_h(t, value, "08:00", touch, if touch { 44.0 } else { 28.0 }).label(label.to_owned());
            let field = if locked {
                panel_field_disabled(t, field)
            } else {
                ringed(t, field).on_edit_menu(move |s: &mut State| edit(s, get)).on_input_change(|s: &mut State, _| {
                    if let Some(draft) = &mut s.crew_ui.routines.dialog {
                        draft.error = None;
                    }
                })
            };
            field.key(key.to_owned()).w(72.0)
        };
        let to = text("to").font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground);
        let device = device_zone();
        let away = rhythm.zone.as_ref().filter(|zone| **zone != device);
        out = out.child(
            row()
                .w_full()
                .px(14.0)
                .pb(10.0)
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(field(&rhythm.from, "From", "crew-routine-from", |draft| &mut rhythm_of(draft).from))
                .child(to)
                .child(field(&rhythm.to, "To", "crew-routine-to", |draft| &mut rhythm_of(draft).to))
                .children(away.map(|zone| note(t, &format!("in {zone}"), touch).key("crew-routine-hours-zone"))),
        );
        if away.is_some() && !device.is_empty() {
            let here = Button::new("Use this device's time zone").variant(ButtonVariant::Ghost).disabled(locked);
            let here = small_button(t, here, touch).key("crew-routine-hours-here");
            out = out.child(under(pressed(here, locked, move |s| {
                if let Some(draft) = &mut s.crew_ui.routines.dialog {
                    rhythm_of(draft).zone = Some(device.clone());
                }
            })));
        }
    }
    if let Some((Field::When, why)) = &draft.error {
        out = out.child(under(error(t, why, touch)));
    }
    out
}
