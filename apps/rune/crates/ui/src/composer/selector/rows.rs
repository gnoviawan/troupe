//! Rows, option flyouts, status blocks, agent setup and sign-in widgets for the
//! desktop `SelectorPanelV2` (`DenseModelRow.tsx`, `SelectorRows.tsx`,
//! `SelectorOptionRows.tsx`, `PanelAgentSetup.tsx`, `SignInActions.tsx`).

use std::collections::BTreeMap;

use model::selector::{
    AgentTab, ChoiceSection, edit_button_accessible_name,
    row_accessible_name, sections_label, thinking_label,
};
use rune::{Color, El, Key, KeyEvent, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{ContextSummaryView, SelectorAct, SelectorHooks};
use crate::agent_icon::{AgentIconData, AgentIcons};
use crate::base::switch::{Switch, SwitchSize};
use crate::composer::controls::token_count;
use crate::type_::sans;
use crate::Spinner;
use crate::overlay::Placement;

/// A choice the agent refused (`use-option-values`' `REJECTED_TITLE`).
const REJECTED_TITLE: &str = "Not available for this agent";

pub(super) fn section_label(t: &Tokens, label: impl Into<String>) -> El {
    let label = label.into();
    row()
        .w_full()
        .h(28.0)
        .px(8.0)
        .items_center()
        .child(
            text(label)
                .font(sans(11.0, 500.0, 14.0))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate(),
        )
}

pub(super) fn divider(t: &Tokens) -> El {
    el().w_full().h(0.5).fill(t.colors.border)
}

pub(super) fn inset_divider(t: &Tokens) -> El {
    el().mx(8.0).my(4.0).h(0.5).fill(t.colors.border)
}

/// `TabGlyph` (`EntryGlyph`): the tab's stored custom icon, then its template's registry
/// logo (`entry.agent.id ?? config.templateId`), then its name's letter.
#[must_use]
pub fn tab_icon_data(tab: &AgentTab) -> AgentIconData {
    let config = tab.config.as_ref();
    AgentIconData {
        agent_id: Some(tab.config_id.clone()),
        template_id: config
            .and_then(|c| c.template_id.clone())
            .or_else(|| tab.entry.as_ref().map(|e| e.id.clone())),
        name: Some(tab.name.clone()),
        icon: config.and_then(|c| c.icon.clone()).filter(|s| !s.is_empty()),
        definition_icon: None,
    }
}

/// The selector's agent glyphs: the shared `ui::agent_icon` resolver over the panel's tabs.
#[derive(Clone, Copy)]
pub(super) struct Glyphs<'a> {
    pub icons: Option<&'a AgentIcons>,
    pub tabs: &'a [AgentTab],
}

impl Glyphs<'_> {
    /// A config's glyph identity: its tab's, else the bare id the resolver still maps.
    pub fn data(&self, config_id: &str) -> AgentIconData {
        self.tabs
            .iter()
            .find(|t| t.config_id == config_id)
            .or_else(|| self.tabs.iter().find(|t| model::selector::agent_tab_selected(t, Some(config_id))))
            .map_or_else(
                || AgentIconData { agent_id: Some(config_id.to_owned()), ..AgentIconData::default() },
                tab_icon_data,
            )
    }

    pub fn view(&self, t: &Tokens, data: &AgentIconData, size: f32, colour: Color) -> El {
        agent_glyph(t, self.icons, data, size, colour)
    }
}

/// `AgentGlyph`: overlay logo, then registry SVG, then a letter; `colour` paints a glyph with
/// no brand colour (a brand colour always wins).
pub(super) fn agent_glyph(t: &Tokens, icons: Option<&AgentIcons>, data: &AgentIconData, size: f32, colour: Color) -> El {
    match icons {
        Some(icons) => icons.view(t, data.input(), size, 2.0, colour, t.dark),
        None => AgentIcons::default().view(t, data.input(), size, 1.0, colour, t.dark),
    }
}

/// The agent, model and option values a star toggles.
pub(super) type FavoriteTarget = (String, String, Option<BTreeMap<String, String>>);

/// Parameters for one [`dense_model_row`].
pub(super) struct DenseRowArgs<'a> {
    pub key: String,
    pub name: String,
    pub agent_name: Option<String>,
    pub selected: bool,
    pub highlighted: bool,
    pub disabled: bool,
    pub touch: bool,
    pub in_favorites: bool,
    pub favorite_key: Option<FavoriteTarget>,
    pub starred: bool,
    pub edit_sections: Option<&'a [ChoiceSection]>,
    /// The panel's open flyout; the row's Edit flyout shows when it is [`edit_flyout_id`].
    pub open_flyout: Option<&'a str>,
    pub pick_config: Option<String>,
    pub pick_model: String,
    pub pick_values: Option<BTreeMap<String, String>>,
}

