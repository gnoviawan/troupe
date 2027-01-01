//! The account in the list's heading: a button with the account the chat (or the project) runs
//! and its usage, which opens the accounts in the list's place.

use std::rc::Rc;

use model::settings::accounts::UsageTone;
use rune::{El, Key, KeyEvent, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::list::scroller;
use super::rows::{ROW_PX, Scale, divider, move_focus};
use super::{SelectorAct, SelectorHooks};
use crate::Spinner;
use crate::base::button::GHOST_PRESS;
use crate::base::diff_stat_counts::tabular;
use crate::composer::account_chip::{AccountAct, AccountChipView, AccountRow, ChipDot, dot, main_reading};

/// The key of the button that opens the list.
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
pub fn status(t: &Tokens, view: &AccountChipView) -> El {
    let c = &t.colors;
    if view.switching { Spinner::new().size(14.0).decorative().build(c.muted_foreground, false) } else { dot(t, view.dot) }
}

/// The mark of an account picked for this chat only.
pub fn pin(t: &Tokens) -> El {
    icon(&i::PIN, 12.0).color(t.colors.muted_foreground).a11y_hidden()
}

/// A calm reading is muted; one near its limit takes its tone.
pub fn reading_ink(t: &Tokens, tone: UsageTone) -> rune::Color {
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

/// How wide the button grows before the account's name is cut.
const BUTTON_MAX: f32 = 150.0;

/// The account and the reading nearest its limit, in that reading's tone. The list has the rest.
pub(super) fn account_button<S: 'static>(t: &'static Tokens, key: &str, view: &AccountChipView, disabled: bool, scale: Scale, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let reading = match (view.not_ready, main_reading(&view.readings)) {
        (Some(reason), _) => Some((reason.to_owned(), c.muted_foreground)),
        (None, Some(r)) => Some((format!("{} {}%", r.short, r.percent), reading_ink(t, r.tone))),
        (None, None) => None,
    };
    let reading = reading.map(|(words, ink)| text(words).key("reading").font(tabular(scale.words())).color(ink).single_line());
    // While the account changes the button does nothing but still holds focus: a pick in the list
    // sends focus back to it. Its name says why.
    let inert = disabled || view.switching;
    let mut out = row()
        .key(row_key(key))
        .role("button")
        .label(if view.switching { format!("{}. Changing account", view.aria) } else { view.aria.clone() })
        .help(view.aria.clone())
        .expanded(false)
        .focusable(!disabled)
        .disabled(disabled)
        .h(if scale.touch { 44.0 } else { 24.0 })
        .max_w(BUTTON_MAX)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .child(status(t, view))
        .child(text(view.name.clone()).font(scale.words()).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .children(view.chat_only.then(|| pin(t)))
        .children(reading);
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
pub(super) fn account_list<S: 'static>(t: &'static Tokens, key: &str, view: &AccountChipView, scale: Scale, hooks: &SelectorHooks<S>) -> El {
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
        e.on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| move_focus(&stops, &me, k, tx))
    };
    let header = plain_row(t, if scale.touch { 44.0 } else { 32.0 })
        .key(format!("{key}-account-back"))
        .role("button")
        .label("Back to models")
        .focusable(true)
        .child(row().w(16.0).center().child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground).a11y_hidden()))
        .child(text(view.heading.clone()).font(scale.heading()).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .on_press(act(AccountAct::Open(false)));
    let mut list = scroller(format!("{key}-account-list")).role("menu").label(view.heading.clone()).gap(1.0);
    for r in &view.rows {
        let me = item_key(key, r.id.as_deref());
        let item = option(t, r, scale).key(me.clone());
        list = list.child(if r.disabled { item } else { nav(me, item.on_press(act(AccountAct::Choose(r.id.clone())))) });
    }
    let manage = plain_row(t, scale.row())
        .key(manage_key.clone())
        .role("button")
        .label("Manage accounts")
        .focusable(true)
        .child(text("Manage accounts").font(scale.words()).color(c.foreground).grow(1.0))
        .child(icon(&i::EXTERNAL_LINK, 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(act(AccountAct::Manage));
    let back = act(AccountAct::Open(false));
    col()
        .key(format!("{key}-accounts"))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(header)
        .child(list.thin_bar(t))
        .child(divider(t))
        .child(row().w_full().px(4.0).pb(4.0).child(nav(manage_key, manage)))
        .on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if !matches!(k.key, Key::Escape | Key::Left) {
                return false;
            }
            back(s, tx);
            true
        })
}

fn option(t: &Tokens, r: &AccountRow, scale: Scale) -> El {
    let c = &t.colors;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(r.title.clone()).font(scale.words()).color(c.foreground).single_line().truncate())
        .child(text(r.detail.clone()).font(scale.words()).color(if r.checked { c.foreground } else { c.muted_foreground }).single_line().truncate().help_when_truncated(r.detail.clone()));
    let mut out = plain_row(t, if scale.phone { 56.0 } else { 44.0 })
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
