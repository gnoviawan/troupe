//! The composer's own controls in the row under the card: the shell every chip there shares, the
//! mode chip and the context ring with its card
//! (`ContextUsageDetails`).

use std::rc::Rc;

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use model::settings::accounts::UsageTone;

use super::foot_fit::text_width;
use crate::overlay::{Placement, Popover};
use crate::{Button, ButtonSize, ButtonVariant};
use crate::base::diff_stat_counts::tabular;
use crate::pointer::{self, TOUCH_TARGET};
use crate::type_::{TEXT_XS, TEXT_XS_MEDIUM};

/// How much a mode lets the agent do without asking (`ModeRisk`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Ask,
    Act,
    Danger,
    Other,
}

/// `MODE_KINDS`: the known modes' risk and glyph.
pub fn mode_kind(id: &str) -> (Risk, &'static rune::Icon) {
    match id {
        "default" | "troupe-ask" => (Risk::Ask, &super::glyphs::SHIELD),
        "plan" => (Risk::Ask, &i::LIST_CHECKS),
        "ask" => (Risk::Ask, &i::MESSAGE_QUESTION),
        "read-only" => (Risk::Ask, &i::EYE),
        "acceptEdits" | "accept-edits" => (Risk::Act, &i::FILE_EDIT),
        "auto" => (Risk::Act, &i::SPARKLES),
        "agent" => (Risk::Act, &i::BOT),
        "workspace-write" => (Risk::Act, &i::FOLDER_EDIT),
        "bypassPermissions" | "agent-full-access" | "fullAccess" => (Risk::Danger, &super::glyphs::SHIELD_OFF),
        _ => (Risk::Other, &i::BOT),
    }
}

/// One mode of the menu.
pub struct ModeRow {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

/// The chat's modes, the current one, and whether the menu is open.
pub struct ModeView {
    pub current: String,
    pub modes: Vec<ModeRow>,
    pub agent_name: Option<String>,
    pub open: bool,
    /// The mode cannot change now: a read-only chat, or one that is starting.
    pub disabled: bool,
    /// The modes are OpenCode's agents (`opencode_modes`).
    pub opencode: bool,
}

/// The context window the agent reports (`SessionUsage`).
#[derive(Clone, Debug, PartialEq)]
pub struct UsageView {
    pub used: f64,
    pub size: f64,
    pub baseline: f64,
    pub open: bool,
    /// The card's Compact button, when the agent lists `/compact`.
    pub compact: Option<super::selector::sheet::CompactView>,
    /// The agent's reported cost, formatted, when it is meaningful (`isMeaningfulReportedCost`).
    pub cost: Option<String>,
    /// The agent reports once per turn: the ring shows from the first report, with no setup part.
    pub per_turn: bool,
    /// The count is from before a compaction.
    pub stale: bool,
}

/// A press on a control: open or close a surface, or pick a mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlAct {
    ModeMenu(bool),
    Mode(String),
    Usage(bool),
    /// The context card's Compact (`onCompact`).
    Compact,
}

pub type OnControl<S> = Rc<dyn Fn(&mut S, ControlAct)>;

/// `modeChipLabel`.
pub fn chip_label(id: &str, name: &str) -> String {
    match id {
        "default" => "Ask first".into(),
        "bypassPermissions" => "Bypass".into(),
        _ => name.to_owned(),
    }
}

/// A chip of the row under the card: 28 points, quiet until hovered, lit while its menu is open.
/// A finger reaches 44 points of it without the row growing.
pub(super) fn chip(t: &Tokens, key: String, label: String, open: bool) -> El {
    let c = &t.colors;
    let (h, my) = if pointer::coarse() { (TOUCH_TARGET, (CHIP_H - TOUCH_TARGET) / 2.0) } else { (CHIP_H, 0.0) };
    let chip = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .h(h)
        .my(my)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(crate::base::button::GHOST_PRESS));
    if open { chip.fill(c.foreground.alpha(CHIP_OPEN)) } else { chip }
}

const CHIP_H: f32 = 28.0;
/// The wash of a control whose menu is open.
pub(super) const CHIP_OPEN: f32 = 0.1;

/// A chip that takes no press now.
pub(super) fn off(chip: El) -> El {
    chip.disabled(true).opacity(0.5)
}

/// The chevron that ends a chip with a menu.
pub(super) fn chevron(ink: rune::Color) -> El {
    icon(&i::CHEVRON_DOWN, 14.0).color(ink).a11y_hidden()
}

/// The words of the mode chip, and whether the mode asks for nothing.
pub(super) fn mode_words(view: &ModeView) -> (String, bool) {
    let name = view.modes.iter().find(|m| m.id == view.current).map_or("Agent", |m| m.name.as_str());
    if view.opencode {
        return (super::opencode_modes::name(&view.current, name), false);
    }
    (chip_label(&view.current, name), mode_kind(&view.current).0 == Risk::Danger)
}

