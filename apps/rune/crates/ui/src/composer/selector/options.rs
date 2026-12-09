//! The option flyouts of `SelectorOptionRows.tsx`: `EditableRow`'s Edit flyout (Thinking,
//! Context and Fast mode) and `OptionRow`'s footer choices, each opened beside its row on the
//! overlay layer (a bottom sheet on touch), never inline in the panel.

use model::selector::ChoiceSection;
use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{SelectorAct, SelectorHooks};
use crate::base::switch::{Switch, SwitchSize};
use crate::overlay::Placement;
use crate::type_::sans;

/// A choice the agent refused (`use-option-values`' `REJECTED_TITLE`).
const REJECTED_TITLE: &str = "Not available for this agent";

/// The id `open_flyout` holds while the Edit flyout of the row keyed `row_key` is open: each
/// row's Edit has its own (`EditableRow`'s `open`), so a model listed twice (Favorites and its
/// agent's list) opens only the one pressed.
#[must_use]
pub fn edit_flyout_id(row_key: &str) -> String {
    format!("edit:{row_key}")
}

/// Whether an open flyout id is a row's Edit flyout rather than a footer option's.
#[must_use]
pub fn is_edit_flyout(id: &str) -> bool {
    id.starts_with("edit:")
}

/// What one option flyout lists.
pub(super) struct FlyoutList<'a> {
    /// The menu's key; its choices are keyed under it.
    pub key: String,
    /// The menu's accessible name (`Thinking, Context and Fast mode`, or the option's name).
    pub label: String,
    /// The touch sheet's title: the model's name, or the option's.
    pub title: String,
    pub sections: &'a [ChoiceSection],
    /// The row focus goes back to when the flyout closes.
    pub back_to: String,
}

