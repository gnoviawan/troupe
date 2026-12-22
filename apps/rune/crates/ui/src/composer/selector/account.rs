//! The account at the foot of the panel: a row with the account the chat (or the project) runs
//! and its usage, which opens the list that picks another one in the panel's place.

use std::rc::Rc;

use model::settings::accounts::UsageTone;
use rune::{El, Key, KeyEvent, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::rows::{ROW_PX, divider};
use super::{SelectorAct, SelectorHooks};
use crate::Spinner;
use crate::base::button::GHOST_PRESS;
use crate::composer::account_chip::{AccountAct, AccountChipView, AccountRow, ChipDot, dot};
use crate::type_::{LABEL_SECTION, TEXT_XS};

/// The key of the row that opens the list.
pub(super) fn row_key(key: &str) -> String {
    format!("{key}-account")
}

fn item_key(key: &str, id: Option<&str>) -> String {
    format!("{key}-account-row-{}", id.unwrap_or("follow"))
}

/// The dot of an account that needs a look, for the model chip; none while all is well.
pub(super) fn chip_dot(t: &Tokens, view: &AccountChipView) -> Option<El> {
    (view.dot != ChipDot::Ok).then(|| dot(t, view.dot).key("account-dot"))
}

/// The account's status: its dot, or a spinner while it changes.
pub(super) fn status(t: &Tokens, view: &AccountChipView) -> El {
    let c = &t.colors;
    if view.switching { Spinner::new().size(14.0).decorative().build(c.muted_foreground, false) } else { dot(t, view.dot) }
}

/// The mark of an account picked for this chat only.
pub(super) fn pin(t: &Tokens) -> El {
    icon(&i::PIN, 12.0).color(t.colors.muted_foreground).a11y_hidden()
}

/// A calm reading is muted; one near its limit takes its tone.
pub(super) fn reading_ink(t: &Tokens, tone: UsageTone) -> rune::Color {
    match tone {
        UsageTone::Normal => t.colors.muted_foreground,
        UsageTone::Warning => t.colors.warning,
        UsageTone::Critical => t.colors.destructive,
    }
}

fn plain_row(t: &Tokens, h: f32) -> El {
    let c = &t.colors;
    row()
        .w_full()
        .min_h(h)
        .px(ROW_PX)
        .gap(ROW_PX)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
}

/// The account and its usage: `5h 86% · Wk 81%`, each reading in its own tone.
pub(super) fn account_row<S: 'static>(t: &'static Tokens, key: &str, view: &AccountChipView, disabled: bool, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let mut name = row().gap(6.0).items_center().min_w(0.0).child(text(view.name.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate().min_w(0.0));
    if view.chat_only {
        name = name.child(pin(t));
    }
    let mut usage = row().min_w(0.0);
    if let Some(reason) = view.not_ready {
        usage = usage.child(text(reason).font(TEXT_XS).color(c.muted_foreground).single_line());
    } else {
        for (n, r) in view.readings.iter().enumerate() {
            let ink = reading_ink(t, r.tone);
            let sep = if n > 0 { " · " } else { "" };
            usage = usage.child(
                text(format!("{sep}{} {}%", r.short, r.percent)).key(format!("reading-{n}")).font(TEXT_XS.features("'tnum' 1")).color(ink).single_line(),
            );
        }
    }
    // While the account changes the row does nothing but still holds focus: a pick in the list
    // sends focus back to it. Its name says why.
    let inert = disabled || view.switching;
    let mut out = plain_row(t, 44.0)
        .key(row_key(key))
        .role("button")
        .label(if view.switching { format!("{}. Changing account", view.aria) } else { view.aria.clone() })
        .expanded(false)
        .focusable(!disabled)
        .disabled(disabled)
        .child(row().w(16.0).center().child(status(t, view)))
        .child(col().grow(1.0).min_w(0.0).child(name).child(usage))
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
    if inert {
        out = out.hover(c.foreground.alpha(0.0)).press(c.foreground.alpha(0.0));
    } else {
        let first = view.rows.iter().find(|r| r.checked && !r.disabled).or_else(|| view.rows.iter().find(|r| !r.disabled));
        let first = first.map_or_else(|| format!("{key}-account-manage"), |r| item_key(key, r.id.as_deref()));
        let (on, provider) = (hooks.act.clone(), view.provider);
        let open = move |s: &mut S, ring: bool, tx: &mut Tx| {
            on(s, SelectorAct::Account { provider, act: AccountAct::Open(true) }, tx);
            tx.focus(first.clone(), ring);
        };
        let by_key = open.clone();
        out = out.on_press(move |s: &mut S, tx: &mut Tx| open(s, false, tx)).on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if k.key != Key::Right {
                return false;
            }
            by_key(s, true, tx);
            true
        });
    }
    out
}

