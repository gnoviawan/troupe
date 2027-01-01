//! The strip under the list: the model the next message runs on, and its options. It shows
//! whatever the list above it shows, at one height, so the panel never changes size.

use std::rc::Rc;

use model::selector::{ChoiceSection, PanelView, agent_tab_selected};
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::list::scroller;
use super::options::{Controls, effort_stop, inline_width, stops_of};
use super::rows::{ROW_PX, Scale, agent_glyph_or_bot, section_label};
use super::states::busy;
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::IconActionButton;
use crate::base::button::GHOST_PRESS;
use crate::composer::foot_fit::text_width;

const PX: f32 = 12.0;
const GLYPH: f32 = 14.0;
const GAP: f32 = 8.0;
/// What the model's name keeps when the options want the room.
const NAME_MIN: f32 = 112.0;

/// The options of the active model, by where they show.
pub(super) struct Options<'a> {
    effort: Option<&'a ChoiceSection>,
    /// On the strip's first line.
    inline: Vec<&'a ChoiceSection>,
    /// Behind "More options".
    more: Vec<&'a ChoiceSection>,
}

impl<'a> Options<'a> {
    /// The options in the order given, on a panel `width` wide: as many as fit beside the
    /// model's name. The phone keeps its line for Fast mode.
    pub fn of(spec: &'a SelectorSpec<'_>, width: f32, foot: bool) -> Self {
        let scale = Scale::of(spec);
        let (effort, mut rest): (Vec<_>, Vec<_>) = spec.edit_sections.iter().chain(&spec.rest_sections).partition(|s| s.id() == "thinking");
        if scale.phone {
            rest.sort_by_key(|s| s.id() != "fast");
        }
        let name = text_width(&spec.pinned_name, scale.words()).min(NAME_MIN);
        let room = width - 2.0 * PX - GLYPH - GAP - name;
        let fits = |shown: &[&ChoiceSection], more: bool| {
            let buttons: f32 = shown.iter().map(|s| inline_width(s, scale) + 2.0).sum();
            buttons + if more { scale.row() } else { 0.0 } <= room
        };
        let allowed = rest.iter().take_while(|s| !scale.phone || s.id() == "fast").count();
        let shown = (0..=allowed).rev().find(|n| fits(&rest[..*n], foot || *n < rest.len())).unwrap_or(0);
        let (inline, more) = rest.split_at(shown);
        Self { effort: effort.into_iter().next(), inline: inline.to_vec(), more: more.to_vec() }
    }

    /// Whether "More options" has anything to show; `foot`: what the phone adds to it.
    fn has_more(&self, foot: bool) -> bool {
        foot || !self.more.is_empty()
    }
}

/// The agent a busy chat was asked to switch to.
fn asked(spec: &SelectorSpec<'_>) -> Option<String> {
    let PanelView::Other { confirming: true, .. } = &spec.projection.view else { return None };
    Some(spec.projection.view_tab.as_ref().map_or_else(|| "this agent".to_owned(), |tab| tab.name.clone()))
}

fn more_key(key: &str) -> String {
    format!("{key}-options-more")
}