/// `DenseModelRow`: 28px (44px touch) model row with agent glyph, name, star toggle, and
/// on the active model an Edit button whose flyout (Thinking, Context and Fast mode) opens
/// beside the row into `layer` (`EditableRow`).
pub(super) fn dense_model_row<S: 'static>(
    t: &'static Tokens,
    glyphs: Glyphs<'_>,
    args: DenseRowArgs<'_>,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let h = if args.touch { 44.0 } else { 28.0 };
    let label = row_accessible_name(&args.name, args.agent_name.as_deref());
    let editable = args.edit_sections.is_some_and(|s| !s.is_empty());
    let thinking = args.edit_sections.and_then(thinking_label);
    let fly_id = edit_flyout_id(&args.key);
    let flyout_open = editable && args.open_flyout == Some(fly_id.as_str());
    let glyph = args
        .pick_config
        .as_deref()
        .map(|cid| glyphs.view(t, &glyphs.data(cid), 14.0, c.foreground.alpha(0.8)));

    let on_pick = hooks.act.clone();
    let pick_act = SelectorAct::PickModel {
        config_id: args.pick_config,
        model_id: args.pick_model,
        values: args.pick_values,
    };
    let mut main_btn = row()
        .key(format!("{}-btn", args.key))
        .role("button")
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .h(h)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .focusable(!args.disabled)
        .disabled(args.disabled)
        .child(row().w(16.0).center().children(glyph))
        .child(
            text(args.name.trim().to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if let Some(agent_name) = &args.agent_name {
        main_btn = main_btn.child(
            text(agent_name.clone())
                .font(sans(11.0, 400.0, 14.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .max_w(84.0),
        );
    }
    if !args.disabled {
        main_btn = main_btn.on_press_tx(move |s: &mut S, tx: &mut Tx| {
            on_pick(s, pick_act.clone(), tx);
        });
        // Right on the active model's row opens its Edit flyout, as Edit does (not on touch).
        if editable && !args.touch {
            let on_open = hooks.act.clone();
            let open_id = fly_id.clone();
            main_btn = main_btn.on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
                if k.key != Key::Right {
                    return false;
                }
                on_open(s, SelectorAct::ToggleFlyout(Some(open_id.clone())), tx);
                true
            });
        }
    }

    let mut box_row = row()
        .key(args.key.clone())
        .w_full()
        .min_h(h)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .hover_group()
        .child(main_btn);

    if args.selected {
        box_row = box_row.fill(c.foreground.alpha(0.10));
    } else if args.highlighted || flyout_open {
        box_row = box_row.fill(c.foreground.alpha(0.06));
    }

    if let Some((cfg, mid, opts)) = args.favorite_key {
        let on_fav = hooks.act.clone();
        let fav_act = SelectorAct::ToggleFavorite {
            config_id: cfg,
            model_id: mid,
            options: opts,
            in_favorites: args.in_favorites,
        };
        let star_w = if args.touch { 44.0 } else { 22.0 };
        let star_ink = if args.starred {
            c.warning
        } else {
            c.muted_foreground
        };
        let mut star = row()
            .key(format!("{}-star", args.key))
            .role("button")
            .label(if args.starred {
                "Remove from favorites"
            } else {
                "Add to favorites"
            })
            .w(star_w)
            .h(h)
            .center()
            .radius(6.0)
            .focusable(!args.disabled)
            .disabled(args.disabled)
            .hover(c.foreground.alpha(0.08))
            .child(icon(&i::STAR, 13.0).color(star_ink).a11y_hidden());
        if !args.starred && !args.touch {
            star = star.group_opacity(0.0, 1.0);
        }
        if !args.disabled {
            star = star.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                on_fav(s, fav_act.clone(), tx);
            });
        }
        box_row = box_row.child(star);
    }

    if editable {
        let sections = args.edit_sections.unwrap_or(&[]);
        let sec_label = sections_label(sections);
        let aria = edit_button_accessible_name(
            &args.name,
            thinking.as_deref(),
            &sec_label,
            args.in_favorites,
        );
        let on_fly = hooks.act.clone();
        let next_fly = if flyout_open { None } else { Some(fly_id.clone()) };
        // `EditableRow`'s Edit: the level (or "Edit") and a right chevron; open, it is raised
        // like the open tab (`keycap`).
        let ink = if flyout_open || args.selected { c.foreground } else { c.muted_foreground };
        let mut edit_btn = row()
            .key(format!("{}-edit", args.key))
            .role("button")
            .label(aria)
            .expanded(flyout_open)
            .h(if args.touch { 44.0 } else { 28.0 })
            .pl(6.0)
            .pr(4.0)
            .gap(2.0)
            .items_center()
            .radius(6.0)
            .focusable(!args.disabled)
            .disabled(args.disabled)
            .child(
                text(thinking.unwrap_or_else(|| "Edit".to_owned()))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(ink)
                    .single_line(),
            )
            .child(icon(&i::CHEVRON_RIGHT, 12.0).color(ink).a11y_hidden());
        if flyout_open {
            edit_btn = crate::paint::shadows(edit_btn.fill(c.keycap_fill), &t.shadows.keycap_shadow);
        }
        if !args.disabled {
            edit_btn = edit_btn.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                on_fly(s, SelectorAct::ToggleFlyout(next_fly.clone()), tx);
            });
        }
        box_row = box_row.child(edit_btn);
        if flyout_open {
            let list = FlyoutList {
                key: format!("{}-flyout", args.key),
                label: sec_label,
                title: args.name.trim().to_owned(),
                sections,
                back_to: format!("{}-btn", args.key),
            };
            option_flyout(t, &args.key, list, args.disabled, args.touch, hooks, layer);
        }
    } else if args.selected {
        box_row = box_row.child(
            row()
                .w(20.0)
                .pr(4.0)
                .center()
                .child(icon(&i::CHECK, 13.0).color(c.foreground).a11y_hidden()),
        );
    }

    box_row
}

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
struct FlyoutList<'a> {
    /// The menu's key; its choices are keyed under it.
    key: String,
    /// The menu's accessible name (`Thinking, Context and Fast mode`, or the option's name).
    label: String,
    /// The touch sheet's title: the model's name, or the option's.
    title: String,
    sections: &'a [ChoiceSection],
    /// The row focus goes back to when the flyout closes.
    back_to: String,
}

