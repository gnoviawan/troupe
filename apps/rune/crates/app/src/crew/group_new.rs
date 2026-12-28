//! The new group form (mockup 20): a centred dialog on a desktop window, a sheet on a phone.

use model::crew::CrewMemberView;
use model::crew_groups::{MAX_NAME_CHARS, MIN_HOPS};
use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, FieldMenu, MobileSheet};
use ui::ThinBar as _;
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Switch, SwitchSize};

use super::group_parts::{
    ACTS, ACTS_NOTE, ANSWERS, ANSWERS_NOTE, Answerers, HOPS, HOPS_NOTE, at_once, before_acting, hop_labels, new_group_notes,
    setting,
};
use super::groups::{Answers, Draft, NEW_ANSWERS, NEW_HOPS};
use super::keep_draft::{Form, NEW, leave, question};
use super::routine_parts::{FADE, choices, picker};
use crate::State;

const TITLE: &str = "New group";
const NOTE: &str = "A shared chat where teammates work together on one job.";
const WHO: &str = "Who's in it";
const FACE: f32 = 28.0;
/// More teammates than this have a search over them.
const LONG_CREW: usize = 8;
/// Six rows and a half, so that a long list is seen to go on.
const LIST: f32 = 286.0;

/// The form as something that is not lost by one wrong press.
pub(super) static FORM: Form = Form {
    key: "crew-group-throw-away",
    title: |_| NEW,
    lost: |_| "The group isn't made yet, and what you filled in is lost.".to_owned(),
    filled: |s| s.crew_ui.groups.draft.as_ref().is_some_and(Draft::filled),
    close: State::close_new_group,
};

/// `phone` is the window on a phone. Menus go in `menus`, over the form.
pub(super) fn build(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>, menus: &mut Vec<El>) {
    let Some(draft) = &s.crew_ui.groups.draft else { return };
    let c = &t.colors;
    let touch = phone.is_some();
    let mut body = vec![name_field(t, draft, touch), who_field(s, t, draft, touch), rules(s, t, draft, touch, menus)];
    if let Some(why) = &draft.error {
        body.push(
            text(why.clone())
                .key("crew-group-error")
                .role("alert")
                .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 18.0))
                .color(c.destructive)
                .wrap(),
        );
    }
    let [cancel, create] = buttons(s, t, draft, touch);
    match phone {
        Some(window) => {
            let note = text(NOTE).font(sans(15.0, 400.0, 20.0)).color(c.muted_foreground).wrap();
            MobileSheet::new("crew-group-form", TITLE)
                .open(true)
                .child(
                    col()
                        .w_full()
                        .gap(18.0)
                        .px(16.0)
                        .pb(16.0)
                        .child(note)
                        .children(body)
                        .child(row().w_full().gap(8.0).justify_end().child(cancel).child(create)),
                )
                .on_close(|s: &mut State| leave(s, &FORM))
                .build(t, window, layer);
        }
        None => {
            let header = col()
                .w_full()
                .gap(2.0)
                .child(text(TITLE).font(sans(14.0, 500.0, 20.0)).color(c.foreground).role("heading"))
                .child(text(NOTE).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap());
            let mut dialog = Dialog::new("crew-group-form", TITLE).width(560.0).header(header);
            for part in body {
                dialog = dialog.child(part);
            }
            dialog
                .footer(cancel)
                .footer(create)
                .open(true)
                .on_close(|s: &mut State| leave(s, &FORM))
                .build(t, layer);
        }
    }
    question(s, t, &FORM, touch, menus);
}

fn labelled(t: &Tokens, label: &str, touch: bool, field: El) -> El {
    let label = text(label.to_owned())
        .font(sans(if touch { 15.0 } else { 12.0 }, 500.0, 16.0))
        .color(t.colors.secondary_foreground);
    col().w_full().gap(6.0).child(label).child(field)
}

fn edit_name(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.groups;
    match &mut ui.draft {
        Some(draft) => &mut draft.name,
        // The form closed under a key press already on its way.
        None => &mut ui.scratch,
    }
}

