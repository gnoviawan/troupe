//! The flyout of an option: its choices in one menu on the overlay layer (a bottom sheet on
//! touch), beside its row in the option list and over its button in the strip.

use crate::glass::Float as _;
use model::selector::{ChoiceSection, OptionChoice};
use rune::{El, Key, KeyEvent, Spring, SpringPair, Transition, Tx, col, row, text};
use theme::Tokens;

use super::rows::{PANEL_PAD, ROW_PX};
use super::{MODE_OPTION, SelectorAct, SelectorHooks};
use crate::composer::controls::{Risk, mode_kind};
use crate::overlay::Placement;
use crate::type_::{LABEL_SECTION, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS};

/// A choice the agent refused (`use-option-values`' `REJECTED_TITLE`).
pub(super) const REJECTED_TITLE: &str = "Not available for this agent";

/// The key every element of the open flyout `id` is keyed under in the panel keyed
/// `panel_key`, and the row whose own press toggles it. Focus anywhere else, once it has been
/// inside, is a press or a Tab outside: the flyout closes and the press goes on.
#[must_use]
pub fn flyout_focus_keys(panel_key: &str, id: &str) -> (String, String) {
    (format!("{panel_key}-opt-flyout-{id}"), format!("{panel_key}-opt-{id}"))
}

/// `flyoutMotion` (`animated-menu-content.tsx`): it slides 4 points out of its anchor and fades
/// in over `--duration-quick` (150 ms), and fades out in two thirds of that, both on
/// `--ease-smooth-out`. A `Transition` runs on springs only, so critically damped smooth springs
/// of those token durations stand in for the curve. Reduced motion: no animation at all.
fn flyout_motion(t: &Tokens, over: bool) -> Transition {
    if crate::base::shimmer_text::reduced_motion() {
        return Transition::none();
    }
    let (x, y) = if over { (0.0, 4.0) } else { (-4.0, 0.0) };
    Transition::asymmetric(Transition::offset(x, y).combined(Transition::opacity()), Transition::opacity())
        .springs(SpringPair::new(Spring::smooth(secs(t.numbers.duration_quick), 0.0), Spring::smooth(secs(t.numbers.duration_quick * EXIT_RATIO), 0.0)))
}

/// The flyout's exit runs two thirds of its entrance (`flyoutMotion`); no token is that short.
const EXIT_RATIO: f32 = 2.0 / 3.0;

/// A token's milliseconds as a spring's seconds.
fn secs(ms: f32) -> f32 {
    (ms / 1000.0).max(0.001)
}

/// One option's choices, as its flyout lists them.
pub(super) struct ChoiceMenu<'a> {
    /// The menu's key; its choices are keyed under it.
    pub key: String,
    /// The option's own name: the menu's accessible name, its heading and the touch sheet's title.
    pub label: &'a str,
    pub section_id: &'a str,
    pub option_id: &'a str,
    pub value: Option<&'a str>,
    pub choices: &'a [OptionChoice],
    /// The row the flyout hangs from; focus goes back to it when the flyout closes.
    pub anchor: String,
}

impl<'a> ChoiceMenu<'a> {
    /// The menu of a choice option in the panel keyed `panel_key`; a toggle has none.
    pub fn of(panel_key: &str, section: &'a ChoiceSection) -> Option<Self> {
        let ChoiceSection::Radio { id, option_id, label, value, choices } = section else { return None };
        let (key, anchor) = flyout_focus_keys(panel_key, id);
        Some(Self { key, label, section_id: id, option_id, value: value.as_deref(), choices, anchor })
    }

    fn choice_key(&self, value: &str) -> String {
        format!("{}-{}-{value}", self.key, self.section_id)
    }

    /// The choices focus can reach, in order.
    fn stops(&self) -> Vec<String> {
        self.choices.iter().filter(|c| !c.unavailable).map(|c| self.choice_key(&c.value)).collect()
    }

    /// The choice focus starts on: the picked one, else the first.
    pub fn first(&self) -> Option<String> {
        self.choices
            .iter()
            .find(|c| !c.unavailable && self.value == Some(c.value.as_str()))
            .map(|c| self.choice_key(&c.value))
            .or_else(|| self.stops().into_iter().next())
    }
}

/// Opens the flyout `id` and moves focus onto `first`; `ring`: opened from the keyboard.
pub(super) fn open_choices<S: 'static>(act: &super::OnSelector<S>, s: &mut S, id: String, first: Option<&str>, ring: bool, tx: &mut Tx) {
    act(s, SelectorAct::ToggleFlyout(Some(id)), tx);
    if let Some(first) = first {
        tx.focus(first.to_owned(), ring);
    }
}

