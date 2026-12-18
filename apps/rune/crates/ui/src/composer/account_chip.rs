//! The composer's account chip (`ClaudeAccountChip`, `CodexAccountChip`,
//! `AntigravityAccountChip`): the Account a chat or Project runs with its usage, and a menu
//! that picks another Account, follows the Project (or the Default) again, or opens Manage
//! accounts. The words come from `model::settings::account_chip`.

use std::rc::Rc;

use model::settings::accounts::UsageTone;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::Spinner;
use crate::overlay::{Placement, Popover};
use crate::type_::sans;

/// One reading on the chip: `5h 42%`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipReading {
    pub short: String,
    pub percent: i64,
    pub tone: UsageTone,
}

/// The status dot (`StatusDot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipDot {
    Ok,
    Warning,
    Critical,
    SignedOut,
}

/// One menu row: the follow row (`id: None`) or an Account.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountRow {
    pub id: Option<String>,
    pub title: String,
    pub detail: String,
    pub checked: bool,
    pub disabled: bool,
}

/// What one chip draws.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountChipView {
    /// `claude`, `codex` or `antigravity`: the chip's key part.
    pub provider: &'static str,
    pub name: String,
    /// The chat runs an Account of its own (the pin).
    pub chat_only: bool,
    pub readings: Vec<ChipReading>,
    pub dot: ChipDot,
    pub aria: String,
    pub switching: bool,
    pub open: bool,
    /// "Account for this chat" / "Account for this project".
    pub heading: String,
    pub rows: Vec<AccountRow>,
    /// Drawn in the phone composer: a 44px target and the 15px phone text floor.
    pub phone: bool,
}

/// A press on the chip or in its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountAct {
    Open(bool),
    /// An Account, or `None` to follow the Project (or the Default) again.
    Choose(Option<String>),
    Manage,
}

pub type OnAccount<S> = Rc<dyn Fn(&mut S, &'static str, AccountAct)>;

fn tone_ink(t: &Tokens, tone: UsageTone) -> rune::Color {
    let c = &t.colors;
    match tone {
        UsageTone::Normal => c.secondary_foreground,
        UsageTone::Warning => c.warning,
        UsageTone::Critical => c.destructive,
    }
}

fn dot(t: &Tokens, d: ChipDot) -> El {
    let c = &t.colors;
    let fill = match d {
        ChipDot::Ok => c.success,
        ChipDot::Warning => c.warning,
        ChipDot::Critical => c.destructive,
        ChipDot::SignedOut => c.muted_foreground.alpha(0.5),
    };
    el().key("dot").w(6.0).h(6.0).radius(3.0).fill(fill).a11y_hidden()
}

/// The chip and its menu.
pub fn account_chip<S: 'static>(t: &'static Tokens, key: &str, view: &AccountChipView, on: &OnAccount<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let base = format!("{key}-account-{}", view.provider);
    let provider = view.provider;
    let lead = if view.switching {
        Spinner::new().size(10.0).decorative().build(c.muted_foreground, false)
    } else {
        dot(t, view.dot)
    };
    let label_font = if view.phone { sans(15.0, 400.0, 24.0) } else { sans(12.0, 400.0, 16.0) };
    let mut chip = row()
        .key(base.clone())
        .role("button")
        .label(view.aria.clone())
        .h(if view.phone { 44.0 } else { 32.0 })
        .my(if view.phone { -6.0 } else { 0.0 })
        .px(6.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(6.0)
        .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
        .disabled(view.switching)
        .child(lead)
        .child(text(view.name.clone()).font(label_font).color(c.muted_foreground).single_line().truncate().max_w(96.0));
    if view.chat_only {
        chip = chip.child(icon(&i::PIN, 11.0).color(c.muted_foreground).a11y_hidden());
    }
    for (n, r) in view.readings.iter().enumerate() {
        if n > 0 {
            chip = chip.child(text("·").font(label_font).color(c.muted_foreground).a11y_hidden());
        }
        chip = chip.child(
            row()
                .key(format!("reading-{n}"))
                .gap(4.0)
                .items_center()
                .child(text(r.short.clone()).font(label_font).color(tone_ink(t, r.tone)).single_line().truncate().max_w(96.0))
                .child(text(format!("{}%", r.percent)).font(label_font.features("'tnum' 1")).color(tone_ink(t, r.tone)).single_line()),
        );
    }
    if !view.switching {
        let toggle = on.clone();
        let open = view.open;
        chip = chip.on_press(move |s: &mut S| toggle(s, provider, AccountAct::Open(!open)));
    }

    let mut list = col().key(format!("{base}-menu")).w_full().role("menu").label(view.heading.clone()).child(
        text(view.heading.clone()).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground).px(8.0).pt(6.0).pb(4.0),
    );
    for r in &view.rows {
        let row_key = format!("{base}-row-{}", r.id.as_deref().unwrap_or("follow"));
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .child(text(r.title.clone()).font(sans(12.0, 400.0, 16.0)).color(c.foreground).single_line().truncate())
            .child(text(r.detail.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate());
        let mark = el().w(16.0).h(16.0).items_center().justify_center();
        let mark = if r.checked { mark.child(icon(&i::CHECK, 14.0).color(c.foreground).a11y_hidden()) } else { mark };
        let mut item = row()
            .key(row_key)
            .role("menuitemradio")
            .label(format!("{}, {}", r.title, r.detail))
            .w_full()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .items_center()
            .radius(6.0)
            .focusable(!r.disabled)
            .disabled(r.disabled)
            .child(words)
            .child(mark);
        if !r.disabled {
            let (pick, id) = (on.clone(), r.id.clone());
            item = item.hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS)).on_press(move |s: &mut S| pick(s, provider, AccountAct::Choose(id.clone())));
        }
        list = list.child(item);
    }
    let manage = on.clone();
    list = list.child(el().h(0.5).mx(4.0).my(4.0).fill(c.border)).child(
        row()
            .key(format!("{base}-manage"))
            .role("menuitem")
            .label("Manage accounts")
            .w_full()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .items_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .focusable(true)
            .child(text("Manage accounts").font(sans(12.0, 400.0, 16.0)).color(c.foreground).grow(1.0))
            .child(icon(&i::EXTERNAL_LINK, 12.0).color(c.muted_foreground).a11y_hidden())
            .on_press(move |s: &mut S| manage(s, provider, AccountAct::Manage)),
    );
    let close = on.clone();
    Popover::new(format!("{base}-popover"), chip)
        .label(view.heading.clone())
        .child(list)
        .open(view.open)
        .placement(Placement::TopStart)
        .width(256.0)
        .padding(4.0)
        .on_close(move |s: &mut S| close(s, provider, AccountAct::Open(false)))
        .build(t, layer)
}
