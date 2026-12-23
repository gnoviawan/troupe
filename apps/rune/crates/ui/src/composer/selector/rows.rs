//! The rows of the selector panel: section labels, model and agent rows, the hint lines and the
//! context bar.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use model::selector::{AgentTab, row_accessible_name};
use model::settings::accounts::usage_tone;
use rune::{Color, El, Icon, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::account::reading_ink;
use super::{ContextSummaryView, SelectorAct, SelectorHooks};
use crate::agent_icon::{AgentIconData, AgentIcons};
use crate::base::badge::{Badge, BadgeVariant};
use crate::base::button::GHOST_PRESS;
use crate::base::diff_stat_counts::tabular;
use crate::base::{IconActionButton, IconActionSize};
use crate::composer::controls::token_count;
use crate::overlay::menu::{MENU_HIGHLIGHT, MENU_PICKED};
use crate::type_::{LABEL_SECTION, TEXT_XS};

/// The panel's own edge, and a row's inset inside it: text starts 16 px in.
pub(super) const PANEL_PAD: f32 = 6.0;
pub(super) const ROW_PX: f32 = 10.0;

/// The star of a favorite, filled (`fill-current`).
static STAR_FILLED: LazyLock<Icon> = LazyLock::new(|| Icon {
    body: Box::leak(i::STAR.body.replacen("fill=\"none\"", "fill=\"currentColor\"", 1).into_boxed_str()),
    ..i::STAR
});

pub(super) fn section_label(t: &Tokens, label: impl Into<String>) -> El {
    row().w_full().h(28.0).px(ROW_PX).items_center().child(
        text(label.into()).font(LABEL_SECTION).color(t.colors.muted_foreground).single_line().truncate().min_w(0.0),
    )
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
pub(super) struct ModelRow {
    pub key: String,
    pub name: String,
    /// Whose model it is, when the row must say so.
    pub agent_name: Option<String>,
    /// What the agent says about the model; the agent's name takes its line when both are set.
    pub description: Option<String>,
    pub selected: bool,
    pub highlighted: bool,
    pub in_favorites: bool,
    pub favorite: Option<FavoriteTarget>,
    pub starred: bool,
    pub pick_config: Option<String>,
    pub pick_model: String,
    pub pick_values: Option<BTreeMap<String, String>>,
}

impl ModelRow {
    /// The second line, if the row has one.
    fn detail(&self) -> Option<String> {
        self.agent_name
            .clone()
            .or_else(|| self.description.as_deref().map(str::trim).filter(|d| !d.is_empty() && *d != self.name.trim()).map(str::to_owned))
    }

    /// The row's drawn height with a mouse.
    pub fn height(&self) -> f32 {
        if self.detail().is_some() { 44.0 } else { 28.0 }
    }
}

/// A model: its agent's glyph, its name over what the agent says about it, and its star. The
/// star of a model that is neither picked nor a favorite shows under the pointer.
pub(super) fn model_row<S: 'static>(t: &'static Tokens, glyphs: Glyphs<'_>, args: ModelRow, disabled: bool, touch: bool, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let h = if touch { 44.0 } else { args.height() };
    let detail = args.detail();
    let glyph = args.pick_config.as_deref().map(|cid| glyphs.view(t, &glyphs.data(cid), 16.0, c.foreground.alpha(0.8)));
    let mut words = col().grow(1.0).min_w(0.0).child(text(args.name.trim().to_owned()).font(TEXT_XS).color(c.foreground).single_line().truncate());
    if let Some(detail) = detail {
        words = words.child(text(detail.clone()).font(TEXT_XS).color(if args.selected { c.foreground } else { c.muted_foreground }).single_line().truncate().help_when_truncated(detail));
    }
    let mut main = row()
        .key(format!("{}-btn", args.key))
        .role("button")
        .label(row_accessible_name(&args.name, args.agent_name.as_deref()))
        .checked(args.selected)
        .grow(1.0)
        .min_w(0.0)
        .h(h)
        .pl(ROW_PX)
        .pr(8.0)
        .gap(ROW_PX)
        .items_center()
        .radius(6.0)
        .focusable(!disabled)
        .disabled(disabled)
        .child(row().w(16.0).center().children(glyph))
        .child(words);
    if !disabled {
        let on = hooks.act.clone();
        let pick = SelectorAct::PickModel { config_id: args.pick_config, model_id: args.pick_model, values: args.pick_values };
        main = main.on_press(move |s: &mut S, tx: &mut Tx| on(s, pick.clone(), tx));
    }
    let mut out = row()
        .key(args.key.clone())
        .w_full()
        .min_h(h)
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
        let mut star = favorite_star(t, args.starred, disabled, IconActionSize::Sm).key(format!("{}-star", args.key));
        if !args.starred && !args.selected && !touch {
            star = star.group_opacity(0.0, 1.0);
        }
        if !disabled {
            star = star.on_press(move |s: &mut S, tx: &mut Tx| on(s, toggle.clone(), tx));
        }
        out = out.pr(4.0).child(star);
    }
    out
}

/// An agent in "More agents" or in the search results, with its state as a badge.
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
    let mut r = row()
        .key(key)
        .role("button")
        .label(tab.name.clone())
        .w_full()
        .min_h(if touch { 44.0 } else { 28.0 })
        .px(ROW_PX)
        .gap(ROW_PX)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .focusable(!disabled)
        .disabled(disabled)
        .child(row().w(16.0).center().child(agent_glyph(t, icons, &tab_icon_data(tab), 16.0, c.foreground.alpha(0.8))))
        .child(text(tab.name.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate().grow(1.0).min_w(0.0));
    if highlighted {
        r = r.fill(c.foreground.alpha(0.06));
    }
    if let Some(badge) = badge {
        r = r.child(Badge::new(badge).variant(BadgeVariant::Neutral).build(t));
    }
    if !disabled {
        r = r.on_press(on_pick);
    }
    r
}

/// A line that says what a pick on this tab does, after a hairline.
pub(super) fn hint_row(t: &Tokens, glyph: Option<&'static Icon>, words: String) -> El {
    let c = &t.colors;
    let glyph = glyph.map(|g| row().h(16.0).items_center().child(icon(g, 14.0).color(c.muted_foreground).a11y_hidden()));
    col().w_full().child(divider(t)).child(
        row()
            .w_full()
            .min_h(28.0)
            .px(ROW_PX)
            .py(6.0)
            .gap(8.0)
            .children(glyph)
            .child(text(words).font(TEXT_XS).color(c.muted_foreground).wrap_anywhere().shrink().min_w(0.0)),
    )
}

/// The conversation's share of the context window: the words, and a bar under them.
pub(super) fn context_summary(t: &Tokens, usage: &ContextSummaryView) -> El {
    let c = &t.colors;
    let percent = usage.percent.round();
    let words = format!("{} / {} · {}%", token_count(usage.conversation_used), token_count(usage.conversation_size), percent as i64);
    let ink = reading_ink(t, usage_tone(percent));
    col()
        .key("selector-context-summary")
        .help(usage.title())
        .w_full()
        .px(ROW_PX)
        .py(8.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(text("Context").font(TEXT_XS).color(c.muted_foreground).grow(1.0))
                .child(text(words).key("selector-context-words").font(tabular(TEXT_XS)).color(ink).single_line()),
        )
        .child(
            row().key("selector-context-bar").w_full().h(4.0).radius(2.0).fill(c.muted).a11y_hidden().child(
                el().key("fill").h(4.0).radius(2.0).fill(ink).w_frac((usage.percent / 100.0).clamp(0.0, 1.0) as f32),
            ),
        )
}