/// The accounts to pick from: the project's (or the default) first, a signed-out one off, and
/// Manage accounts last. Escape, Left and the header go back to the models.
pub(super) fn account_list<S: 'static>(t: &'static Tokens, key: &str, view: &AccountChipView, touch: bool, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let provider = view.provider;
    let act = |a: AccountAct| {
        let (on, back_to) = (hooks.act.clone(), row_key(key));
        move |s: &mut S, tx: &mut Tx| {
            on(s, SelectorAct::Account { provider, act: a.clone() }, tx);
            if a != AccountAct::Manage {
                tx.focus(back_to.clone(), false);
            }
        }
    };
    let manage_key = format!("{key}-account-manage");
    let mut stops: Vec<String> = view.rows.iter().filter(|r| !r.disabled).map(|r| item_key(key, r.id.as_deref())).collect();
    stops.push(manage_key.clone());
    let stops: Rc<[String]> = stops.into();
    let nav = |me: String, e: El| -> El {
        let stops = stops.clone();
        e.on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| {
            let Some(at) = stops.iter().position(|s| *s == me) else { return false };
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
    let line = if touch { 44.0 } else { 28.0 };
    let header = plain_row(t, line)
        .key(format!("{key}-account-back"))
        .role("button")
        .label("Back to models")
        .focusable(true)
        .child(row().w(16.0).center().child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground).a11y_hidden()))
        .child(text(view.heading.clone()).font(LABEL_SECTION).color(c.muted_foreground).single_line().truncate().min_w(0.0))
        .on_press(act(AccountAct::Open(false)));
    let mut list = col()
        .key(format!("{key}-account-list"))
        .role("menu")
        .label(view.heading.clone())
        .w_full()
        .max_h(288.0)
        .min_h(0.0)
        .shrink()
        .gap(1.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    for r in &view.rows {
        let me = item_key(key, r.id.as_deref());
        let item = option(t, r).key(me.clone());
        list = list.child(if r.disabled { item } else { nav(me, item.on_press(act(AccountAct::Choose(r.id.clone())))) });
    }
    let manage = plain_row(t, line)
        .key(manage_key.clone())
        .role("button")
        .label("Manage accounts")
        .focusable(true)
        .child(text("Manage accounts").font(TEXT_XS).color(c.foreground).grow(1.0))
        .child(icon(&i::EXTERNAL_LINK, 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(act(AccountAct::Manage));
    let back = act(AccountAct::Open(false));
    col()
        .key(format!("{key}-accounts"))
        .w_full()
        .min_h(0.0)
        .shrink()
        .child(header)
        .child(list)
        .child(divider(t))
        .child(nav(manage_key, manage))
        .on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if !matches!(k.key, Key::Escape | Key::Left) {
                return false;
            }
            back(s, tx);
            true
        })
}

fn option(t: &Tokens, r: &AccountRow) -> El {
    let c = &t.colors;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(r.title.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate())
        .child(text(r.detail.clone()).font(TEXT_XS).color(if r.checked { c.foreground } else { c.muted_foreground }).single_line().truncate().help_when_truncated(r.detail.clone()));
    let mut out = plain_row(t, 44.0)
        .role("menuitemradio")
        .label(format!("{}, {}", r.title, r.detail))
        .checked(r.checked)
        .focusable(!r.disabled)
        .disabled(r.disabled)
        .child(words);
    if r.checked {
        out = out.fill(c.foreground.alpha(0.10));
    }
    if r.disabled {
        out = out.opacity(0.5).hover(c.foreground.alpha(0.0));
    }
    out
}
