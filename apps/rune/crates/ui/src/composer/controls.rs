//! The composer's own controls in the row under the card: the shell every chip there shares, the
//! mode chip with its menu (`ModeMenuList`) and the context ring with its card
//! (`ContextUsageDetails`).

use std::rc::Rc;

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Placement, Popover};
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
        "default" => (Risk::Ask, &super::glyphs::SHIELD),
        "plan" => (Risk::Ask, &i::LIST_CHECKS),
        "ask" => (Risk::Ask, &i::MESSAGE_QUESTION),
        "read-only" => (Risk::Ask, &i::EYE),
        "acceptEdits" => (Risk::Act, &i::FILE_EDIT),
        "auto" => (Risk::Act, &i::SPARKLES),
        "agent" => (Risk::Act, &i::BOT),
        "workspace-write" => (Risk::Act, &i::FOLDER_EDIT),
        "bypassPermissions" | "agent-full-access" => (Risk::Danger, &super::glyphs::SHIELD_OFF),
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
        .h(h)
        .my(my)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(crate::base::button::GHOST_PRESS));
    if open { chip.fill(c.foreground.alpha(0.1)) } else { chip }
}

const CHIP_H: f32 = 28.0;

/// The chevron that ends a chip with a menu.
pub(super) fn chevron(ink: rune::Color) -> El {
    icon(&i::CHEVRON_DOWN, 14.0).color(ink).a11y_hidden()
}

fn group_label(risk: Risk, agent: Option<&str>) -> String {
    match risk {
        Risk::Ask => "Ask first".into(),
        Risk::Act => agent.map_or_else(|| "Let the agent act".into(), |a| format!("Let {a} act")),
        Risk::Danger => "Use with care".into(),
        Risk::Other => "Other modes".into(),
    }
}