fn name_field(t: &'static Tokens, draft: &Draft, touch: bool) -> El {
    let field = Input::new(&draft.name)
        .label("Name")
        .placeholder("What to call it")
        .coarse(touch)
        .disabled(draft.saving)
        .build(t)
        .key("crew-group-name")
        .max_len(MAX_NAME_CHARS)
        .autofocus()
        .on_edit_menu(edit_name)
        .on_input_change(|s: &mut State, _| {
            if let Some(draft) = &mut s.crew_ui.groups.draft {
                draft.error = None;
            }
        })
        .on_input_key(|s: &mut State, key, _| {
            let send = key.key == rune::Key::Enter;
            if send {
                s.crew_create_group();
            }
            send
        });
    labelled(t, "Name", touch, field)
}

fn edit_find(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.groups;
    match &mut ui.draft {
        Some(draft) => &mut draft.find,
        None => &mut ui.scratch,
    }
}

/// The crew as one list with a switch on each row, and a search over it for more than
/// [`LONG_CREW`]. On a desktop window a long list scrolls inside the form; a sheet scrolls whole.
fn who_field(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> El {
    let c = &t.colors;
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    let quiet = |words: String| text(words).font(sans(size, 400.0, line)).color(c.muted_foreground);
    let count = match draft.picked.len() {
        0 | 1 => "Pick 2 or more".to_owned(),
        n => format!("{n} picked"),
    };
    let heading = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(WHO).font(sans(size, 500.0, line)).color(c.secondary_foreground).grow(1.0).min_w(0.0))
        .child(quiet(count).key("crew-group-picked").role("status"));
    let long = s.crew.members.len() > LONG_CREW;
    let words = if long { draft.find.text.trim().to_lowercase() } else { String::new() };
    let found = |m: &&CrewMemberView| [&m.name, &m.job].iter().any(|part| part.to_lowercase().contains(&words));
    let people: Vec<El> = s.crew.members.iter().filter(found).map(|m| person(s, t, m, draft, touch)).collect();
    let list = if people.is_empty() {
        quiet(format!("No teammate matches \"{}\".", draft.find.text.trim())).key("crew-group-find-none").wrap().px(14.0).py(14.0)
    } else {
        let list = col().key("crew-group-people").w_full().children(people);
        if touch { list } else { list.max_h(LIST).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t) }
    };
    let find = long.then(|| {
        Input::new(&draft.find)
            .label("Search your crew")
            .placeholder("Search by name or job")
            .coarse(touch)
            .disabled(draft.saving)
            .build(t)
            .key("crew-group-find")
            .on_edit_menu(edit_find)
    });
    let list = card(t, "crew-group-who", vec![list]).role("group").label(WHO);
    col().w_full().gap(6.0).child(heading).children(find).child(list)
}

/// A face, a name and a job, with the switch at the right end. The whole row is the switch.
fn person(s: &State, t: &'static Tokens, m: &CrewMemberView, draft: &Draft, touch: bool) -> El {
    let c = &t.colors;
    let on = draft.picked.contains(&m.id);
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    let words = |words: &str, weight: f32, ink: rune::Color| {
        text(words.to_owned()).font(sans(size, weight, line)).color(ink).single_line().truncate_fade_width(FADE)
    };
    let label = if m.job.is_empty() { m.name.clone() } else { format!("{}, {}", m.name, m.job) };
    let out = row()
        .key(format!("crew-group-pick-{}", m.id))
        .role("switch")
        .label(label)
        .checked(on)
        .w_full()
        .min_h(44.0)
        .shrink_by(0.0)
        .px(14.0)
        .py(5.0)
        .gap(10.0)
        .items_center()
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(super::member_view::avatar_on_page(s, m, FACE, ui::crew_face::Motion::Still))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(words(&m.name, 500.0, c.foreground))
                .children((!m.job.is_empty()).then(|| words(&m.job, 400.0, c.muted_foreground))),
        )
        .child(
            Switch::new(on)
                .size(if touch { SwitchSize::Default } else { SwitchSize::Sm })
                .disabled(draft.saving)
                .decorative()
                .build(t)
                .shrink_by(0.0),
        );
    if draft.saving {
        return out.disabled(true);
    }
    let id = m.id.clone();
    out.hover(c.row_hover).hover_group_pointer().focusable(true).on_press(move |s: &mut State| {
        if let Some(draft) = &mut s.crew_ui.groups.draft {
            draft.toggle(&id);
        }
    })
}

