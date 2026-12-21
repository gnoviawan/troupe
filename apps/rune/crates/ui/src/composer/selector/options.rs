//! The option flyouts of `SelectorOptionRows.tsx`: `EditableRow`'s Edit flyout (Thinking,
//! Context and Fast mode) and `OptionRow`'s footer choices, each opened beside its row on the
//! overlay layer (a bottom sheet on touch), never inline in the panel.

use model::selector::ChoiceSection;
use rune::{El, Key, KeyEvent, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};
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

/// The key every element of the open flyout `id` is keyed under in the panel keyed
/// `panel_key`, and the trigger whose own press toggles it. Focus anywhere else, once it has
/// been inside, is a press or a Tab outside: the flyout closes and the press goes on
/// (`onInteractOutside`; Radix ignores a press on the trigger, whose click toggles it).
#[must_use]
pub fn flyout_focus_keys(panel_key: &str, id: &str) -> (String, String) {
    match id.strip_prefix("edit:") {
        Some(row_key) => (format!("{row_key}-flyout"), format!("{row_key}-edit")),
        None => (format!("{panel_key}-opt-flyout-{id}"), format!("{panel_key}-opt-{id}")),
    }
}

/// `flyoutMotion` (`animated-menu-content.tsx`): it slides 4 points out of its row and fades
/// in over `--duration-quick` (150 ms), and fades out in two thirds of that, both on
/// `--ease-smooth-out`. A `Transition` runs on springs only, so critically damped smooth springs
/// of those token durations stand in for the curve. Reduced motion: no animation at all.
fn flyout_motion(t: &Tokens) -> Transition {
    if crate::base::shimmer_text::reduced_motion() {
        return Transition::none();
    }
    Transition::asymmetric(Transition::offset(-4.0, 0.0).combined(Transition::opacity()), Transition::opacity())
        .springs(SpringPair::new(Spring::smooth(secs(t.numbers.duration_quick), 0.0), Spring::smooth(secs(t.numbers.duration_quick * EXIT_RATIO), 0.0)))
}

/// The flyout's exit runs two thirds of its entrance (`flyoutMotion`); no token is that short.
const EXIT_RATIO: f32 = 2.0 / 3.0;

/// A token's milliseconds as a spring's seconds.
fn secs(ms: f32) -> f32 {
    (ms / 1000.0).max(0.001)
}

/// The item focus starts on when the list keyed `key` opens: the checked choice, else the
/// first (`focusChoice`), with the key each choice is drawn under.
fn choice_stops(key: &str, sections: &[ChoiceSection], disabled: bool) -> (Vec<String>, Option<String>) {
    let mut stops: Vec<String> = Vec::new();
    let mut checked: Option<String> = None;
    if disabled {
        return (stops, None);
    }
    for section in sections {
        match section {
            ChoiceSection::Radio { value, choices, .. } => {
                for choice in choices.iter().filter(|ch| !ch.unavailable) {
                    let k = choice_key(key, section, Some(&choice.value));
                    if checked.is_none() && value.as_deref() == Some(choice.value.as_str()) {
                        checked = Some(k.clone());
                    }
                    stops.push(k);
                }
            }
            ChoiceSection::Toggle { .. } => stops.push(choice_key(key, section, None)),
        }
    }
    let first = checked.or_else(|| stops.first().cloned());
    (stops, first)
}

fn choice_key(key: &str, section: &ChoiceSection, value: Option<&str>) -> String {
    match value {
        Some(v) => format!("{key}-{}-{v}", section.id()),
        None => format!("{key}-{}", section.id()),
    }
}

/// Opens the flyout `id` whose list is keyed `list_key` and moves focus onto its checked
/// choice (`useEffect(() => focusChoice(...), [open])`); `ring`: opened from the keyboard.
pub(super) fn open_choices<S: 'static>(
    act: &super::OnSelector<S>,
    s: &mut S,
    id: String,
    first: Option<&str>,
    ring: bool,
    tx: &mut Tx,
) {
    act(s, SelectorAct::ToggleFlyout(Some(id)), tx);
    if let Some(first) = first {
        tx.focus(first.to_owned(), ring);
    }
}

