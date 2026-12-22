//! The active model's options at the foot of the panel: Effort as a segmented track, Context
//! window and the other choices as rows that open a flyout, Fast mode and the other on/off
//! options as switches.

use std::rc::Rc;

use model::selector::{ChoiceSection, OptionChoice};
use rune::{El, Key, KeyEvent, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::flyout::{ChoiceMenu, REJECTED_TITLE, open_choices, option_flyout};
use super::panel::PANEL_WIDTH;
use super::rows::{PANEL_PAD, ROW_PX, section_label};
use super::{SelectorAct, SelectorHooks};
use crate::base::switch::{Switch, SwitchSize};
use crate::base::Segmented;
use crate::type_::{TEXT_XS, TEXT_XS_MEDIUM};

/// The control of an agent's thinking levels.
pub(super) const EFFORT: &str = "Effort";

/// The words the panel shows for an option: the model's Thinking and Context sections read
/// "Effort" and "Context window" here (the phone sheet has its own words for them).
fn title(section: &ChoiceSection) -> &str {
    match section {
        ChoiceSection::Radio { id, .. } if id == "thinking" => EFFORT,
        ChoiceSection::Radio { id, .. } if id == "context" => "Context window",
        ChoiceSection::Radio { label, .. } | ChoiceSection::Toggle { label, .. } => label,
    }
}

/// Whether every level's name fits its segment of an equal split of the track. Levels that would
/// be cut open a flyout instead.
fn fits_track(choices: &[OptionChoice]) -> bool {
    const TRACK: f32 = PANEL_WIDTH - 2.0 * (PANEL_PAD + ROW_PX) - 6.0;
    let n = choices.len() as f32;
    let each = (TRACK - 2.0 * (n - 1.0)) / n - 8.0;
    choices.len() > 1 && choices.iter().all(|c| rune::text::advance(&c.name, TEXT_XS_MEDIUM) <= each)
}

/// How an option is drawn.
enum Shape<'a> {
    Track(&'a [OptionChoice]),
    Flyout,
    Switch,
}

fn shape(section: &ChoiceSection, touch: bool) -> Shape<'_> {
    match section {
        ChoiceSection::Toggle { .. } => Shape::Switch,
        // The track's segments are 28 px, short of a finger: a touch row opens the sheet.
        ChoiceSection::Radio { id, choices, .. } if id == "thinking" && !touch && fits_track(choices) => Shape::Track(choices),
        ChoiceSection::Radio { .. } => Shape::Flyout,
    }
}

/// The key focus lands on when the arrows reach `section`.
fn stop_of(key: &str, section: &ChoiceSection, touch: bool) -> String {
    let base = format!("{key}-opt-{}", section.id());
    match (shape(section, touch), section) {
        (Shape::Switch, _) => format!("{base}-switch"),
        (Shape::Track(choices), ChoiceSection::Radio { value, .. }) => {
            let at = |on: &dyn Fn(&OptionChoice) -> bool| choices.iter().position(|c| !c.unavailable && on(c));
            let i = at(&|c| value.as_deref() == Some(c.value.as_str())).or_else(|| at(&|_| true)).unwrap_or(0);
            Segmented::segment_key(&base, i)
        }
        _ => base,
    }
}

