//! Components: every primitive of `ui/src/base` and `ui/src/overlay`. The registry scenes already
//! mount each one with real props and working triggers, so this section frames those scenes
//! (never a copy) and adds the primitives no scene shows: ConfirmDialog, Modal, DateTimeField and
//! the text field menu. A scene still pending in the gallery shows its note, so a hole stays seen.

use rune::{El, Tx, col, row, text};
use theme::icons as i;
use ui::overlay::{ConfirmDialog, ConfirmVariant, DateTimeField, FieldMenu, Modal};
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS};
use ui::*;

use super::cell;
use crate::overlays::{closer, opener};
use crate::{Ctx, SCENES, Scene, State};

/// Foundations have their own sections above; every other registry scene is a component cell.
fn is_component(scene: &Scene) -> bool {
    !["color.", "themes.", "type.", "space.", "motion.", "icons."].iter().any(|p| scene.id.starts_with(p))
}

fn framed(c: &Ctx, scene: &Scene) -> El {
    let t = c.t;
    col()
        .gap(8.0)
        .child(
            row()
                .w(scene.width)
                .max_w(scene.width)
                .gap(8.0)
                .child(text(scene.name).font(TEXT_XS).color(t.colors.foreground).grow(1.0).truncate())
                .child(text(scene.id).font(MONO_XS).color(t.colors.muted_foreground)),
        )
        .child(
            col()
                .key(format!("sink/{}", scene.id))
                .w(scene.width)
                .h(scene.height)
                .radius(12.0)
                .fill(t.colors.background)
                .border(1.0, t.colors.border)
                .clip_rounded(12.0)
                .child(col().w_full().h_full().padding(1.0).child((scene.build)(c))),
        )
}