/// The choices of the Edit button or a footer option, beside the row keyed `anchor_key`
/// (`AnimatedMenuContent side="right" align="start" alignOffset={-4} sideOffset={8}` on the
/// `panel` surface, 180 to 256 wide), or in a bottom sheet on touch. Focus starts on the
/// checked choice; Up, Down, Home and End move; Left, Escape and a press outside close it and
/// focus goes back to the row.
pub(super) fn option_flyout<S: 'static>(
    t: &'static Tokens,
    anchor_key: &str,
    list: FlyoutList<'_>,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let close = hooks.act.clone();
    // Escape and a press outside only clear the open flyout; `focus_return` puts focus back on
    // the row, so the dismissal needs no transaction of its own.
    let dismiss = move |s: &mut S| close(s, SelectorAct::ToggleFlyout(None), &mut Tx::default());
    let back = hooks.act.clone();
    let menu = choice_list(t, &list.key, &list.label, list.sections, disabled, touch, hooks).on_key(
        move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if k.key != Key::Left {
                return false;
            }
            back(s, SelectorAct::ToggleFlyout(None), tx);
            true
        },
    );
    if touch {
        let sheet = col()
            .key(format!("{}-sheet", list.key))
            .role("dialog")
            .label(list.title.clone())
            .w_full()
            .pt(12.0)
            .fill(c.popover)
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
            .corners([12.0, 12.0, 0.0, 0.0])
            .focus_return(&list.back_to)
            .child(
                text(list.title)
                    .font(sans(14.0, 500.0, 20.0))
                    .color(c.popover_foreground)
                    .single_line()
                    .truncate()
                    .px(20.0)
                    .pb(8.0),
            )
            .child(menu);
        let sheet = crate::overlay::modal(sheet, true, dismiss);
        layer.push(crate::overlay::scrim(format!("{}-scrim", list.key), c.overlay.alpha(0.8)));
        layer.push(
            col()
                .key(format!("{}-layer", list.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .justify_end()
                .child(sheet),
        );
        return;
    }
    let surface = crate::paint::shadows(
        col()
            .key(format!("{}-surface", list.key))
            .min_w(180.0)
            .max_w(256.0)
            .radius(10.0)
            .fill(c.popover)
            .border(0.5, c.popover_edge)
            .focus_return(&list.back_to)
            .child(menu),
        &t.shadows.rail_hover_panel_shadow,
    );
    let surface = crate::overlay::modal(surface, true, dismiss).offset(0.0, -4.0);
    crate::overlay::at_anchor(anchor_key, Placement::RightStart, 8.0, surface, layer);
}

/// `ChoiceList`: the flyout's choices as one menu. A lone radio section takes the menu's
/// name; with more, each radio set is a labelled group and a toggle is one checkbox item after
/// a hairline. The picked choice takes the selected fill, with no tick.
fn choice_list<S: 'static>(
    t: &'static Tokens,
    key: &str,
    label: &str,
    sections: &[ChoiceSection],
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let row_h = if touch { 44.0 } else { 28.0 };
    let item_key = |section: &ChoiceSection, value: Option<&str>| match value {
        Some(v) => format!("{key}-{}-{v}", section.id()),
        None => format!("{key}-{}", section.id()),
    };
    // The items focus can reach, in order, and the one it starts on: the checked choice, else
    // the first (`focusChoice`).
    let mut stops: Vec<String> = Vec::new();
    let mut checked: Option<String> = None;
    for section in sections {
        match section {
            ChoiceSection::Radio { value, choices, .. } => {
                for choice in choices.iter().filter(|ch| !ch.unavailable) {
                    let k = item_key(section, Some(&choice.value));
                    if checked.is_none() && value.as_deref() == Some(choice.value.as_str()) {
                        checked = Some(k.clone());
                    }
                    stops.push(k);
                }
            }
            ChoiceSection::Toggle { .. } => stops.push(item_key(section, None)),
        }
    }
    if disabled {
        stops.clear();
    }
    let first = checked.or_else(|| stops.first().cloned());
    let stops = std::rc::Rc::new(stops);
    // `moveFocus`: Up and Down stop at the ends, Home and End jump there.
    let nav = |me: &str, e: El| -> El {
        let Some(at) = stops.iter().position(|k| k == me) else { return e };
        let stops = stops.clone();
        let e = if first.as_deref() == Some(me) { e.autofocus() } else { e };
        e.on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| {
            let last = stops.len() - 1;
            let next = match k.key {
                Key::Up => at.saturating_sub(1),
                Key::Down => (at + 1).min(last),
                Key::Home => 0,
                Key::End => last,
                _ => return false,
            };
            tx.focus(stops[next].clone(), true);
            true
        })
    };
    let mut box_el = col()
        .key(key.to_owned())
        .role("menu")
        .label(label.to_owned())
        .w_full();
    box_el = if touch { box_el.px(12.0).pb(12.0) } else { box_el.padding(4.0) };

    for (idx, section) in sections.iter().enumerate() {
        match section {
            ChoiceSection::Radio {
                option_id,
                label,
                value,
                choices,
                ..
            } => {
                if sections.len() > 1 {
                    box_el = box_el.child(
                        text(label.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .single_line()
                            .truncate()
                            .px(8.0)
                            .py(6.0),
                    );
                }
                for choice in choices {
                    let selected = value.as_deref() == Some(choice.value.as_str());
                    let on = hooks.act.clone();
                    let opt_id = option_id.clone();
                    let val = choice.value.clone();
                    let me = item_key(section, Some(&choice.value));
                    let name = if choice.unavailable {
                        format!("{} — {}", choice.name, REJECTED_TITLE)
                    } else {
                        choice.name.clone()
                    };
                    let mut item = row()
                        .key(me.clone())
                        .role("menuitemradio")
                        .label(name)
                        .checked(selected)
                        .w_full()
                        .min_h(row_h)
                        .px(8.0)
                        .gap(8.0)
                        .items_center()
                        .radius(6.0)
                        .hover(c.foreground.alpha(0.06))
                        .focusable(!disabled && !choice.unavailable)
                        .disabled(disabled || choice.unavailable)
                        .child(
                            text(choice.name.clone())
                                .font(sans(12.0, 400.0, 16.0))
                                .color(c.foreground)
                                .single_line()
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        );
                    if let Some(d) = choice.description.as_ref().filter(|_| !choice.unavailable) {
                        item = item.help(d.clone());
                    }
                    if selected {
                        item = item.fill(c.foreground.alpha(0.10)).hover(c.foreground.alpha(0.10));
                    }
                    if choice.unavailable {
                        item = item.opacity(0.6).child(
                            text("Not available")
                                .font(sans(10.0, 400.0, 14.0))
                                .color(c.muted_foreground),
                        );
                    } else if !disabled {
                        item = item.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                            on(
                                s,
                                SelectorAct::SetOption {
                                    option_id: opt_id.clone(),
                                    value: val.clone(),
                                },
                                tx,
                            );
                        });
                    }
                    box_el = box_el.child(nav(&me, item));
                }
            }
            ChoiceSection::Toggle {
                id,
                option_id,
                label,
                checked,
            } => {
                if idx > 0 {
                    box_el = box_el.child(
                        el().w_full()
                            .h(0.5)
                            .my(4.0)
                            .mx(if touch { -12.0 } else { -4.0 })
                            .fill(c.border),
                    );
                }
                let on = hooks.act.clone();
                let opt_id = option_id.clone();
                let next = !*checked;
                let me = item_key(section, None);
                let sw = Switch::new(*checked)
                    .size(SwitchSize::Sm)
                    .disabled(disabled)
                    .label(label.clone())
                    .build(t)
                    .focusable(false)
                    .a11y_hidden();
                let mut item = row()
                    .key(me.clone())
                    .role("menuitemcheckbox")
                    .label(label.clone())
                    .checked(*checked)
                    .w_full()
                    .min_h(row_h)
                    .px(8.0)
                    .gap(8.0)
                    .items_center()
                    .radius(6.0)
                    .hover(c.foreground.alpha(0.06))
                    .focusable(!disabled)
                    .disabled(disabled)
                    .child(
                        text(label.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.foreground)
                            .single_line()
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                    );
                if id == "fast" {
                    item = item.child(icon(&i::ZAP, 14.0).color(c.muted_foreground).a11y_hidden());
                }
                item = item.child(sw);
                if !disabled {
                    item = item.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                        on(
                            s,
                            SelectorAct::ToggleOption {
                                option_id: opt_id.clone(),
                                checked: next,
                            },
                            tx,
                        );
                    });
                }
                box_el = box_el.child(nav(&me, item));
            }
        }
    }
    box_el
}