/// The current mode's glyph and label with its menu (`ModeMenuList`), which groups the modes by
/// risk, each with its glyph, name and description, the picked one tinted. A mode that asks for
/// nothing is a warning pill.
pub fn mode_chip<S: 'static>(t: &'static Tokens, key: &str, view: &ModeView, placement: Placement, on: &OnControl<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let name = view.modes.iter().find(|m| m.id == view.current).map_or("Agent", |m| m.name.as_str());
    let (risk, glyph) = mode_kind(&view.current);
    let words = chip_label(&view.current, name);
    let danger = risk == Risk::Danger;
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
        .child(text(words).font(TEXT_XS).color(ink).single_line())
        .child(chevron(ink))
        .on_press(move |s: &mut S| toggle(s, ControlAct::ModeMenu(!open)));
    if danger {
        chip = chip.radius(6.0).mx(2.0).fill(c.warning.alpha(0.12)).help(name.to_owned());
        if !pointer::coarse() {
            chip = chip.h(24.0);
        }
    }
    let groups = [Risk::Ask, Risk::Act, Risk::Danger, Risk::Other];
    let present: Vec<Risk> = groups.into_iter().filter(|r| view.modes.iter().any(|m| mode_kind(&m.id).0 == *r)).collect();
    let mut list = col().key(format!("{key}-mode-menu")).w_full().role("menu").label("Mode");
    for (n, group) in present.iter().enumerate() {
        if *group == Risk::Danger && n > 0 {
            list = list.child(el().h(0.5).mx(4.0).my(4.0).fill(c.border));
        }
        if present.len() > 1 && *group != Risk::Danger {
            list = list.child(
                text(group_label(*group, view.agent_name.as_deref()))
                    .font(TEXT_XS_MEDIUM)
                    .color(c.muted_foreground)
                    .px(8.0)
                    .pt(6.0)
                    .pb(4.0),
            );
        }
        for mode in view.modes.iter().filter(|m| mode_kind(&m.id).0 == *group) {
            let (_, glyph) = mode_kind(&mode.id);
            let picked = mode.id == view.current;
            let description = match (group, mode.description.as_deref().map(str::trim).filter(|d| !d.is_empty())) {
                (Risk::Danger, None) => Some("Use with care.".to_owned()),
                (Risk::Danger, Some(d)) => {
                    Some(format!("{d}{} Use with care.", if d.ends_with(['.', '!', '?']) { "" } else { "." }))
                }
                (_, d) => d.map(str::to_owned),
            };
            let mut words = col().grow(1.0).min_w(0.0).child(
                text(mode.name.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate(),
            );
            if let Some(d) = description {
                words = words.child(text(d).font(TEXT_XS).color(c.muted_foreground).wrap());
            }
            let (pick, id) = (on.clone(), mode.id.clone());
            let mut item = row()
                .key(format!("{key}-mode-{}", mode.id))
                .role("menuitemradio")
                .label(mode.name.clone())
                .w_full()
                .gap(8.0)
                .px(8.0)
                .py(6.0)
                .items_start()
                .radius(6.0)
                .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
                .focusable(true)
                .child(icon(glyph, 16.0).color(if *group == Risk::Danger { c.warning } else { c.muted_foreground }))
                .child(words)
                .on_press(move |s: &mut S| pick(s, ControlAct::Mode(id.clone())));
            if picked {
                item = item.fill(c.foreground.alpha(0.1));
            }
            list = list.child(item);
        }
    }
    let close = on.clone();
    Popover::new(format!("{key}-mode-popover"), chip)
        .label("Mode")
        .child(list)
        .open(view.open)
        .placement(placement)
        .width(300.0)
        .padding(4.0)
        .on_close(move |s: &mut S| close(s, ControlAct::ModeMenu(false)))
        .build(t, layer)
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
    /// `conversationUsageMetrics`: the conversation's share of the window past the first
    /// (setup) snapshot, as `ContextSummary` shows it.
    pub fn summary(&self) -> super::selector::ContextSummaryView {
        let baseline = self.baseline.min(self.used).min(self.size);
        let conversation_used = (self.used - baseline).max(0.0);
        let conversation_size = (self.size - baseline).max(0.0);
        let percent = if conversation_size > 0.0 { (conversation_used / conversation_size * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        super::selector::ContextSummaryView { conversation_used, conversation_size, percent, total_size: self.size, cost: self.cost.clone() }
    }

    pub fn shown(&self) -> bool {
        if !(self.used.is_finite() && self.size.is_finite() && self.baseline.is_finite()) || self.size <= 0.0 || self.used <= 0.0 {
            return false;
        }
        let baseline = self.baseline.min(self.used).min(self.size);
        let (used, size) = ((self.used - baseline).max(0.0), (self.size - baseline).max(0.0));
        used > 0.0 && size > 0.0 && (used / size * 100.0).round() >= 1.0
    }
}

/// `ContextUsageIndicator`: a 14-point ring (the share used, clockwise from the top) that opens
/// the context card. Near the limit it turns to warning ink and says the percentage.
pub fn context_ring<S: 'static>(t: &'static Tokens, key: &str, usage: &UsageView, on: &OnControl<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let percent = usage.percent();
    let warning = percent.round() >= 80.0;
    let ink = if warning { c.warning } else { c.muted_foreground };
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
    let size = usage.size.max(0.0);
    let used = usage.used.max(0.0).min(size);
    let label = format!("Context {}%, {} of {} tokens{}", percent.round(), token_count(used), token_count(size), if warning { ", nearing the limit" } else { "" });
    let (toggle, open) = (on.clone(), usage.open);
    let button = chip(t, format!("{key}-context"), label, open)
        .px(if warning { 8.0 } else { 6.0 })
        .child(ring)
        .children(warning.then(|| text(format!("{}%", percent.round())).font(tabular(TEXT_XS)).color(ink)))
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
        .child(el().h_full().w_frac(fraction(setup)).radius(3.0).fill(c.foreground.alpha(0.35)))
        .child(el().h_full().w_frac(fraction(conversation)).radius(3.0).fill(if warning { c.warning } else { c.foreground }));
    let line = |dot: rune::Color, name: &str, n: f64| {
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(el().size(6.0, 6.0).radius(3.0).fill(dot))
            .child(text(name.to_owned()).font(TEXT_XS).color(c.muted_foreground).grow(1.0))
            .child(text(token_count(n)).font(tabular(TEXT_XS)).color(c.muted_foreground))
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
                .child(rolling(format!("{key}-context-percent"), format!("{}% used", percent.round()), c.muted_foreground)),
        )
        .child(bar)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(line(c.foreground.alpha(0.35), "Setup", setup))
                .child(line(if warning { c.warning } else { c.foreground }, "Conversation", conversation)),
        )
        ;
    let card = match usage.compact {
        Some(compact) => {
            let pending = compact.phase == model::compact::CompactPhase::Pending;
            let off = pending || compact.blocked;
            let label = if pending { "Compacting…" } else { "Compact" };
            let mut b = row()
                .key(format!("{key}-compact"))
                .role("button")
                .label(label)
                .disabled(off)
                .w_full()
                .h(28.0)
                .center()
                .radius(6.0)
                .border(1.0, c.border.alpha(0.6))
                .focusable(!off)
                .child(text(label).font(TEXT_XS_MEDIUM).color(if off { c.disabled_foreground } else { c.foreground }));
            if !off {
                let press = on.clone();
                b = b.hover(c.muted).on_press(move |s: &mut S| press(s, ControlAct::Compact));
            }
            card.child(b)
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
                .child(text("Reported cost").font(TEXT_XS).color(c.muted_foreground))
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
            if warning { format!("Nearing the limit · {left} left") } else { format!("{left} left") },
            if warning { c.warning } else { c.muted_foreground },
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
        .width(224.0)
        .padding(12.0)
        .on_close(move |s: &mut S| close(s, ControlAct::Usage(false)))
        .build(t, layer)
}
