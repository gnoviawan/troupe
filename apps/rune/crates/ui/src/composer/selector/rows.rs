//! The rows of the selector's list, and the sizes every part of the panel and the phone's sheet
//! shares.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use model::selector::{AgentTab, row_accessible_name, row_tooltip};
use rune::{Color, El, Icon, Key, KeyEvent, TextStyle, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::agent_icon::{AgentIconData, AgentIcons};
use crate::base::badge::{Badge, BadgeVariant};
use crate::base::button::GHOST_PRESS;
use crate::base::{IconActionButton, IconActionSize};
use crate::overlay::menu::{MENU_HIGHLIGHT, MENU_PICKED};
use crate::type_::{LABEL_SECTION, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS};

/// A menu's own edge, and a row's inset inside it: text starts 16 px in.
pub(super) const PANEL_PAD: f32 = 6.0;
pub(super) const ROW_PX: f32 = 10.0;

/// How large the parts draw: for a mouse, for a finger over the desktop panel, and in the
/// phone's sheet, whose words are larger too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scale {
    pub touch: bool,
    pub phone: bool,
}

impl Scale {
    pub fn of(spec: &SelectorSpec<'_>) -> Self {
        Self { touch: spec.touch || spec.phone_sheet, phone: spec.phone_sheet }
    }

    /// A row's height, and any other target's.
    pub fn row(self) -> f32 {
        if self.touch { 44.0 } else { 28.0 }
    }

    pub fn rail_width(self) -> f32 {
        if self.touch { 56.0 } else { 40.0 }
    }

    pub fn words(self) -> TextStyle {
        if self.phone { TEXT_TOUCH } else { TEXT_XS }
    }

    pub fn heading(self) -> TextStyle {
        if self.phone { TEXT_TOUCH_MEDIUM } else { LABEL_SECTION }
    }

    pub fn icon_button(self) -> IconActionSize {
        if self.touch { IconActionSize::Default } else { IconActionSize::Sm }
    }
}