/// Footer `SessionOptions` for generic non-edit options (`rest_sections`): a switch row for an
/// on/off option, and `OptionRow` (`Label · Value ›`) for a choice, whose press, Return or
/// Right opens its flyout beside the row.
#[allow(clippy::too_many_arguments)]
pub(super) fn session_options<S: 'static>(
    t: &'static Tokens,
    key: &str,
    sections: &[ChoiceSection],
    open_flyout: Option<&str>,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) -> Option<El> {
    if sections.is_empty() {
        return None;
    }
    let c = &t.colors;
    let row_h = if touch { 44.0 } else { 28.0 };
    let mut out = col()
        .key(format!("{key}-options"))
        .w_full()
        .padding(4.0)
        .gap(2.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border);

    for section in sections {
        match section {
            ChoiceSection::Toggle {
                id,
                option_id,
                label,
                checked,
            } => {
                let on = hooks.act.clone();
                let opt_id = option_id.clone();
                let next = !*checked;
                let sw = Switch::new(*checked)
                    .size(SwitchSize::Sm)
                    .disabled(disabled)
                    .label(label.clone())
                    .build(t);
                let mut r = row()
                    .key(format!("{key}-opt-{id}"))
                    .role("button")
                    .label(label.clone())
                    .w_full()
                    .min_h(row_h)
                    .px(8.0)
                    .gap(8.0)
                    .items_center()
                    .radius(6.0)
                    .hover(c.foreground.alpha(0.06))
                    .child(
                        text(label.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.foreground)
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(sw);
                if !disabled {
                    r = r.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                        on(
                            s,
                            SelectorAct::ToggleOption {
                                option_id: opt_id.clone(),
                                checked: next,
                            },
                            tx,
                        );
                    });
                }
                out = out.child(r);
            }
            ChoiceSection::Radio {
                id,
                label,
                value,
                choices,
                ..
            } => {
                let is_open = open_flyout == Some(id.as_str());
                let current_name = value
                    .as_deref()
                    .map(|v| choices.iter().find(|ch| ch.value == v).map_or_else(|| v.to_owned(), |ch| ch.name.clone()))
                    .unwrap_or_else(|| "Default".to_owned());
                let row_key = format!("{key}-opt-{id}");
                let on = hooks.act.clone();
                let next = if is_open { None } else { Some(id.clone()) };
                let mut r = row()
                    .key(row_key.clone())
                    .role("button")
                    .label(format!("{label}: {current_name}"))
                    .expanded(is_open)
                    .w_full()
                    .min_h(row_h)
                    .px(8.0)
                    .gap(8.0)
                    .items_center()
                    .radius(6.0)
                    .hover(c.foreground.alpha(0.06))
                    .focusable(!disabled)
                    .disabled(disabled)
                    .child(
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(format!("{label} · "))
                                    .font(sans(12.0, 400.0, 16.0))
                                    .color(c.muted_foreground)
                                    .single_line()
                                    .a11y_hidden(),
                            )
                            .child(
                                text(current_name)
                                    .font(sans(12.0, 400.0, 16.0))
                                    .color(c.foreground)
                                    .single_line()
                                    .truncate()
                                    .min_w(0.0)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
                if is_open {
                    r = r.fill(c.foreground.alpha(0.06));
                }
                if !disabled {
                    let press = on.clone();
                    let press_next = next.clone();
                    let opens = id.clone();
                    r = r
                        .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                            press(s, SelectorAct::ToggleFlyout(press_next.clone()), tx);
                        })
                        .on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
                            if touch || k.key != Key::Right {
                                return false;
                            }
                            on(s, SelectorAct::ToggleFlyout(Some(opens.clone())), tx);
                            true
                        });
                }
                out = out.child(r);
                if is_open {
                    let list = FlyoutList {
                        key: format!("{key}-opt-flyout-{id}"),
                        label: label.clone(),
                        title: label.clone(),
                        sections: std::slice::from_ref(section),
                        back_to: row_key.clone(),
                    };
                    option_flyout(t, &row_key, list, disabled, touch, hooks, layer);
                }
            }
        }
    }
    Some(out)
}