/// The key of the choice focus starts on in the list keyed `list_key`.
pub(super) fn first_choice(list_key: &str, sections: &[ChoiceSection], disabled: bool) -> Option<String> {
    choice_stops(list_key, sections, disabled).1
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
    let back = hooks.act.clone();
    let back_to = list.back_to.clone();
    // Left and Escape close it and focus goes back to the row (`onBack`, `onEscapeKeyDown`),
    // before the panel hears Escape.
    let menu = choice_list(t, &list.key, &list.label, list.sections, disabled, touch, hooks).on_key(
        move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if !matches!(k.key, Key::Left | Key::Escape) {
                return false;
            }
            back(s, SelectorAct::ToggleFlyout(None), tx);
            tx.focus(back_to.clone(), true);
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
        let close = hooks.act.clone();
        // The sheet is modal (`Sheet`): a press on its scrim only closes it.
        let dismiss = move |s: &mut S| close(s, SelectorAct::ToggleFlyout(None), &mut Tx::default());
        let sheet = crate::overlay::modal(sheet, true, dismiss);
        layer.push(crate::overlay::scrim_animated(t, format!("{}-scrim", list.key), c.overlay.alpha(0.8)));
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
    // A non-modal popover (Radix `Popover`) hung from the row inside the panel's modal: a
    // press outside it reaches what it lands on (the search field, another model) as it closes
    // the flyout (`State::selector_flyout_focus_tick`). A press on its padding or a heading
    // keeps focus on the choice.
    let surface = crate::paint::shadows(
        col()
            .key(format!("{}-surface", list.key))
            .min_w(180.0)
            .max_w(256.0)
            .radius(10.0)
            .fill(c.popover)
            .border(0.5, c.popover_edge)
            .focus_return(&list.back_to)
            .preserve_focus_on_press(true)
            .child(menu),
        &t.shadows.rail_hover_panel_shadow,
    );
    let surface = surface.offset(0.0, -4.0).transition(flyout_motion(t));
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
    let item_key = |section: &ChoiceSection, value: Option<&str>| choice_key(key, section, value);
    // The items focus can reach, in order, and the one it starts on.
    let (stops, first) = choice_stops(key, sections, disabled);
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
                // With more than one section, the radios sit in a group the heading names
                // (`<fieldset aria-labelledby>`), so a screen reader says which set they are.
                let mut group = (sections.len() > 1).then(|| {
                    col().role("group").label(label.clone()).w_full().child(
                        text(label.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .single_line()
                            .truncate()
                            .px(8.0)
                            .py(6.0),
                    )
                });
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
                        item = item.on_press(move |s: &mut S, tx: &mut Tx| {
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
                    let item = nav(&me, item);
                    match group.take() {
                        Some(g) => group = Some(g.child(item)),
                        None => box_el = box_el.child(item),
                    }
                }
                if let Some(g) = group {
                    box_el = box_el.child(g);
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
                    .decorative()
                    .build(t);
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
                    item = item.on_press(move |s: &mut S, tx: &mut Tx| {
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
    // `moveFocus(event, fieldset, '[data-option-row]')`: Up, Down, Home and End move among the
    // enabled option rows and switches, stopping at the ends.
    let stop_of = |section: &ChoiceSection| match section {
        ChoiceSection::Toggle { id, .. } => format!("{key}-opt-{id}-switch"),
        ChoiceSection::Radio { id, .. } => format!("{key}-opt-{id}"),
    };
    let stops: std::rc::Rc<Vec<String>> =
        std::rc::Rc::new(if disabled { Vec::new() } else { sections.iter().map(stop_of).collect() });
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
                let mut sw = Switch::new(*checked)
                    .size(SwitchSize::Sm)
                    .disabled(disabled)
                    .label(label.clone())
                    .build(t)
                    .key(stop_of(section));
                if !disabled {
                    let flip = hooks.act.clone();
                    let flip_id = option_id.clone();
                    let (me, stops) = (stop_of(section), stops.clone());
                    sw = sw
                        .on_press(move |s: &mut S, tx: &mut Tx| {
                            flip(
                                s,
                                SelectorAct::ToggleOption {
                                    option_id: flip_id.clone(),
                                    checked: next,
                                },
                                tx,
                            );
                        })
                        .on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| footer_nav(&stops, &me, k, tx));
                }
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
                    r = r.on_press(move |s: &mut S, tx: &mut Tx| {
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
                let list_key = format!("{key}-opt-flyout-{id}");
                let first = first_choice(&list_key, std::slice::from_ref(section), disabled);
                if !disabled {
                    let press = on.clone();
                    let press_first = first.clone();
                    let opens = id.clone();
                    let (me, stops) = (row_key.clone(), stops.clone());
                    r = r
                        .on_press(move |s: &mut S, tx: &mut Tx| match &next {
                            Some(id) => open_choices(&press, s, id.clone(), press_first.as_deref(), false, tx),
                            None => press(s, SelectorAct::ToggleFlyout(None), tx),
                        })
                        .on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
                            if !touch && k.key == Key::Right {
                                open_choices(&on, s, opens.clone(), first.as_deref(), true, tx);
                                return true;
                            }
                            footer_nav(&stops, &me, k, tx)
                        });
                }
                out = out.child(r);
                if is_open {
                    let list = FlyoutList {
                        key: list_key,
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

/// `moveFocus` over the footer's option rows and switches (`stops`, in order) from `me`.
fn footer_nav(stops: &[String], me: &str, k: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(at) = stops.iter().position(|s| s == me) else { return false };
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
}