/// How wide the pill of a mode that asks for nothing draws.
pub(super) fn warning_width(view: &ModeView) -> f32 {
    56.0 + text_width(&mode_words(view).0, TEXT_XS)
}

/// The current mode's glyph and label with its menu. A mode that asks for nothing is a warning
/// pill, which always says its name; another is its glyph alone where the row has no room (not
/// `named`).
pub fn mode_chip<S: 'static>(t: &'static Tokens, key: &str, view: &ModeView, named: bool, placement: Placement, on: &OnControl<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let name = view.modes.iter().find(|m| m.id == view.current).map_or("Agent", |m| m.name.as_str());
    let glyph = if view.opencode { super::opencode_modes::glyph(&view.current) } else { mode_kind(&view.current).1 };
    let (words, danger) = mode_words(view);
    let toggle = on.clone();
    let open = view.open;
    let ink = if danger {
        c.warning
    } else if open {
        c.foreground
    } else {
        c.muted_foreground
    };
    let mut chip = chip(t, format!("{key}-mode"), words.clone(), open)
        .child(icon(glyph, 14.0).color(ink))
        .children(named.then(|| text(words.clone()).font(TEXT_XS).color(ink).single_line().truncate().min_w(0.0)))
        .child(chevron(ink))
        .shrink()
        .min_w(0.0);
    chip = if view.disabled { off(chip) } else { chip.on_press(move |s: &mut S| toggle(s, ControlAct::ModeMenu(!open))) };
    if view.opencode && view.modes.len() > 1 {
        chip = chip.help(format!("{words} (Shift+Tab to switch)"));
    } else if !named {
        chip = chip.help(format!("Mode: {words}"));
    }
    if danger {
        chip = chip.radius(6.0).mx(2.0).fill(c.warning.alpha(0.1)).help(name.to_owned());
        if !pointer::coarse() {
            chip = chip.h(24.0);
        }
    }
    super::mode_menu::mode_menu(t, key, view, placement, on, layer, chip)
}

/// `formatTokenCount`: whole tokens under a thousand, else one decimal with K or M.
pub fn token_count(value: f64) -> String {
    if !value.is_finite() || value < 0.0 {
        return "0".into();
    }
    if value < 1_000.0 {
        return format!("{}", value.round());
    }
    let (n, unit) = if value < 1_000_000.0 { (value / 1_000.0, "K") } else { (value / 1_000_000.0, "M") };
    let n = (n * 10.0).round() / 10.0;
    if n.fract() == 0.0 { format!("{n:.0}{unit}") } else { format!("{n:.1}{unit}") }
}

impl UsageView {
    /// `displayedUsagePercent`.
    pub fn percent(&self) -> f64 {
        if self.size > 0.0 { (self.used.max(0.0) / self.size * 100.0).clamp(0.0, 100.0) } else { 0.0 }
    }

    /// `shouldShowSessionUsage` past the user-message check: a real report whose
    /// conversation part rounds to one percent or more.
    pub fn shown(&self) -> bool {
        if !(self.used.is_finite() && self.size.is_finite() && self.baseline.is_finite()) || self.size <= 0.0 || self.used <= 0.0 {
            return false;
        }
        if self.per_turn {
            return true;
        }
        let baseline = self.baseline.min(self.used).min(self.size);
        let (used, size) = ((self.used - baseline).max(0.0), (self.size - baseline).max(0.0));
        used > 0.0 && size > 0.0 && (used / size * 100.0).round() >= 1.0
    }
}

/// How wide [`context_ring`] draws.
pub(super) fn ring_width(usage: &UsageView) -> f32 {
    let percent = usage.percent().round();
    if usage.tone() == UsageTone::Normal { 26.0 } else { 36.0 + text_width(&format!("{percent}%"), tabular(TEXT_XS)) }
}

