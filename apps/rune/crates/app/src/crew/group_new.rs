//! The new group form (mockup 20): a centred dialog on a desktop window, a sheet on a phone.

use model::crew::CrewMemberView;
use model::crew_groups::{MAX_NAME_CHARS, MIN_HOPS};
use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, FieldMenu, MobileSheet};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonVariant, Input};

use super::group_parts::{ACTS, ANSWERS, ANSWERS_NOTE, Answerers, before_acting, hop_labels, new_group_notes, setting};
use super::groups::{Answers, Draft, NEW_ANSWERS, NEW_HOPS};
use super::routine_parts::{FADE, choices, picker};
use crate::State;

const TITLE: &str = "New group";
const NOTE: &str = "A shared chat where members work together on one job.";
/// A tile and the face in it.
const TILE: f32 = 84.0;
const FACE: f32 = 72.0;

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
                .on_close(|s: &mut State| s.close_new_group())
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
                .on_close(|s: &mut State| s.close_new_group())
                .build(t, layer);
        }
    }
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

fn who_field(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> El {
    let tiles = s.crew.members.iter().map(|m| tile(s, t, m, draft, touch));
    let grid = row().key("crew-group-who").role("group").label("Who's in it").w_full().gap(4.0).flex_wrap().children(tiles);
    labelled(t, "Who's in it", touch, grid)
}

fn tile(s: &State, t: &'static Tokens, m: &CrewMemberView, draft: &Draft, touch: bool) -> El {
    let c = &t.colors;
    let on = draft.picked.contains(&m.id);
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    let words = |words: &str, ink: rune::Color| {
        row().w_full().justify_center().child(
            text(words.to_owned())
                .font(sans(size, 400.0, line))
                .color(ink)
                .single_line()
                .truncate_fade_width(FADE)
                .min_w(0.0),
        )
    };
    let label = if m.job.is_empty() { m.name.clone() } else { format!("{}, {}", m.name, m.job) };
    let mut out = col()
        .key(format!("crew-group-pick-{}", m.id))
        .role("checkbox")
        .label(label)
        .checked(on)
        .w(TILE)
        .px(6.0)
        .pt(6.0)
        .pb(8.0)
        .gap(4.0)
        .items_center()
        .radius(12.0)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(super::member_view::avatar(s, m, FACE, ui::crew_face::Motion::Still))
        .child(words(&m.name, if on { c.foreground } else { c.muted_foreground }));
    if !m.job.is_empty() {
        out = out.child(words(&m.job, c.muted_foreground));
    }
    if on {
        out = out.fill(c.foreground.alpha(0.03)).border(1.0, c.foreground.alpha(0.12));
    }
    if draft.saving {
        return out.disabled(true);
    }
    let id = m.id.clone();
    out.hover(c.foreground.alpha(0.03)).focusable(true).on_press(move |s: &mut State| {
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
    let hand_offs =
        picker(
            t,
            "crew-group-new-hops-pick",
            "Hand-offs",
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
        "Hand-offs",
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
        setting(t, "crew-group-new-answers-row", ANSWERS, ANSWERS_NOTE, answers, false, touch),
        setting(
            t,
            "crew-group-new-hops-row",
            "Hand-offs",
            "How far members can pass a job along before asking you",
            hand_offs,
            false,
            touch,
        ),
    ];
    let mut notes = Vec::new();
    if s.group_approvals_offered() {
        let acts = before_acting(t, "crew-group-new-acts", draft.just_do_it, locked, touch, |s, on| {
            if let Some(draft) = &mut s.crew_ui.groups.draft {
                draft.just_do_it = on;
                draft.error = None;
            }
        });
        rows.push(setting(t, "crew-group-new-acts-row", ACTS, "", acts, true, touch));
        notes = new_group_notes(s, draft);
    }
    let rules = card(t, "crew-group-new-rules", rows);
    if notes.is_empty() {
        return rules;
    }
    let (size, line) = if touch { (15.0, 20.0) } else { (12.0, 16.0) };
    col().w_full().gap(8.0).child(rules).children(notes.into_iter().map(|note| {
        text(note.words).key(note.key).font(sans(size, 400.0, line)).color(t.colors.muted_foreground).wrap()
    }))
}

fn buttons(s: &State, t: &'static Tokens, draft: &Draft, touch: bool) -> [El; 2] {
    let height = if touch { 44.0 } else { 36.0 };
    let off = draft.saving || !draft.ready() || s.groups_locked().is_some();
    let create = Button::new(if draft.saving { "Creating…" } else { "Create group" })
        .disabled(off)
        .build(t)
        .key("crew-group-create")
        .min_h(height)
        .on_press(|s: &mut State| s.crew_create_group());
    let create = if draft.ready() { create } else { create.help("Give it a name and pick 2 members or more.") };
    [
        Button::new(if draft.saving { "Close" } else { "Cancel" })
            .variant(ButtonVariant::Secondary)
            .build(t)
            .key("crew-group-cancel")
            .min_h(height)
            .on_press(|s: &mut State| s.close_new_group()),
        create,
    ]
}