fn rules(s: &State, t: &'static Tokens, draft: &Draft, touch: bool, menus: &mut Vec<El>) -> El {
    let locked = draft.saving;
    let who = Answerers::of(s, &draft.picked, draft.lead());
    let answers = picker(
        t,
        "crew-group-new-answers-pick",
        ANSWERS,
        if draft.picked.is_empty() { "Whoever you pick first" } else { who.value() },
        s.overlays.is_open(NEW_ANSWERS),
        locked || draft.picked.is_empty(),
        touch,
        |s| s.overlays.open(NEW_ANSWERS),
    );
    // On a phone it stands under its words, and is as wide as what it says.
    let answers = if touch { row().w_full().child(answers) } else { answers };
    let ids = who.ids.clone();
    choices(
        s,
        t,
        NEW_ANSWERS,
        "crew-group-new-answers-pick",
        ANSWERS,
        &who.options(),
        who.picked,
        menus,
        move |s, n| {
            if let Some(draft) = &mut s.crew_ui.groups.draft {
                draft.answers = ids[n].clone().map_or(Answers::Nobody, Answers::Member);
            }
        },
    );
    let hops = hop_labels();
    let hops: Vec<&str> = hops.iter().map(String::as_str).collect();
    let picked = usize::from(draft.hops - MIN_HOPS);
    let times =
        picker(
            t,
            "crew-group-new-hops-pick",
            HOPS,
            hops[picked],
            s.overlays.is_open(NEW_HOPS),
            locked,
            touch,
            |s| s.overlays.open(NEW_HOPS),
        );
    choices(
        s,
        t,
        NEW_HOPS,
        "crew-group-new-hops-pick",
        HOPS,
        &hops,
        Some(picked),
        menus,
        |s, n| {
            if let Some(draft) = &mut s.crew_ui.groups.draft {
                draft.hops = MIN_HOPS + n as u8;
            }
        },
    );
    let mut rows = vec![
        setting(t, "crew-group-new-answers-row", ANSWERS, ANSWERS_NOTE, answers, true, touch),
        setting(t, "crew-group-new-hops-row", HOPS, HOPS_NOTE, times, false, touch),
    ];
    let mut notes = Vec::new();
    if s.group_approvals_offered() {
        let acts = before_acting(t, "crew-group-new-acts", draft.just_do_it, locked, touch, |s, on| {
            if let Some(draft) = &mut s.crew_ui.groups.draft {
                draft.just_do_it = on;
                draft.error = None;
            }
        });
        rows.push(setting(t, "crew-group-new-acts-row", ACTS, ACTS_NOTE, acts, true, touch));
        rows.extend(draft.just_do_it.then(|| at_once(t, "crew-group-new-acts-warning", touch)));
        notes = new_group_notes(s, draft);
    }
    let rules = card(t, "crew-group-new-rules", rows);
    if notes.is_empty() {
        return rules;
    }
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    let line = |key: &'static str, words: String| {
        text(words).key(key).font(sans(size, 400.0, line)).color(t.colors.muted_foreground).wrap()
    };
    // Leaving the form would lose it, so the way out is told and not a button.
    let out = notes.iter().any(|note| note.pick_ai().is_some());
    let out = out.then(|| line("crew-group-new-pick-ai", "You can pick another AI on each teammate's page, under Brain.".to_owned()));
    col().w_full().gap(8.0).child(rules).children(notes.into_iter().map(|note| line(note.key(), note.words))).children(out)
}

fn buttons(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> [El; 2] {
    let (height, size) = if touch { (44.0, ButtonSize::Touch) } else { (36.0, ButtonSize::Default) };
    // Pressed too early, it says what the group still needs.
    let off = draft.saving || s.groups_locked().is_some();
    let create = Button::new(if draft.saving { "Creating…" } else { "Create group" })
        .size(size)
        .disabled(off)
        .build(t)
        .key("crew-group-create")
        .min_h(height)
        .on_press(|s: &mut State| s.crew_create_group());
    [
        Button::new(if draft.saving { "Close" } else { "Cancel" })
            .size(size)
            .variant(ButtonVariant::Secondary)
            .build(t)
            .key("crew-group-cancel")
            .min_h(height)
            .on_press(|s: &mut State| s.close_new_group()),
        create,
    ]
}