/// `ContextUsageIndicator`: a 14-point ring (the share used, clockwise from the top) that opens
/// the context card. Near the limit it takes its tone and says the percentage.
pub fn context_ring<S: 'static>(t: &'static Tokens, key: &str, usage: &UsageView, on: &OnControl<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let percent = usage.percent();
    let tone = usage.tone();
    let near = tone != UsageTone::Normal;
    let ink = match tone {
        UsageTone::Normal => c.muted_foreground,
        UsageTone::Warning => c.warning,
        UsageTone::Critical => c.destructive,
    };
    let circumference = std::f32::consts::PI * 14.0;
    let filled = (percent as f32 / 100.0 * circumference).clamp(0.01, circumference - 0.01);
    let ring = el()
        .size(14.0, 14.0)
        .radius(7.0)
        .border(2.0, ink.alpha(0.22))
        .child(
            el()
                .size(14.0, 14.0)
                .radius(7.0)
                .border(2.0, ink)
                .border_dash(filled, circumference - filled)
                .pin(Some(0.0), Some(0.0), None, None),
        );
    let ring = if usage.stale { ring.opacity(0.5) } else { ring };
    let size = usage.size.max(0.0);
    let used = usage.used.max(0.0).min(size);
    let limit = match tone {
        UsageTone::Normal => "",
        UsageTone::Warning => ", nearing the limit",
        UsageTone::Critical => ", at the limit",
    };
    let limit = if usage.stale { ", before compacting" } else { limit };
    let label = format!("Context {}%, {} of {} tokens{limit}", percent.round(), token_count(used), token_count(size));
    let (toggle, open) = (on.clone(), usage.open);
    let button = chip(t, format!("{key}-context"), label, open)
        .px(if near { 8.0 } else { 6.0 })
        .child(ring)
        .children(near.then(|| text(format!("{}%", percent.round())).font(tabular(TEXT_XS)).color(ink)))
        .on_press(move |s: &mut S| toggle(s, ControlAct::Usage(!open)));
    let setup = usage.baseline.max(0.0).min(used);
    let conversation = used - setup;
    let fraction = |n: f64| if size > 0.0 { (n / size) as f32 } else { 0.0 };
    let bar = row()
        .w_full()
        .h(6.0)
        .gap(2.0)
        .radius(3.0)
        .fill(c.muted)
        .children((!usage.per_turn).then(|| el().h_full().w_frac(fraction(setup)).radius(3.0).fill(c.muted_foreground)))
        .child(el().h_full().w_frac(fraction(conversation)).radius(3.0).fill(if near { ink } else { c.foreground }));
    let line = |dot: rune::Color, name: &str, n: f64| {
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(el().size(6.0, 6.0).radius(3.0).fill(dot))
            .child(text(name.to_owned()).font(TEXT_XS).color(c.muted_foreground).grow(1.0))
            .child(text(token_count(n)).font(tabular(TEXT_XS)).color(c.foreground))
    };
    // A live readout. `motion.md`: "A value changes in a figure → no animation", so the new
    // value lands at once; tabular figures keep its width steady as the digits change.
    let rolling = |name: String, label: String, ink: rune::Color| text(label).key(name).font(tabular(TEXT_XS)).color(ink);
    let card = col()
        .key(format!("{key}-context-card"))
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(text("Context window").font(TEXT_XS_MEDIUM).color(c.foreground).grow(1.0))
                .child(rolling(format!("{key}-context-percent"), format!("{}% used", percent.round()), ink)),
        )
        .child(if usage.stale { bar.opacity(0.5) } else { bar })
        .child(
            col()
                .w_full()
                .gap(4.0)
                .children((!usage.per_turn).then(|| line(c.muted_foreground, "Setup", setup)))
                .child(line(if near { ink } else { c.foreground }, if usage.per_turn { "Used" } else { "Conversation" }, conversation)),
        )
        .children(usage.stale.then(|| super::stale_usage::note(t, key)));
    let card = match usage.compact {
        Some(compact) => {
            let pending = compact.phase == model::compact::CompactPhase::Pending;
            let off = pending || compact.blocked;
            let press = on.clone();
            card.child(
                Button::new(if pending { "Compacting…" } else { "Compact" })
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .icon(&i::MINIMIZE2)
                    .glyph(14.0)
                    .disabled(off)
                    .build(t)
                    .w_full()
                    .key(format!("{key}-compact"))
                    .on_press(move |s: &mut S| press(s, ControlAct::Compact)),
            )
        }
        None => card,
    };
    // "Reported cost", under the Compact button and above the foot.
    let card = match &usage.cost {
        Some(cost) => card.child(
            col()
                .key(format!("{key}-context-cost"))
                .w_full()
                .gap(2.0)
                .pt(8.0)
                .border_sides([0.5, 0.0, 0.0, 0.0], c.border.alpha(0.6))
                .child(text(if usage.per_turn { "Total cost of this chat" } else { "Reported cost" }).font(TEXT_XS).color(c.muted_foreground))
                .child(text(cost.clone()).font(TEXT_XS_MEDIUM).color(c.foreground)),
        ),
        None => card,
    };
    let left = token_count(size - used);
    let mut foot = col()
        .w_full()
        .pt(8.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border.alpha(0.6))
        .child(rolling(
            format!("{key}-context-left"),
            match tone {
                _ if usage.stale => "New count after the next turn".to_owned(),
                UsageTone::Normal => format!("{left} left"),
                UsageTone::Warning => format!("Nearing the limit · {left} left"),
                UsageTone::Critical => format!("At the limit · {left} left"),
            },
            ink,
        ));
    if usage.compact.is_some_and(|k| k.phase == model::compact::CompactPhase::Failed) {
        foot = foot.child(
            text("Compact didn't finish")
                .key(format!("{key}-compact-failed"))
                .role("status")
                .font(TEXT_XS)
                .color(c.destructive)
                .mt(2.0),
        );
    }
    let card = card.child(foot);
    let close = on.clone();
    Popover::new(format!("{key}-context-popover"), button)
        .label("Context window")
        .child(card)
        .open(usage.open)
        .placement(Placement::TopEnd)
        .width(280.0)
        .padding(14.0)
        .on_close(move |s: &mut S| close(s, ControlAct::Usage(false)))
        .build(t, layer)
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
