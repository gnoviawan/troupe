//! The controls of the active model's options: Effort as a segmented track, Context window and
//! the other choices as buttons or rows that open a flyout, Fast mode and the other on/off
//! options as switches. The strip lays out those it has the room for ([`super::strip`]); the
//! rest list as rows.

use std::rc::Rc;

use model::selector::{ChoiceSection, OptionChoice};
use rune::{Color, El, Key, KeyEvent, Tx, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::flyout::{ChoiceMenu, REJECTED_TITLE, open_choices, option_flyout};
use super::rows::{ROW_PX, Scale, move_focus};
use super::{MODE_OPTION, SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::switch::{Switch, SwitchSize};
use crate::base::Segmented;
use crate::composer::controls::{Risk, chevron, mode_kind};
use crate::composer::foot_fit::text_width;
use crate::type_::{TEXT_TOUCH_MEDIUM, TEXT_XS_MEDIUM};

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

/// The gap between the parts of an inline control, and the controls themselves.
const GAP: f32 = 6.0;
const CHEVRON: f32 = 14.0;

/// Whether every level's name fits its segment of an equal split of a track `width` wide. Levels
/// that would be cut, or too narrow for a finger, open a flyout instead.
pub(super) fn fits_track(choices: &[OptionChoice], width: f32, scale: Scale) -> bool {
    let font = if scale.phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM };
    let n = choices.len() as f32;
    let segment = (width - 6.0 - 2.0 * (n - 1.0)) / n;
    let each = segment - 8.0;
    choices.len() > 1 && (!scale.touch || segment >= 44.0) && choices.iter().all(|c| text_width(&c.name, font) <= each)
}

/// The key of an option's control, and of what focus lands on in it.
fn control_key(key: &str, section: &ChoiceSection) -> String {
    format!("{key}-opt-{}", section.id())
}

fn stop_of(key: &str, section: &ChoiceSection) -> String {
    let base = control_key(key, section);
    if matches!(section, ChoiceSection::Toggle { .. }) { format!("{base}-switch") } else { base }
}

/// The value a choice option shows, and whether it is a mode that asks for nothing.
fn current(section: &ChoiceSection) -> (String, bool) {
    let ChoiceSection::Radio { value, choices, option_id, .. } = section else { return (String::new(), false) };
    let Some(value) = value else { return ("Default".to_owned(), false) };
    let name = choices.iter().find(|c| c.value == *value).map_or_else(|| value.clone(), |c| c.name.clone());
    (name, option_id == MODE_OPTION && mode_kind(value).0 == Risk::Danger)
}

fn value_ink(t: &Tokens, risky: bool) -> Color {
    if risky { t.colors.warning } else { t.colors.muted_foreground }
}

/// The word an inline switch has the room for.
fn short(section: &ChoiceSection) -> &str {
    if section.id() == "fast" { "Fast" } else { title(section) }
}

fn switch_size(scale: Scale) -> (SwitchSize, f32) {
    if scale.phone { (SwitchSize::Ios, 51.0) } else { (SwitchSize::Sm, 28.0) }
}

/// How wide [`inline_control`] draws.
pub(super) fn inline_width(section: &ChoiceSection, scale: Scale) -> f32 {
    let words = |w: &str| text_width(w, scale.words());
    match section {
        ChoiceSection::Toggle { .. } => 2.0 * GAP + words(short(section)) + GAP + switch_size(scale).1,
        ChoiceSection::Radio { .. } => 2.0 * GAP + words(&current(section).0) + 4.0 + CHEVRON,
    }
}

/// What the options share: the panel they are in, and the stops the arrows move among.
pub(super) struct Controls<'a, 'b, S> {
    pub t: &'static Tokens,
    pub spec: &'a SelectorSpec<'b>,
    pub hooks: &'a SelectorHooks<S>,
    pub stops: Rc<[String]>,
}

/// The stops of `sections`, in order.
pub(super) fn stops_of(key: &str, sections: &[&ChoiceSection]) -> Vec<String> {
    sections.iter().map(|s| stop_of(key, s)).collect()
}

/// The stop of an effort control `width` wide: its picked segment, or the button.
pub(super) fn effort_stop(spec: &SelectorSpec<'_>, section: &ChoiceSection, width: f32) -> String {
    let base = control_key(&spec.key, section);
    let ChoiceSection::Radio { value, choices, .. } = section else { return base };
    if !fits_track(choices, width, Scale::of(spec)) {
        return base;
    }
    let at = |on: &dyn Fn(&OptionChoice) -> bool| choices.iter().position(|c| !c.unavailable && on(c));
    let i = at(&|c| value.as_deref() == Some(c.value.as_str())).or_else(|| at(&|_| true)).unwrap_or(0);
    Segmented::segment_key(&base, i)
}

impl<S: 'static> Controls<'_, '_, S> {
    fn scale(&self) -> Scale {
        Scale::of(self.spec)
    }

    fn nav(&self, me: String) -> impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + use<S> {
        let stops = self.stops.clone();
        move |_: &mut S, k: &KeyEvent, tx: &mut Tx| move_focus(&stops, &me, k, tx)
    }

    /// Effort over the strip's whole `width`: a track, or a row that opens the levels.
    pub fn effort(&self, section: &ChoiceSection, width: f32, layer: &mut Vec<El>) -> El {
        let (key, scale) = (control_key(&self.spec.key, section), self.scale());
        let ChoiceSection::Radio { option_id, value, choices, .. } = section else { return row() };
        if !fits_track(choices, width, scale) {
            return self.choice_row(section, true, layer);
        }
        let disabled = self.spec.disabled;
        let names: Vec<&str> = choices.iter().map(|c| c.name.as_str()).collect();
        let enabled: Vec<bool> = choices.iter().map(|c| !disabled && !c.unavailable).collect();
        let helps: Vec<Option<&str>> = choices.iter().map(|c| if c.unavailable { Some(REJECTED_TITLE) } else { c.description.as_deref() }).collect();
        let active = choices.iter().position(|c| value.as_deref() == Some(c.value.as_str())).unwrap_or(usize::MAX);
        let (on, option_id) = (self.hooks.act.clone(), option_id.clone());
        let values: Rc<[String]> = choices.iter().map(|c| c.value.clone()).collect();
        let mut track = Segmented::new(EFFORT, &names, active).options(&enabled).helps(&helps);
        if scale.touch {
            track = track.touch(if scale.phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM });
        }
        let track = track.build(self.t, &key, false, move |s: &mut S, i: usize| {
            on(s, SelectorAct::SetOption { option_id: option_id.clone(), value: values[i].clone() }, &mut Tx::default());
        });
        row().key(key).w_full().child(track).on_key(self.nav(effort_stop(self.spec, section, width)))
    }

    /// The option's control on the strip's first line.
    pub fn inline_control(&self, section: &ChoiceSection, layer: &mut Vec<El>) -> El {
        let (t, scale) = (self.t, self.scale());
        let c = &t.colors;
        let base = row()
            .key(control_key(&self.spec.key, section))
            .role("button")
            .h(scale.row())
            .px(GAP)
            .items_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06));
        match section {
            ChoiceSection::Toggle { .. } => {
                let words = text(short(section).to_owned()).font(scale.words()).color(c.muted_foreground).single_line().a11y_hidden();
                self.switch(section, base.gap(GAP).child(words))
            }
            ChoiceSection::Radio { .. } => {
                let (value, risky) = current(section);
                let ink = value_ink(t, risky);
                let words = text(value).font(scale.words()).color(ink).single_line().a11y_hidden();
                let mut button = base.gap(4.0).child(words).child(chevron(ink));
                // The open menu says the name itself.
                if self.spec.open_flyout.as_deref() != Some(section.id()) {
                    button = button.help(title(section).to_owned());
                }
                self.choice(section, button, true, layer)
            }
        }
    }

    /// The options as rows under each other.
    pub fn rows(&self, sections: &[&ChoiceSection], layer: &mut Vec<El>) -> Vec<El> {
        sections
            .iter()
            .map(|section| match section {
                ChoiceSection::Toggle { .. } => self.switch(section, self.row(section)),
                ChoiceSection::Radio { .. } => self.choice_row(section, false, layer),
            })
            .collect()
    }

    /// The row every option shares: its glyph, if it has one, and its name.
    fn row(&self, section: &ChoiceSection) -> El {
        let (c, scale) = (&self.t.colors, self.scale());
        row()
            .key(control_key(&self.spec.key, section))
            .role("button")
            .w_full()
            .min_h(scale.row())
            .px(ROW_PX)
            .gap(8.0)
            .items_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06))
            .children((section.id() == "fast").then(|| icon(&i::ZAP, 14.0).color(c.muted_foreground).a11y_hidden()))
            .child(text(title(section).to_owned()).font(scale.words()).color(c.foreground).single_line().truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden())
    }

    /// `out` ending in the switch of an on/off option; a press anywhere on it flips it.
    fn switch(&self, section: &ChoiceSection, out: El) -> El {
        let ChoiceSection::Toggle { option_id, checked, .. } = section else { return out };
        let (checked, label, disabled) = (*checked, title(section).to_owned(), self.spec.disabled);
        let flip = |e: El| -> El {
            let (on, option_id) = (self.hooks.act.clone(), option_id.clone());
            e.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::ToggleOption { option_id: option_id.clone(), checked: !checked }, tx))
        };
        let me = stop_of(&self.spec.key, section);
        let mut switch = Switch::new(checked).size(switch_size(self.scale()).0).disabled(disabled).label(label.clone()).build(self.t).key(me.clone());
        if !disabled {
            switch = flip(switch).on_key(self.nav(me));
        }
        let out = out.label(label).child(switch);
        if disabled { out.disabled(true) } else { flip(out) }
    }

    /// A choice option as a row: its name, the value it has and a chevron. `over`: its levels
    /// open over it, not beside it.
    fn choice_row(&self, section: &ChoiceSection, over: bool, layer: &mut Vec<El>) -> El {
        let c = &self.t.colors;
        let (value, risky) = current(section);
        let words = text(value).font(self.scale().words()).color(value_ink(self.t, risky)).single_line().truncate().max_w(168.0).a11y_hidden();
        let glyph = if over { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
        let out = self.row(section).child(words).child(icon(glyph, CHEVRON).color(c.muted_foreground).a11y_hidden());
        self.choice(section, out, over, layer)
    }

    /// `out` as the button of a choice option. A press, Return or Right opens its choices.
    fn choice(&self, section: &ChoiceSection, out: El, over: bool, layer: &mut Vec<El>) -> El {
        let Some(menu) = ChoiceMenu::of(&self.spec.key, section) else { return out };
        let (disabled, touch) = (self.spec.disabled, self.scale().touch);
        let open = self.spec.open_flyout.as_deref() == Some(section.id());
        let mut out = out.label(format!("{}: {}", title(section), current(section).0)).expanded(open).focusable(!disabled).press_on_return().disabled(disabled);
        if open {
            option_flyout(self.t, &menu, over, disabled, touch, self.hooks, layer);
            out = out.fill(self.t.colors.foreground.alpha(0.06));
        }
        if disabled {
            return out;
        }
        let first = menu.first();
        let id = menu.section_id.to_owned();
        let nav = self.nav(menu.anchor.clone());
        let (press, press_first, press_id) = (self.hooks.act.clone(), first.clone(), id.clone());
        let on = self.hooks.act.clone();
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
}