/// The options of the active model, in the order given; none draws nothing. Up, Down, Home and
/// End move among them, stopping at the ends.
#[allow(clippy::too_many_arguments)]
pub(super) fn session_options<S: 'static>(
    t: &'static Tokens,
    key: &str,
    sections: &[&ChoiceSection],
    open_flyout: Option<&str>,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    layer: &mut Vec<El>,
) -> Option<El> {
    if sections.is_empty() {
        return None;
    }
    let stops: Rc<Vec<String>> = Rc::new(if disabled { Vec::new() } else { sections.iter().map(|s| stop_of(key, s, touch)).collect() });
    let mut out = col().key(format!("{key}-options")).w_full().gap(2.0);
    for section in sections {
        let (me, stops) = (stop_of(key, section, touch), stops.clone());
        let nav = move |_: &mut S, k: &KeyEvent, tx: &mut Tx| footer_nav(&stops, &me, k, tx);
        let row = match (shape(section, touch), section) {
            (Shape::Track(choices), ChoiceSection::Radio { option_id, value, .. }) => {
                effort_track(t, &format!("{key}-opt-{}", section.id()), title(section), option_id, value.as_deref(), choices, disabled, hooks).on_key(nav)
            }
            (_, ChoiceSection::Toggle { id, option_id, checked, .. }) => {
                switch_row(t, &format!("{key}-opt-{id}"), title(section), id == "fast", option_id, *checked, disabled, touch, hooks, nav)
            }
            (_, ChoiceSection::Radio { id, .. }) => {
                let Some(menu) = ChoiceMenu::of(key, section) else { continue };
                let open = open_flyout == Some(id.as_str());
                if open {
                    option_flyout(t, &menu, disabled, touch, hooks, layer);
                }
                choice_row(t, title(section), &menu, open, disabled, touch, hooks, nav)
            }
        };
        out = out.child(row);
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn effort_track<S: 'static>(
    t: &'static Tokens,
    key: &str,
    label: &str,
    option_id: &str,
    value: Option<&str>,
    choices: &[OptionChoice],
    disabled: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let names: Vec<&str> = choices.iter().map(|c| c.name.as_str()).collect();
    let enabled: Vec<bool> = choices.iter().map(|c| !disabled && !c.unavailable).collect();
    let helps: Vec<Option<&str>> = choices.iter().map(|c| if c.unavailable { Some(REJECTED_TITLE) } else { c.description.as_deref() }).collect();
    let active = choices.iter().position(|c| value == Some(c.value.as_str())).unwrap_or(usize::MAX);
    let on = hooks.act.clone();
    let option_id = option_id.to_owned();
    let values: Rc<[String]> = choices.iter().map(|c| c.value.clone()).collect();
    let track = Segmented::new(label, &names, active).options(&enabled).helps(&helps).build(t, key, false, move |s: &mut S, i: usize| {
        on(s, SelectorAct::SetOption { option_id: option_id.clone(), value: values[i].clone() }, &mut Tx::default());
    });
    col().key(key.to_owned()).w_full().pb(4.0).child(section_label(t, label)).child(row().w_full().px(ROW_PX).child(track))
}

/// The row every option shares: its glyph, if it has one, and its name.
fn option_row(t: &Tokens, key: &str, glyph: Option<&'static rune::Icon>, label: &str, touch: bool) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .role("button")
        .w_full()
        .min_h(if touch { 44.0 } else { 28.0 })
        .px(ROW_PX)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .children(glyph.map(|g| icon(g, 14.0).color(c.muted_foreground).a11y_hidden()))
        .child(text(label.to_owned()).font(TEXT_XS).color(c.foreground).single_line().truncate().grow(1.0).min_w(0.0).a11y_hidden())
}

#[allow(clippy::too_many_arguments)]
fn switch_row<S: 'static>(
    t: &'static Tokens,
    key: &str,
    label: &str,
    fast: bool,
    option_id: &str,
    checked: bool,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    nav: impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let flip = |e: El| -> El {
        let (on, option_id) = (hooks.act.clone(), option_id.to_owned());
        e.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::ToggleOption { option_id: option_id.clone(), checked: !checked }, tx))
    };
    let mut switch = Switch::new(checked).size(SwitchSize::Sm).disabled(disabled).label(label.to_owned()).build(t).key(format!("{key}-switch"));
    if !disabled {
        switch = flip(switch).on_key(nav);
    }
    let out = option_row(t, key, fast.then_some(&i::ZAP), label, touch).label(label.to_owned()).child(switch);
    if disabled { out.disabled(true) } else { flip(out) }
}

/// A choice option: its name, the value it has and a chevron. A press, Return or Right opens
/// its flyout beside the row.
#[allow(clippy::too_many_arguments)]
fn choice_row<S: 'static>(
    t: &'static Tokens,
    label: &str,
    menu: &ChoiceMenu<'_>,
    open: bool,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
    nav: impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let c = &t.colors;
    let current = menu
        .value
        .map_or_else(|| "Default".to_owned(), |v| menu.choices.iter().find(|ch| ch.value == v).map_or_else(|| v.to_owned(), |ch| ch.name.clone()));
    let mut out = option_row(t, &menu.anchor, None, label, touch)
        .label(format!("{label}: {current}"))
        .expanded(open)
        .focusable(!disabled)
        .disabled(disabled)
        .child(text(current).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().max_w(144.0).a11y_hidden())
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
    if open {
        out = out.fill(c.foreground.alpha(0.06));
    }
    if disabled {
        return out;
    }
    let first = menu.first();
    let id = menu.section_id.to_owned();
    let (press, press_first, press_id) = (hooks.act.clone(), first.clone(), id.clone());
    let on = hooks.act.clone();
    out.on_press(move |s: &mut S, tx: &mut Tx| {
        if open {
            press(s, SelectorAct::ToggleFlyout(None), tx);
        } else {
            open_choices(&press, s, press_id.clone(), press_first.as_deref(), false, tx);
        }
    })
    .on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
        if !touch && k.key == Key::Right {
            open_choices(&on, s, id.clone(), first.as_deref(), true, tx);
            return true;
        }
        nav(s, k, tx)
    })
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
