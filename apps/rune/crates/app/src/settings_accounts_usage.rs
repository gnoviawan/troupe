//! The Antigravity "Check usage" row (`AntigravityUsageCheck`).

use model::settings::accounts::{self as rules, Provider, Readiness};
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::settings::{card, setting};
use ui::type_::{TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_RELAXED};
use ui::{Button, ButtonSize, ButtonVariant};

use super::{account_row, glyph, provider_data};
use crate::State;

pub(crate) fn account_name(snapshot: Option<&Value>, id: &str) -> String {
    snapshot
        .and_then(|s| s["accounts"].as_array())
        .and_then(|rows| rows.iter().find(|a| a["id"].as_str() == Some(id)))
        .and_then(|a| a["name"].as_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("this account")
        .to_owned()
}

/// `formatAntigravityChecked`: today's clock time, or the short date and the time.
/// Uses the same local clock as the phone Recents, so the web build does not need `chrono`.
fn format_antigravity_checked(checked_at_ms: f64, now_ms: f64) -> String {
    let time = crate::ids::clock_time(checked_at_ms);
    if time.is_empty() {
        return "Checked".into();
    }
    if crate::ids::day_start(checked_at_ms) == crate::ids::day_start(now_ms) {
        format!("Checked {time}")
    } else {
        format!(
            "Checked {}, {time}",
            crate::ids::short_date(checked_at_ms, now_ms)
        )
    }
}

/// `AntigravityUsageCheck`: the per-account button, the reading line, and "Checked HH:MM".
pub(crate) fn usage_check(
    t: &'static Tokens,
    id: &str,
    name: &str,
    usage: Option<&Value>,
    readiness: Readiness,
    checking: bool,
    now_ms: f64,
) -> Option<El> {
    let c = &t.colors;
    let can_check = readiness != Readiness::SignedOut;
    let checked = usage.filter(|u| u["status"].as_str() != Some("not_checked"));
    if !can_check && checked.is_none() {
        return None;
    }
    let mut body = col()
        .key(format!("usage-check-{id}"))
        .w_full()
        .gap(6.0)
        .pl(38.0)
        .items_stretch();
    if let Some(message) = checked
        .and_then(|u| u["message"].as_str())
        .filter(|m| !m.is_empty())
    {
        body = body.child(
            text(message)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap()
                .key("usage-message"),
        );
    }
    let mut line = row().key("usage-line").gap(8.0).items_center().flex_wrap();
    if can_check {
        let account = id.to_owned();
        line = line.child(
            Button::new("Check usage")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .disabled(checking)
                .build(t)
                .key(format!("check-usage-{id}"))
                .label(format!("Check usage of {name}"))
                .on_press(move |s: &mut State| s.accounts_check_usage(account.clone())),
        );
    }
    if checking {
        line = line.child(
            row()
                .key("usage-reading")
                .gap(6.0)
                .items_center()
                .child(
                    ui::Spinner::new()
                        .size(11.0)
                        .decorative()
                        .build(c.muted_foreground, false),
                )
                .child(
                    text("Reading usage…")
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                ),
        );
    } else if let Some(at) = checked.and_then(|u| u["checkedAt"].as_f64()) {
        line = line.child(
            text(format_antigravity_checked(at, now_ms))
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .key("usage-checked"),
        );
    }
    Some(body.child(line))
}

/// The automatic switching card, or the second-account hint (`AccountGroupFooter`).
fn footer(t: &'static Tokens, p: Provider, count: usize, auto: bool, saving: bool) -> El {
    let c = &t.colors;
    if count >= 2 {
        let switch = ui::base::Switch::new(auto)
            .label("Switch accounts automatically")
            .disabled(saving)
            .build(t)
            .key("auto-switch")
            .on_press(move |s: &mut State| s.accounts_auto_switch(p, !auto));
        let words = format!(
            "When a chat reaches its account's limit, move it to another signed-in account. Off by default, because {}'s terms may not allow it.",
            p.company()
        );
        return card(
            t,
            &format!("{}-auto-switch-card", p.id()),
            vec![setting(
                t,
                &format!("{}-auto-switch", p.id()),
                "Switch accounts automatically",
                &words,
                Some(switch),
            )],
        );
    }
    row()
        .key(format!("{}-second-account-hint", p.id()))
        .pt(12.0)
        .gap(8.0)
        .items_start()
        .child(
            rune::icon(glyph("KeyRound"), 12.0)
                .color(c.muted_foreground)
                .mt(2.0)
                .a11y_hidden(),
        )
        .child(
            text("Add a second account to keep work and personal apart.")
                .font(TEXT_XS_RELAXED)
                .color(c.muted_foreground)
                .wrap(),
        )
}

/// `ProviderGroupHeader` and the group under it.
fn provider_group(s: &State, t: &'static Tokens, p: Provider, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let g = s.account_group(p);
    let failed = !g.loading && (g.error.is_some() || g.snapshot.is_none());
    let accounts: Vec<Value> = g
        .snapshot
        .as_ref()
        .and_then(|snap| snap["accounts"].as_array().cloned())
        .unwrap_or_default();
    let logo = row()
        .size(20.0, 20.0)
        .center()
        .radius(6.0)
        .fill(c.foreground.alpha(0.06))
        .a11y_hidden()
        .child(crate::agent_icons::view(s, t, &provider_data(p), 14.0));
    let mut identity = row()
        .key("head")
        .min_h(28.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(logo)
        .child(
            text(p.heading())
                .font(TEXT_SM_MEDIUM)
                .color(c.foreground)
                .role("heading"),
        );
    if g.snapshot.is_some() && !failed {
        identity = identity.child(
            text(rules::count_text(accounts.len()))
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .key("count"),
        );
    }
    // The host reads these two itself. An Antigravity account is read when asked, by its row.
    let host_reads = p != Provider::Antigravity;
    let checked = if host_reads && !failed {
        rules::oldest_check(g.usage.values())
    } else {
        None
    };
    let status_words = if g.refreshing {
        Some("Updating…".to_owned())
    } else if host_reads && g.usage_failures > 0 {
        Some("Usage could not be updated".to_owned())
    } else {
        checked.map(|at| rules::format_checked(at, crate::editor_host::epoch_ms()))
    };
    let mut status = row().key("status").gap(6.0).items_center();
    let mut has_status = false;
    if let Some(words) = status_words {
        has_status = true;
        status = status.child(
            text(words)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .key("checked"),
        );
    }
    if host_reads && !failed {
        has_status = true;
        status = status.child(
            ui::quiet_icon_button(
                t,
                glyph("RefreshCw"),
                format!("Refresh {} usage", p.heading()),
                24.0,
                13.0,
            )
            .key("refresh")
            .disabled(g.refreshing)
            .on_press(move |s: &mut State| s.accounts_usage(p, true)),
        );
    }
    let add = (!failed).then(|| {
        Button::new("Add account")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Xs)
            .icon(glyph("Plus"))
            .build(t)
            .key("add-account")
            .on_press(move |s: &mut State| s.accounts_open_add(p))
    });
    let body = if g.loading {
        text(format!("Loading {} accounts…", p.name()))
            .font(TEXT_XS)
            .color(c.muted_foreground)
            .key("loading")
    } else if failed {
        let why = g
            .error
            .as_ref()
            .map(|e| format!("{e}. "))
            .unwrap_or_default();
        let words = col()
            .key("words")
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(format!(
                    "{} accounts are not available right now",
                    p.name()
                ))
                .font(TEXT_XS_MEDIUM)
                .color(c.foreground),
            )
            .child(
                text(format!(
                    "{why}Chats keep using the account they started with."
                ))
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap(),
            );
        let retry = Button::new("Try again")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Xs)
            .icon(glyph("RotateCcw"))
            .build(t)
            .key("retry")
            .on_press(move |s: &mut State| s.accounts_reload(p));
        row()
            .key("failed")
            .w_full()
            .py(16.0)
            .gap(12.0)
            .items_center()
            .child(
                rune::icon(glyph("WifiOff"), 16.0)
                    .color(c.muted_foreground)
                    .a11y_hidden(),
            )
            .child(words)
            .child(retry)
    } else {
        let rows = accounts.iter().fold(
            col()
                .key("rows")
                .w_full()
                .px(16.0)
                .radius(8.0)
                .fill(c.card)
                .border(1.0, c.border)
                .items_stretch(),
            |rows, a| rows.child(account_row(s, t, p, a, layer)),
        );
        let auto = g
            .snapshot
            .as_ref()
            .and_then(|snap| snap["autoSwitch"].as_bool())
            .unwrap_or(false);
        col()
            .key("cards")
            .w_full()
            .gap(12.0)
            .items_stretch()
            .child(rows)
            .child(footer(t, p, accounts.len(), auto, g.saving_auto))
    };
    // Wide settings: the name, the usage time and Add account stack in the 240 px
    // column. The account card sits beside that column, as React's split group.
    if ui::settings::split() {
        let mut left = col()
            .key("identity")
            .w(240.0)
            .pt(4.0)
            .gap(6.0)
            .items_start()
            .child(identity);
        if has_status {
            left = left.child(status);
        }
        if let Some(add) = add {
            left = left.child(row().key("add").pt(6.0).child(add));
        }
        return ui::settings::split_row(
            t,
            &format!("{}-accounts", p.id()),
            p.heading(),
            left,
            body.grow(1.0).min_w(0.0),
        );
    }
    let mut head = identity.child(rune::el().key("spacer").grow(1.0));
    if has_status {
        head = head.child(status);
    }
    if let Some(add) = add {
        head = head.child(add);
    }
    col()
        .key(format!("{}-accounts", p.id()))
        .role("group")
        .label(p.heading())
        .w_full()
        .gap(12.0)
        .items_stretch()
        .child(head)
        .child(body)
}

/// The page.
pub fn page(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let mut out: Vec<El> = Provider::ALL
        .iter()
        .map(|p| provider_group(s, t, *p, layer))
        .collect();
    out.push(crate::settings_token_usage::section(s, t));
    out.push(
        row()
            .key("per-project-note")
            .mt(24.0)
            .gap(6.0)
            .items_center()
            .child(
                rune::icon(glyph("Info"), 12.0)
                    .color(c.muted_foreground)
                    .a11y_hidden(),
            )
            .child(
                text("Choose an account per project in Project settings → Accounts.")
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            ),
    );
    crate::settings_accounts_dialogs::dialogs(s, t, layer);
    out
}
