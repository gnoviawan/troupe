//! The routine dialog: check what a member set up, write a new routine, or edit one. It asks when,
//! what, and for an app how often to look. The name is its title, and everything else is folded
//! under More. A centred dialog on a desktop window and a bottom sheet on a phone.

use model::crew_app_source::{plain, readable};
use model::crew_routines::{MAX_MESSAGE_BYTES, Missed};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::panel_styles::panel_field_state;
use ui::overlay::{Dialog, FieldMenu, MobileSheet};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Textarea};

use super::form_rows::{choices_for, error, line, more, note, ringed, value};
use super::keep_draft::{self, CHANGES, Form, NEW};
use super::routine_draft::{Draft, Field, Start};
use super::routine_parts::{ASLEEP, MISSED_LABELS, missed_at, picker};
use super::routines::Then;
use super::routines::who;
use super::routines::whose::Owner;
use super::{app_source_view, routine_event_view};
use crate::State;

#[path = "routine_page_view.rs"]
mod page_view;
#[path = "routine_when_view.rs"]
mod when_view;
use when_view::when_part;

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
        Some(home) => format!("{}'s proposal stays.", who::suggests(s, draft, home)),
        None if draft.routine.is_some() => "The routine stays as it was.".to_owned(),
        None if draft.unanswered => "It may be saved already. What is in this form is lost.".to_owned(),
        None => "It isn't saved yet, and what you filled in is lost.".to_owned(),
    }
}

/// A way out that can be pressed by mistake: Escape, a press beside it, the ✕ and a phone's Back.
/// While a save or a look at a page is on the wire there is nothing to ask, and the answer still
/// finds the words.
pub(super) fn leave(s: &mut State) {
    if s.crew_ui.routines.dialog.as_ref().is_some_and(|draft| draft.saving.is_some() || draft.looks_at_page()) {
        put_aside(s);
    } else {
        keep_draft::leave(s, &FORM);
    }
}

/// The page under the dialog went. What was filled in waits for the next time it opens, and so does a
/// form whose page is looked at, because the person was told that the look goes on.
pub(super) fn put_aside(s: &mut State) {
    let kept = s.crew_ui.routines.dialog.take().filter(|draft| draft.filled() || draft.looks_at_page());
    close(s);
    s.park_routine(kept);
}

/// Close the dialog and every menu it can open. A save on the wire still lands.
pub(super) fn close(s: &mut State) {
    keep_draft::closed(s);
    s.crew_ui.routines.dialog = None;
    let own = [who::WHO, who::ANSWERS, REPEAT, UNIT, MISSED, DATE, routine_event_view::EVERY];
    for menu in own.into_iter().chain(app_source_view::MENUS) {
        s.close(menu);
    }
}

/// `phone` is the window on a phone. Menus go in `menus`, over every surface.
pub(super) fn build(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>, menus: &mut Vec<El>) {
    let Some(draft) = &s.crew_ui.routines.dialog else { return };
    let Some(owner) = Owner::of(s, &draft.whose) else { return };
    let touch = phone.is_some();
    let title = if draft.fresh { "New routine" } else { "Routine" };
    let head = header(s, t, draft, owner, touch, menus);
    let body = body(s, t, draft, owner, touch, menus);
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
            // What a look finds would push up the fields of a sheet that is only as tall as its form.
            let steady = draft.is_page();
            let form = if steady { form.grow(1.0) } else { form };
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
            let inside = col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot);
            let sheet = MobileSheet::new("crew-routine", title).open(true).fill().close_button();
            let sheet = if steady { sheet.height(window.1 * 0.85).child(inside.grow(1.0)) } else { sheet.child(inside) };
            sheet.on_close(leave).build(t, window, layer);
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

/// Beside the buttons: that a try has nothing from the app or the page in it, or what a page needs
/// before it is on. It stands there and not on the form, whose end may be out of sight.
fn try_note(t: &Tokens, draft: &Draft, touch: bool) -> Option<El> {
    let page = &draft.page;
    let (key, words) = match draft.start {
        Start::Clock => return None,
        Start::App => ("crew-routine-try-note", "Runs once, with nothing from the app."),
        Start::Page if draft.saving == Some(Then::Close) && draft.turns_on => {
            ("crew-routine-saving", "Looking once more. You can close this.")
        }
        Start::Page if page.check_first && page.seen() && draft.turns_on => {
            ("crew-routine-check-first", "Look at what Troupe found, then turn it on.")
        }
        Start::Page if page.check_first && page.seen() => {
            ("crew-routine-check-first", "Look at what Troupe found, then save.")
        }
        Start::Page => ("crew-routine-try-note", "Runs once, with nothing from the page."),
    };
    let out = note(t, words, touch).key(key).shrink().min_w(0.0);
    Some(if key == "crew-routine-try-note" { out } else { out.role("status") })
}