/// Up, Down, Home and End move focus over `stops` from `me`, stopping at the ends.
pub(super) fn move_focus(stops: &[String], me: &str, k: &KeyEvent, tx: &mut Tx) -> bool {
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

/// The star of a favorite, filled (`fill-current`).
static STAR_FILLED: LazyLock<Icon> = LazyLock::new(|| Icon {
    body: Box::leak(i::STAR.body.replacen("fill=\"none\"", "fill=\"currentColor\"", 1).into_boxed_str()),
    ..i::STAR
});

pub(super) fn section_label(t: &Tokens, scale: Scale, label: impl Into<String>) -> El {
    text(label.into()).font(scale.heading()).color(t.colors.muted_foreground).single_line().truncate().shrink().min_w(0.0)
}

pub(super) fn divider(t: &Tokens) -> El {
    el().mx(ROW_PX).my(4.0).h(0.5).fill(t.colors.border)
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

/// `AgentGlyph`: overlay logo, then registry SVG, then a letter; `colour` paints a glyph with
/// no brand colour (a brand colour always wins).
pub(super) fn agent_glyph(t: &Tokens, icons: Option<&AgentIcons>, data: &AgentIconData, size: f32, colour: Color) -> El {
    match icons {
        Some(icons) => icons.view(t, data.input(), size, 2.0, colour, t.dark),
        None => AgentIcons::default().view(t, data.input(), size, 1.0, colour, t.dark),
    }
}

/// `AgentGlyph`: the agent's icon, else the lucide `Bot`. `agent_glyph` is React's
/// `EntryGlyph`, which keeps a letter tile; the composer pill's trigger is an `AgentGlyph`.
pub(super) fn agent_glyph_or_bot(t: &Tokens, icons: Option<&AgentIcons>, data: &AgentIconData, size: f32, colour: Color) -> El {
    match icons {
        Some(icons) => icons.view_or_bot(t, data.input(), size, 2.0, colour, t.dark),
        None => AgentIcons::default().view_or_bot(t, data.input(), size, 1.0, colour, t.dark),
    }
}

/// The button that adds a model to the favorites or takes it out: a filled star in the text's ink
/// for a favorite, else a quiet outline.
pub(super) fn favorite_star(t: &Tokens, starred: bool, disabled: bool, size: IconActionSize) -> El {
    let c = &t.colors;
    let label = if starred { "Remove from favorites" } else { "Add to favorites" };
    let star = IconActionButton::new(&i::STAR, label).size(size).disabled(disabled);
    let ink = if disabled { c.disabled_foreground } else { c.foreground };
    if starred { star.icon_element(icon(&*STAR_FILLED, 14.0).color(ink)) } else { star }.build(t)
}

/// The agent, model and option values a star toggles.
pub(super) type FavoriteTarget = (String, String, Option<BTreeMap<String, String>>);

/// One [`model_row`].
#[derive(Clone)]
pub(super) struct ModelRow {
    pub key: String,
    pub name: String,
    /// Whose model it is, for a reader, when the list holds more than one agent's.
    pub agent_name: Option<String>,
    /// The agent's glyph, where no heading names it.
    pub glyph: Option<AgentIconData>,
    /// What the agent says about the model, under the pointer.
    pub description: Option<String>,
    pub selected: bool,
    pub highlighted: bool,
    pub in_favorites: bool,
    pub favorite: Option<FavoriteTarget>,
    pub starred: bool,
    pub pick: SelectorAct,
}

/// A model on one line, and its star. A finger has no hover help, so there the description is a
/// second line. The star of a model that is neither in use nor a favorite
/// shows under the pointer.
pub(super) fn model_row<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, args: ModelRow, hooks: &SelectorHooks<S>) -> El {
    model_row_at(t, Scale::of(spec), spec.disabled, spec.agent_icons, args, hooks)
}

pub(super) fn model_row_at<S: 'static>(t: &'static Tokens, scale: Scale, disabled: bool, icons: Option<&AgentIcons>, args: ModelRow, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let name = args.name.trim().to_owned();
    let glyph = args.glyph.as_ref().map(|data| row().w(16.0).center().child(agent_glyph(t, icons, data, 16.0, c.foreground.alpha(0.8))));
    let mut words = text(name.clone()).font(scale.words()).color(c.foreground).single_line().truncate().min_w(0.0);
    let description = args.description.as_deref().map(str::trim).filter(|d| !d.is_empty() && *d != name);
    // Favorites mixes agents, and two of them can share a glyph.
    let agent = args.agent_name.as_deref().filter(|_| args.in_favorites);
    let said = description.is_some() || agent.is_some();
    if !said {
        words = words.help_when_truncated(name.clone());
    }
    let lines = (scale.touch && said).then(|| agent.into_iter().chain(description).collect::<Vec<_>>().join(" · "));
    let two_lines = lines.is_some();
    if let Some(d) = lines {
        words = col().child(words).child(text(d).font(scale.words()).color(c.muted_foreground).single_line().truncate().a11y_hidden());
    }
    let height = if two_lines && scale.phone { 56.0 } else { scale.row() };
    let mut main = row()
        .key(format!("{}-btn", args.key))
        .role("button")
        .label(row_accessible_name(&name, args.agent_name.as_deref()))
        .checked(args.selected)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(height)
        .pl(ROW_PX)
        .pr(8.0)
        .gap(ROW_PX)
        .items_center()
        .radius(6.0)
        .focusable(!disabled)
        .disabled(disabled)
        .children(glyph)
        .child(words.grow(1.0).shrink().min_w(0.0));
    if said && !scale.touch {
        main = main.help(row_tooltip(&name, agent, description));
    }
    if !disabled {
        let (on, pick) = (hooks.act.clone(), args.pick);
        main = main.on_press(move |s: &mut S, tx: &mut Tx| on(s, pick.clone(), tx));
    }
    let mut out = row()
        .key(args.key.clone())
        .w_full()
        .min_h(height)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(if args.selected { 0.0 } else { 0.06 }))
        .press(c.foreground.alpha(GHOST_PRESS))
        .hover_group()
        .child(main);
    // The keyboard highlight lies over the picked fill, as it does in a menu.
    out = match (args.selected, args.highlighted) {
        (true, true) => out.fill(c.foreground.alpha(MENU_PICKED + MENU_HIGHLIGHT * (1.0 - MENU_PICKED))),
        (true, false) => out.fill(c.foreground.alpha(MENU_PICKED)),
        (false, true) => out.fill(c.foreground.alpha(MENU_HIGHLIGHT)),
        (false, false) => out,
    };
    if let Some((config_id, model_id, options)) = args.favorite {
        let on = hooks.act.clone();
        let toggle = SelectorAct::ToggleFavorite { config_id, model_id, options, in_favorites: args.in_favorites };
        let mut star = favorite_star(t, args.starred, disabled, scale.icon_button()).key(format!("{}-star", args.key));
        if !args.starred && !args.selected && !scale.touch {
            star = star.group_opacity(0.0, 1.0);
        }
        if !disabled {
            star = star.on_press(move |s: &mut S, tx: &mut Tx| on(s, toggle.clone(), tx));
        }
        out = out.pr(if scale.touch { 0.0 } else { 4.0 }).child(star);
    }
    out
}

/// An agent behind "Add provider" or in the search results, with its state as a badge.
#[allow(clippy::too_many_arguments)]
pub(super) fn agent_row<S: 'static>(
    t: &'static Tokens,
    icons: Option<&AgentIcons>,
    key: String,
    tab: &AgentTab,
    badge: Option<&str>,
    highlighted: bool,
    disabled: bool,
    scale: Scale,
    on_pick: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = &t.colors;
    let mut r = row()
        .key(key)
        .role("button")
        .label(tab.name.clone())
        .w_full()
        .min_h(scale.row())
        .px(ROW_PX)
        .gap(ROW_PX)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .focusable(!disabled)
        .disabled(disabled)
        .child(row().w(16.0).center().child(agent_glyph(t, icons, &tab_icon_data(tab), 16.0, c.foreground.alpha(0.8))))
        .child(text(tab.name.clone()).font(scale.words()).color(c.foreground).single_line().truncate().grow(1.0).shrink().min_w(0.0));
    if highlighted {
        r = r.fill(c.foreground.alpha(MENU_HIGHLIGHT));
    }
    if let Some(badge) = badge {
        r = r.child(if scale.phone {
            text(badge.to_owned()).font(scale.words()).color(c.muted_foreground).single_line()
        } else {
            Badge::new(badge).variant(BadgeVariant::Neutral).build(t)
        });
    }
    if !disabled {
        r = r.on_press(on_pick);
    }
    r
}