/// The choices beside their row (`over` their button, in the strip) on the panel surface (180 to
/// 256 wide), or in a bottom sheet on touch. Focus starts on the picked choice; Up, Down, Home and End move; Left, Escape and a
/// press outside close it and focus goes back to the row.
pub(super) fn option_flyout<S: 'static>(
    t: &'static Tokens,
    menu: &ChoiceMenu<'_>,
    over: bool,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let back = hooks.act.clone();
    let back_to = menu.anchor.clone();
    // Left and Escape close it and focus goes back to the row, before the panel hears Escape.
    let list = choice_list(t, menu, disabled, touch, hooks).on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
        if !matches!(k.key, Key::Left | Key::Escape) {
            return false;
        }
        back(s, SelectorAct::ToggleFlyout(None), tx);
        tx.focus(back_to.clone(), true);
        true
    });
    if touch {
        let sheet = col()
            .key(format!("{}-sheet", menu.key))
            .role("dialog")
            .label(menu.label.to_owned())
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .pt(12.0)
            .fill(c.popover)
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
            .corners([12.0, 12.0, 0.0, 0.0])
            .focus_return(&menu.anchor)
            .child(
                text(menu.label.to_owned())
                    .font(TEXT_TOUCH_MEDIUM)
                    .color(c.popover_foreground)
                    .single_line()
                    .truncate()
                    .px(20.0)
                    .pb(8.0),
            )
            .child(list);
        // React's `max-h-[70dvh]`: the scrim stays in reach over a long list.
        let sheet = match crate::overlay::window_height() {
            Some(h) => sheet.max_h(h * 0.7),
            None => sheet,
        };
        let close = hooks.act.clone();
        // The sheet is modal (`Sheet`): a press on its scrim only closes it.
        let dismiss = move |s: &mut S| close(s, SelectorAct::ToggleFlyout(None), &mut Tx::default());
        let sheet = crate::overlay::modal(sheet, true, dismiss);
        layer.push(crate::overlay::scrim_animated(t, format!("{}-scrim", menu.key), c.overlay.alpha(0.8)));
        let slide = crate::overlay::OverlayMotion::Sheet { edge: rune::Edge::Bottom };
        layer.push(crate::overlay::animate(sheet, slide, t));
        return;
    }
    // A non-modal popover (Radix `Popover`) hung from the row inside the panel's modal: a
    // press outside it reaches what it lands on (the search field, another model) as it closes
    // the flyout (`State::selector_flyout_focus_tick`). A press on its padding or a heading
    // keeps focus on the choice.
    let surface = crate::paint::shadows(
        col()
            .key(format!("{}-surface", menu.key))
            .min_w(180.0)
            .max_w(256.0)
            .radius(12.0)
            .float_fill(t, c.popover)
            .border(0.5, c.popover_edge)
            .focus_return(&menu.anchor)
            .preserve_focus_on_press(true)
            .child(list),
        &t.shadows.rail_hover_panel_shadow,
    );
    let surface = surface.transition(flyout_motion(t, over));
    if over {
        crate::overlay::at_anchor(&menu.anchor, Placement::TopEnd, 4.0, surface, layer);
    } else {
        crate::overlay::at_anchor(&menu.anchor, Placement::RightStart, 8.0, surface.offset(0.0, -4.0), layer);
    }
}

/// The choices as one menu under the option's name. The picked choice takes the selected fill,
/// with no tick; a refused one says so and cannot be picked.
fn choice_list<S: 'static>(t: &'static Tokens, menu: &ChoiceMenu<'_>, disabled: bool, touch: bool, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let (row_h, words) = if touch { (44.0, TEXT_TOUCH) } else { (28.0, TEXT_XS) };
    let stops = std::rc::Rc::new(if disabled { Vec::new() } else { menu.stops() });
    let first = menu.first();
    // Up and Down stop at the ends, Home and End jump there.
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
    // Its frame is never taller than the window has room for; a longer list scrolls in it.
    let mut out = col()
        .key(menu.key.clone())
        .role("menu")
        .label(menu.label.to_owned())
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    out = if touch {
        out.px(12.0).pb(12.0)
    } else {
        // The touch sheet's title names it there.
        out.padding(PANEL_PAD).child(
            row().h(28.0).px(ROW_PX).items_center().child(
                text(menu.label.to_owned()).font(LABEL_SECTION).color(c.muted_foreground).single_line().truncate().min_w(0.0),
            ),
        )
    };
    for choice in menu.choices {
        let selected = menu.value == Some(choice.value.as_str());
        let off = disabled || choice.unavailable;
        let me = menu.choice_key(&choice.value);
        let name = if choice.unavailable { format!("{} — {REJECTED_TITLE}", choice.name) } else { choice.name.clone() };
        // A finger has no hover help, so there the description is a second line.
        let description = choice.description.as_ref().filter(|_| !choice.unavailable);
        let detail = description.filter(|_| touch).map(|d| text(d.clone()).font(words).color(c.muted_foreground).wrap_anywhere().a11y_hidden());
        let risky = menu.option_id == MODE_OPTION && mode_kind(&choice.value).0 == Risk::Danger;
        let ink = if risky { c.warning } else { c.foreground };
        let mut item = row()
            .key(me.clone())
            .py(if detail.is_some() { 4.0 } else { 0.0 })
            .role("menuitemradio")
            .label(name)
            .checked(selected)
            .w_full()
            .min_h(row_h)
            .px(ROW_PX)
            .gap(8.0)
            .items_center()
            .radius(6.0)
            .focusable(!off)
            .disabled(off)
            .child(col().grow(1.0).min_w(0.0).child(text(choice.name.clone()).font(words).color(ink).single_line().truncate()).children(detail));
        if let Some(d) = description.filter(|_| !touch) {
            item = item.help(d.clone());
        }
        if selected {
            item = item.fill(c.foreground.alpha(0.10));
        }
        if choice.unavailable {
            item = item.opacity(0.6).child(text("Not available").font(words).color(c.muted_foreground).single_line());
        } else if !disabled {
            let on = hooks.act.clone();
            let (option_id, value) = (menu.option_id.to_owned(), choice.value.clone());
            item = item.hover(c.foreground.alpha(if selected { 0.0 } else { 0.06 })).press(c.foreground.alpha(crate::base::button::GHOST_PRESS)).on_press(
                move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::SetOption { option_id: option_id.clone(), value: value.clone() }, tx),
            );
        }
        out = out.child(nav(&me, item));
    }
    out
}