fn confirm_dialogs(c: &Ctx) -> El {
    let t = c.t;
    let mut layer = c.layer.borrow_mut();
    let cases: [(&'static str, &str, &str, &str, ConfirmVariant, bool); 3] = [
        ("sink-confirm", "Restart the terminal?", "The shell restarts in the same folder. Scrollback is kept.", "Restart", ConfirmVariant::Default, false),
        ("sink-confirm-danger", "Close 3 terminals?", "Running processes in these terminals stop.", "Close terminals", ConfirmVariant::Danger, false),
        ("sink-confirm-loading", "Pull latest changes?", "Fetching from origin.", "Pull", ConfirmVariant::Default, true),
    ];
    for (key, title, message, action, variant, loading) in cases {
        ConfirmDialog::new(key, title, message)
            .variant(variant)
            .confirm_label(action)
            .loading(loading)
            .open(c.s.overlays.is_open(key))
            .on_cancel(closer(key))
            .on_confirm(closer(key))
            .build(t, &mut layer);
    }
    row()
        .flex_wrap()
        .gap(8.0)
        .child(opener("sink-confirm", "Default", t))
        .child(opener("sink-confirm-danger", "Danger", t))
        .child(opener("sink-confirm-loading", "Loading", t))
}

fn modal(c: &Ctx) -> El {
    let t = c.t;
    let mut layer = c.layer.borrow_mut();
    Modal::new("sink-modal", "Keyboard shortcuts")
        .child(
            col()
                .gap(8.0)
                .child(row().gap(12.0).child(text("Search chats").font(TEXT_SM).color(t.colors.foreground).grow(1.0)).child(kbd(t, "mod+k")))
                .child(row().gap(12.0).child(text("Command palette").font(TEXT_SM).color(t.colors.foreground).grow(1.0)).child(kbd(t, "mod+shift+p"))),
        )
        .footer(Button::new("Done").build(t).on_press(closer("sink-modal")))
        .width(420.0)
        .open(c.s.overlays.is_open("sink-modal"))
        .on_close(closer("sink-modal"))
        .build(t, &mut layer);
    opener("sink-modal", "Keyboard shortcuts", t)
}

fn datetime(c: &Ctx) -> El {
    let t = c.t;
    let mut layer = c.layer.borrow_mut();
    DateTimeField::new("sink-when")
        .value(c.s.sink_when)
        .label("Run at")
        .open(c.s.sink_when_open)
        .on_open(|s: &mut State| s.sink_when_open = true)
        .on_change(|s: &mut State, m| s.sink_when = m)
        .on_close(|s: &mut State| s.sink_when_open = false)
        .build(t, &mut layer)
}

fn field_menu(c: &Ctx) -> El {
    let t = c.t;
    col()
        .w(240.0)
        .gap(6.0)
        // Pressing the label focuses the field it names, as `<label htmlFor>` does.
        .child(label_for(t, "Session name", false, "sink-name"))
        .child(Input::new(&c.s.sink_name).label("Session name").build(t).key("sink-name").on_edit_menu(|s: &mut State| &mut s.sink_name))
        .child(text("Right-click the field for Copy, Cut, Paste and Select All.").font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}

fn avatars(c: &Ctx) -> El {
    let t = c.t;
    let mut head = row().gap(8.0).items_center().child(el_gap(44.0));
    for status in AvatarStatus::ALL {
        head = head.child(
            row().w(80.0).justify_center().child(
                text(status.label())
                    .font(TEXT_XS)
                    .color(t.colors.muted_foreground)
                    .single_line(),
            ),
        );
    }
    let mut matrix = col().gap(10.0).child(head);
    for size in AvatarSize::ALL {
        let mut line = row().gap(8.0).items_center().child(
            text(format!("{} px", size.px() as u32))
                .font(MONO_XS)
                .color(t.colors.muted_foreground)
                .w(44.0),
        );
        for status in AvatarStatus::ALL {
            line = line.child(
                row().w(80.0).justify_center().child(
                    Avatar::new(status.label())
                        .size(size)
                        .status(status)
                        .build(t),
                ),
            );
        }
        matrix = matrix.child(line);
    }
    matrix
}

fn content_tabs(c: &Ctx) -> El {
    let t = c.t;
    let tabs = [
        ContentTab::new("Overview"),
        ContentTab::new("Memory").count(3),
        ContentTab::new("Runs").count(12),
    ];
    let selected = c.s.sink_tab.min(tabs.len() - 1);
    col()
        .w(360.0)
        .gap(8.0)
        .child(ContentTabs::new("Crew member sections", &tabs, selected).build(
            t,
            "sink-content-tabs",
            |s: &mut State, i| s.sink_tab = i,
        ))
        .child(
            text("Each ContentTab can carry a count; arrows move focus and Enter or Space selects.")
                .font(TEXT_XS)
                .color(t.colors.muted_foreground)
                .wrap(),
        )
}

fn mention_chip(c: &Ctx) -> El {
    let t = c.t;
    row()
        .flex_wrap()
        .items_center()
        .gap(3.0)
        .child(text("Ask").font(TEXT_SM).color(t.colors.foreground))
        .child(MentionChip::new("Mia Chen").build(t))
        .child(text("to review the draft.").font(TEXT_SM).color(t.colors.foreground))
}

/// `mention_pill`: the same chip inside one run of text.
fn mention_in_text(c: &Ctx) -> El {
    let t = c.t;
    text("Ask Mia Chen to review the draft.").font(TEXT_SM).color(t.colors.foreground).pill(4..12, mention_pill(t))
}

/// The three switch sizes on one state: default (desktop), sm (dense rows), ios (phone).
fn switch_sizes(c: &Ctx) -> El {
    let t = c.t;
    let on = c.s.switch_on;
    row().flex_wrap().gap(16.0).items_center().children([(SwitchSize::Default, "Default"), (SwitchSize::Sm, "Sm"), (SwitchSize::Ios, "Ios")].map(|(size, name)| {
        row()
            .gap(8.0)
            .items_center()
            .child(Switch::new(on).size(size).label(name).build(t).on_press(|s: &mut State| s.switch_on = !s.switch_on))
            .child(text(name).font(TEXT_XS).color(t.colors.muted_foreground))
    }))
}

/// `icon_swap_hover`: the glyph swaps on press and takes the hover ink with its row.
fn icon_swap_cell(c: &Ctx) -> El {
    let t = c.t;
    let copied = c.s.copied;
    row()
        .role("button")
        .label(if copied { "Copied" } else { "Copy path" })
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .border(1.0, t.colors.border)
        .hover_group()
        .focusable(true)
        .child(icon_swap_hover(if copied { &i::CHECK } else { &i::COPY }, "sink-copy", 14.0, t.colors.muted_foreground, Some(t.colors.foreground)))
        .child(text(if copied { "Copied" } else { "Copy path" }).font(TEXT_XS).color(t.colors.foreground))
        .on_press(|s: &mut State| s.copied = !s.copied)
}

/// `panel_icon_toggle`: a panel header's on/off icon, ink only. The `_press` builders own the
/// handler, so the press reaches 36 px around the 28 px look (44 on a coarse pointer).
fn panel_toggles(c: &Ctx) -> El {
    let t = c.t;
    row()
        .gap(8.0)
        .items_center()
        .child(panel_icon_toggle_press(t, &i::ALIGN_LEFT, "Word wrap", c.s.wrap, |s: &mut State, _: &mut Tx| s.wrap = !s.wrap))
        .child(panel_icon_toggle_press(t, &i::COLUMNS2, "Minimap", c.s.minimap, |s: &mut State, _: &mut Tx| s.minimap = !s.minimap))
        .child(panel_icon_button_press(t, &i::COPY, "Copy path", |s: &mut State, _: &mut Tx| s.copied = !s.copied))
        .child(quiet_icon_button_press(t, &i::X, "Close", 24.0, 14.0, |_: &mut State, _: &mut Tx| {}))
        // Alone at the end of the row, so it may reach 6 px sideways without covering a neighbour.
        .child(el_gap(16.0))
        .child(quiet_icon_button_press_reach(t, &i::SETTINGS, "Settings", 28.0, 14.0, 6.0, |_: &mut State, _: &mut Tx| {}))
}

/// `panel_field` live beside `panel_field_disabled`: the read-only one keeps the plain edge.
/// A fixed horizontal gap.
fn el_gap(w: f32) -> El {
    rune::el().w(w)
}

fn panel_fields(c: &Ctx) -> El {
    let t = c.t;
    let coarse = ui::pointer::coarse();
    col()
        .w(240.0)
        .gap(8.0)
        .child(panel_field(t, &c.s.input_filled, "Branch name", coarse))
        .child(panel_field_disabled(t, panel_field(t, &c.s.input_default, "Read-only on this computer", coarse)))
        // The one-call form: disabled from the start, so no hover edge is ever set.
        .child(panel_field_state(t, &c.s.input_invalid, "Locked by policy", coarse, true))
}

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    let mut grid = row().w_full().flex_wrap().gap(32.0).items_start();
    for scene in SCENES.iter().filter(|s| is_component(s)) {
        grid = grid.child(framed(c, scene));
    }
    let extras = row()
        .w_full()
        .flex_wrap()
        .gap(32.0)
        .items_start()
        .child(cell(t, "Avatar · AvatarSize × AvatarStatus", avatars(c)))
        .child(cell(t, "ContentTabs · ContentTab", content_tabs(c)))
        .child(cell(t, "MentionChip", mention_chip(c)))
        .child(cell(t, "mention_pill", mention_in_text(c)))
        .child(cell(t, "ConfirmDialog", confirm_dialogs(c)))
        .child(cell(t, "Modal", modal(c)))
        .child(cell(t, "DateTimeField", datetime(c)))
        .child(cell(t, "FieldMenu (text field menu)", field_menu(c)))
        .child(cell(t, "Switch sizes", switch_sizes(c)))
        .child(cell(t, "icon_swap_hover", icon_swap_cell(c)))
        .child(cell(t, "panel icon buttons", panel_toggles(c)))
        .child(cell(t, "panel_field", panel_fields(c)))
        .child(cell(t, "ScrollArea, both axes", col().w(360.0).child(crate::components::scroll_area_both(c))));
    col().w_full().gap(40.0).child(grid).child(extras)
}