pub(super) fn strip<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    options: &Options<'_>,
    width: f32,
    foot: bool,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let key = &spec.key;
    let scale = Scale::of(spec);
    let height = if scale.touch { 106.0 } else { 80.0 };
    let frame = col().key(format!("{key}-selector-strip")).w_full().h(height).min_h(height).px(PX);
    if let Some(target) = asked(spec) {
        return frame.py(4.0).justify_center().child(busy(t, key, &spec.current_agent_name, &target, spec.turn_busy, scale.phone, hooks));
    }

    let has_more = options.has_more(foot);
    let mut stops = if spec.disabled { Vec::new() } else { stops_of(key, &options.inline) };
    if !spec.disabled {
        stops.extend(has_more.then(|| more_key(key)));
        stops.extend(options.effort.map(|effort| effort_stop(spec, effort, width - 2.0 * PX)));
    }
    let controls = Controls { t, spec, hooks, stops: Rc::from(stops) };

    let glyph = spec.chip_icon.as_ref().map(|data| agent_glyph_or_bot(t, spec.agent_icons, data, GLYPH, c.foreground.alpha(0.8)));
    // Before the agent lists its models, its own name stands in for one.
    let (name, ink) = if spec.pinned_name.is_empty() {
        let effective = spec.projection.effective_id.as_deref();
        let tab = spec.projection.all_tabs.iter().find(|tab| agent_tab_selected(tab, effective));
        (tab.map_or_else(|| if spec.crew_words() { "No AI picked" } else { "No provider yet" }.to_owned(), |tab| tab.name.clone()), c.muted_foreground)
    } else {
        (spec.pinned_name.clone(), c.foreground)
    };
    let mut line = row()
        .w_full()
        .h(scale.row())
        .items_center()
        .child(row().w(GLYPH).center().children(glyph))
        .child(
            text(name.clone())
                .key(format!("{key}-strip-model"))
                .font(scale.words())
                .color(ink)
                .single_line()
                .truncate()
                .help_when_truncated(name)
                .ml(GAP)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    for section in &options.inline {
        line = line.child(controls.inline_control(section, layer).ml(2.0));
    }
    if has_more {
        line = line.child(more_button(t, spec, scale, hooks));
    }
    let effort = match options.effort {
        Some(effort) => controls.effort(effort, width - 2.0 * PX, layer),
        None => {
            let unknown = spec.pinned_name.is_empty() || spec.picks_for.as_ref().is_some_and(|picks| !picks.options_known);
            let none = if unknown { "" } else { "No effort levels for this model" };
            row().key(format!("{key}-no-effort")).w_full().h(scale.row()).items_center().child(text(none).font(scale.words()).color(c.muted_foreground).single_line().truncate())
        }
    };
    frame.pt(6.0).pb(8.0).gap(4.0).child(line).child(effort)
}

/// Opens the options the strip has no room for in the list's place, and closes them.
fn more_button<S: 'static>(t: &Tokens, spec: &SelectorSpec<'_>, scale: Scale, hooks: &SelectorHooks<S>) -> El {
    let open = spec.options_open;
    let button = IconActionButton::new(&i::SLIDERS, "More options").size(scale.icon_button()).disabled(spec.disabled).build(t);
    let mut button = button.key(more_key(&spec.key)).expanded(open);
    if open {
        button = button.fill(t.colors.foreground.alpha(0.10));
    }
    if spec.disabled {
        return button;
    }
    let on = hooks.act.clone();
    button.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::ShowOptions(!open), tx))
}

/// The options behind "More options" for the list's place, when they are open: `foot` ends them.
pub(super) fn more_options<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    options: &Options<'_>,
    foot: Option<El>,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) -> Option<El> {
    if !spec.options_open || !options.has_more(foot.is_some()) {
        return None;
    }
    let c = &t.colors;
    let key = &spec.key;
    let scale = Scale::of(spec);
    let (on, back_to) = (hooks.act.clone(), more_key(key));
    let back = row()
        .key(format!("{key}-options-back"))
        .role("button")
        .label("Back to models")
        .w_full()
        .h(if scale.touch { 44.0 } else { 32.0 })
        .px(ROW_PX)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .press_on_return()
        .focusable(true)
        .child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(section_label(t, scale, "Options"))
        .on_press(move |s: &mut S, tx: &mut Tx| {
            on(s, SelectorAct::ShowOptions(false), tx);
            tx.focus(back_to.clone(), false);
        });
    let stops = if spec.disabled { Vec::new() } else { stops_of(key, &options.more) };
    let controls = Controls { t, spec, hooks, stops: Rc::from(stops) };
    let list = scroller(format!("{key}-options")).gap(1.0).children(controls.rows(&options.more, layer)).children(foot);
    Some(col().w_full().grow(1.0).shrink().min_h(0.0).child(back).child(list.thin_bar(t)))
}
