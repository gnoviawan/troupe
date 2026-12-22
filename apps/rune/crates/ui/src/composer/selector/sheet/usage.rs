//! The foot of the sheet: the account's use, which opens the list that picks another account, and
//! the chat's context window. The account is the desktop panel's ([`AccountChipView`]), with the
//! same acts.

use model::compact::CompactPhase;
use model::settings::accounts::UsageTone;
use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::rows::{Accessory, Row, group, title_text, value_text};
use super::{KEY, SheetAct, SheetHooks, SheetRoute, SheetSpec, send};
use crate::base::diff_stat_counts::tabular;
use crate::composer::account_chip::{AccountAct, AccountChipView, main_reading};
use crate::composer::selector::SelectorAct;
use crate::composer::selector::account::{pin, reading_ink, status};
use crate::type_::TEXT_TOUCH;
use crate::{Button, ButtonSize, ButtonVariant};

/// The chat's context window in the usage card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextUse {
    /// `displayedUsagePercent`, rounded.
    pub percent: u32,
    /// The Compact button, when the agent lists `/compact`.
    pub compact: Option<CompactView>,
}

/// The Context row's Compact button (`CompactControl` and `useCompactRequest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactView {
    pub phase: CompactPhase,
    /// A turn runs, or the chat is not connected.
    pub blocked: bool,
}

/// `UsageCard`: the account's use and the context window.
pub(super) fn usage_card<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> Option<El> {
    let c = &t.colors;
    let mut rows: Vec<El> = spec.selector.account.iter().map(|a| account_row(t, a, spec.selector.disabled, hooks)).collect();
    if let Some(ContextUse { percent, compact }) = spec.context {
        let tone = model::settings::accounts::usage_tone(f64::from(percent));
        let fill = match tone {
            UsageTone::Normal => c.foreground.alpha(0.7),
            UsageTone::Warning => c.warning,
            UsageTone::Critical => c.destructive,
        };
        let bar = row()
            .a11y_hidden()
            .mt(6.0)
            .w(128.0)
            .h(6.0)
            .radius(3.0)
            .fill(c.foreground.alpha(0.1))
            .clip_rounded(3.0)
            .child(el().h(6.0).w(128.0 * percent.min(100) as f32 / 100.0).radius(3.0).fill(fill));
        let mut title = col().min_w(0.0).child(title_text(t, "Context")).child(bar);
        let failed = compact.is_some_and(|k| k.phase == CompactPhase::Failed);
        if failed {
            title = title.child(text("Compact didn't finish").key(format!("{KEY}-compact-failed")).font(TEXT_TOUCH).color(c.destructive).mt(4.0));
        }
        let mut r = Row::new(t, format!("{KEY}-usage-context"), format!("Context, {percent}%"));
        r.title = title;
        r.value = Some(value_text(format!("{percent}%"), c.muted_foreground));
        let aside = compact.map(|k| compact_button(t, k, hooks));
        rows.push(r.build::<S>(t, None::<fn(&mut S, &mut Tx)>, aside));
    }
    (!rows.is_empty()).then(|| group(t, None, rows))
}

/// The account the chat (or the project) runs, with the reading nearest its limit.
fn account_row<S: 'static>(t: &'static Tokens, view: &AccountChipView, disabled: bool, hooks: &SheetHooks<S>) -> El {
    let main = main_reading(&view.readings);
    let title = if main.is_some() { "Usage" } else { "Account" };
    let mut r = Row::new(t, format!("{KEY}-account"), title);
    r.title = row().gap(6.0).items_center().min_w(0.0).child(r.title).children(view.chat_only.then(|| pin(t)));
    r.icon = Some(row().w(6.0).center().child(status(t, view)));
    let limit = main.map(|m| format!("{} limit", m.label));
    let others = view.readings.iter().filter(|r| Some(*r) != main).map(|r| format!("{} {}%", r.label, r.percent));
    let words: Vec<String> = view.not_ready.map(str::to_owned).into_iter().chain(limit).chain(others).chain([view.name.clone()]).collect();
    r.subtitle = Some(words.join(" · "));
    r.label = match view.not_ready {
        Some(reason) => format!("{title}, {reason}. {}", view.aria),
        None => format!("{title}. {}", view.aria),
    };
    r.value = main.map(|m| value_text(format!("{}%", m.percent), reading_ink(t, m.tone)).font(tabular(TEXT_TOUCH)));
    r.accessory = Accessory::Chevron;
    r.disabled = disabled || view.switching;
    r.build(t, Some(send(hooks, SheetAct::Push(SheetRoute::Accounts))), None)
}

/// The accounts to pick from, the project's (or the default) first, and Manage accounts in a
/// card of its own.
pub(super) fn accounts_view<S: 'static>(t: &'static Tokens, view: &AccountChipView, hooks: &SheetHooks<S>) -> Vec<El> {
    let act = |act: AccountAct| Some(send(hooks, SheetAct::Selector(SelectorAct::Account { provider: view.provider, act })));
    let rows = view
        .rows
        .iter()
        .map(|account| {
            let mut r = Row::new(t, format!("{KEY}-account-{}", account.id.as_deref().unwrap_or("follow")), account.title.clone());
            r.label = format!("{}, {}", account.title, account.detail);
            r.subtitle = Some(account.detail.clone());
            r.accessory = Accessory::Check(account.checked);
            r.disabled = account.disabled;
            r.build(t, act(AccountAct::Choose(account.id.clone())), None).role("radio")
        })
        .collect();
    let mut manage = Row::new(t, format!("{KEY}-manage-accounts"), "Manage accounts");
    manage.value = Some(icon(&i::EXTERNAL_LINK, 18.0).color(t.colors.muted_foreground).a11y_hidden());
    vec![
        col().role("radiogroup").label(view.heading.clone()).w_full().child(group(t, None, rows)),
        group(t, None, vec![manage.build(t, act(AccountAct::Manage), None)]),
    ]
}

/// The Context row's Compact button: "Compacting…" while the request is pending; off while a
/// turn runs or the chat is not connected.
fn compact_button<S: 'static>(t: &'static Tokens, compact: CompactView, hooks: &SheetHooks<S>) -> El {
    let pending = compact.phase == CompactPhase::Pending;
    let off = pending || compact.blocked;
    let label = if pending { "Compacting…" } else { "Compact" };
    // `Button` secondary at the touch size: the 44 px phone floor with its own press.
    let mut b = Button::new(label)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Touch)
        .disabled(off)
        .build(t)
        .key(format!("{KEY}-compact"))
        .my(8.0)
        .mr(12.0);
    if !off {
        b = b.on_press(send(hooks, SheetAct::Compact));
    }
    b
}