/// The choices of the Edit button or a footer option, beside the row keyed `anchor_key`
/// (`AnimatedMenuContent side="right" align="start" alignOffset={-4} sideOffset={8}` on the
/// `panel` surface, 180 to 256 wide), or in a bottom sheet on touch. Focus starts on the
/// checked choice; Up, Down, Home and End move; Left, Escape and a press outside close it and
/// focus goes back to the row.
fn option_flyout<S: 'static>(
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

/// `AgentRow`: an agent in "More" or search results.
#[allow(clippy::too_many_arguments)]
pub(super) fn agent_row<S: 'static>(
    t: &'static Tokens,
    icons: Option<&AgentIcons>,
    key: String,
    tab: &AgentTab,
    badge: Option<&str>,
    highlighted: bool,
    disabled: bool,
    touch: bool,
    on_pick: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = &t.colors;
    let h = if touch { 44.0 } else { 28.0 };
    let mut r = row()
        .key(key)
        .role("button")
        .label(tab.name.clone())
        .w_full()
        .min_h(h)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(!disabled)
        .disabled(disabled)
        .child(row().w(16.0).center().child(agent_glyph(t, icons, &tab_icon_data(tab), 14.0, c.foreground.alpha(0.8))))
        .child(
            text(tab.name.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if highlighted {
        r = r.fill(c.foreground.alpha(0.06));
    }
    if let Some(badge) = badge {
        r = r.child(
            row()
                .h(20.0)
                .px(8.0)
                .center()
                .radius(10.0)
                .fill(c.muted)
                .child(
                    text(badge.to_owned())
                        .font(sans(11.0, 400.0, 14.0))
                        .color(c.muted_foreground)
                        .single_line(),
                ),
        );
    }
    if !disabled {
        r = r.on_press_tx(on_pick);
    }
    r
}

pub(super) fn hint_row(t: &Tokens, words: String) -> El {
    row()
        .w_full()
        .px(8.0)
        .pt(6.0)
        .pb(4.0)
        .gap(6.0)
        .items_center()
        .child(icon(&i::ARROW_RIGHT_LEFT, 12.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(
            text(words)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

pub(super) fn list_message(t: &Tokens, title: String, detail: Option<&str>, loading: bool) -> El {
    let c = &t.colors;
    let mut lead = row().gap(6.0).items_center();
    if loading {
        lead = lead.child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false));
    }
    lead = lead.child(
        text(title)
            .font(sans(12.0, 400.0, 16.0))
            .color(c.foreground)
            .wrap(),
    );
    let mut box_el = col()
        .role("status")
        .w_full()
        .min_h(64.0)
        .justify_center()
        .gap(2.0)
        .px(8.0)
        .py(6.0)
        .child(lead);
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        box_el = box_el.child(
            text(detail.to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    box_el
}

pub(super) fn context_summary(t: &Tokens, usage: &ContextSummaryView, touch: bool) -> El {
    let c = &t.colors;
    let h = if touch { 44.0 } else { 32.0 };
    row()
        .key("selector-context-summary")
        .help(usage.title())
        .w_full()
        .min_h(h)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .child(
            text("Context")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        )
        .child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    text(format!(
                        "{} / {}",
                        token_count(usage.conversation_used),
                        token_count(usage.conversation_size)
                    ))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
                )
                .child(
                    text(format!("· {}%", usage.percent.round() as i64))
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.foreground),
                ),
        )
}