/// The name, which is the title, and under it who the routine is for or who suggests it.
fn header(s: &State, t: &'static Tokens, draft: &Draft, owner: Owner, touch: bool, menus: &mut Vec<El>) -> El {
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
        .child(owner.face(s, if touch { 40.0 } else { 32.0 }, t.colors.popover))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(title)
                .children(failed)
                .child(who::line(s, t, draft, owner, locked, touch, menus)),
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

fn body(s: &State, t: &'static Tokens, draft: &Draft, owner: Owner, touch: bool, menus: &mut Vec<El>) -> Vec<El> {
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
    let place = match owner {
        Owner::Member(m) => format!("{}'s chat", m.name),
        Owner::Group(group) => group.name.clone(),
    };
    let locked = s.routines_locked() || draft.saving.is_some() || draft.looking();
    let (when, folded) = when_part(s, t, draft, owner, locked, touch, menus);
    // Before When, and never folded: without somebody who answers nothing comes of it.
    let answers = owner.group().map(|group| who::answers_row(s, t, draft, group, locked, touch, menus));
    let mut rows: Vec<El> = answers.into_iter().chain([when, what_row(t, draft, locked, touch)]).collect();
    if draft.start != Start::Clock {
        rows.push(routine_event_view::how_often(s, t, draft, locked, touch, menus));
    }
    rows.extend(page_view::found_row(s, t, draft, locked, touch));
    let answer = line(t, "Where the answer goes", touch).child(value(t, &place, touch));
    let open = draft.event.picker.more;
    if draft.is_page() {
        // A page is looked at again when the computer wakes, so nothing is left to fold away.
        rows.push(answer);
    } else {
        rows.push(more(t, "crew-routine-rest", open, Some(more_words(draft)), touch, |s| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.event.picker.more = !draft.event.picker.more;
            }
        }));
        if open {
            rows.extend(folded);
            rows.push(asleep_row(s, t, draft, locked, touch, menus));
            rows.push(answer);
        }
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
    if draft.is_app() && (draft.saving.is_some() || draft.looking()) {
        let app = draft.event.picker.app_name().unwrap_or("the app");
        let words = format!("Checking with {app}. This can take a few seconds.");
        out.push(note(t, &words, touch).key("crew-routine-saving").role("status"));
    }
    if let Some((Field::Form, why)) = &draft.error {
        out.push(error(t, why, touch).key("crew-routine-error"));
    } else if draft.tried {
        out.push(say("crew-routine-tried", format!("Running now. It posts in {place}.")));
    }
    out
}

/// How what is under More stands: "Limit: 20 · Run when it wakes".
fn more_words(draft: &Draft) -> String {
    let given = if draft.is_app() { draft.event.picker.other_details() } else { Vec::new() };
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
fn edit_message(s: &mut State) -> &mut TextEdit {
    edit(s, |d| &mut d.message)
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
    let page = draft.page.wanted.filter(|_| draft.looks_at_page());
    let locked = s.routines_locked() || draft.saving.is_some() || looking.is_some() || page.is_some();
    let save = match (draft.saving, looking) {
        (Some(Then::Close), _) => "Saving…",
        (_, Some(Then::Close)) => "Checking…",
        _ if page == Some(Then::Close) => "Looking…",
        _ if draft.turns_on => "Turn it on",
        _ => "Save",
    };
    let edited = !draft.turns_on && !draft.untouched();
    let try_it = match (draft.saving, looking) {
        (Some(Then::Try), _) => "Starting…",
        (_, Some(Then::Try)) => "Checking…",
        _ if page == Some(Then::Try) => "Looking…",
        // Trying an edit stores it first, on a routine that may be on.
        _ if edited => "Save and try",
        _ => "Try it now",
    };
    // What is on its way to the host, or stored there already, is not taken back.
    let (way_out, go): (&str, fn(&mut State)) =
        if draft.saving.is_some() || draft.stored || draft.looks_at_page() { ("Close", leave) } else { ("Cancel", close) };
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
