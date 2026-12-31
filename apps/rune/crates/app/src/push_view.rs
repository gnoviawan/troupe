//! Notifications settings controls for Web Push (web) and notification content privacy
//! (web + native desktop). Native desktop never renders browser `PushManager` controls.
//! While subscribed on web, the checkbox reflects only the host-confirmed privacy value.

use rune::{El, col, row, text};
use theme::Tokens;
use ui::git::checkbox;
use ui::overlay::ConfirmDialog;
use ui::settings::{Tone, switch_row_with, toned_notice};
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM};

use crate::State;
use crate::push::{
    DESCRIPTION_HIDE_CONTENT, LABEL_HIDE_CONTENT, LABEL_TOGGLE, PUSH_MOVE_CONFIRM, PushBusy,
    PushStatus, move_push_confirm_message, other_host_push_message, superseded_push_message,
};

/// Extra rows for `notifications-card` and any status/error notices shown beneath it.
pub(crate) fn controls(s: &State, t: &Tokens) -> (Vec<El>, Vec<El>) {
    let status = s.push_status();
    let mut rows = Vec::new();
    let mut notices = Vec::new();

    if status != PushStatus::Native {
        let description = match status {
            PushStatus::Subscribing => "Turning on push notifications…",
            PushStatus::On => "This device receives push notifications from the host.",
            PushStatus::Unsubscribing => "Turning off push notifications…",
            _ => "Receive alerts when an agent finishes or needs you, even when Troupe is in the background or your phone is locked.",
        };
        rows.push(switch_row_with(
            t,
            "push-notifications",
            LABEL_TOGGLE,
            description,
            status.is_on(),
            !status.can_toggle(),
            |e| e.on_press(|s: &mut State| s.push_toggle()),
        ));

        if let Some(reason) = status.disabled_reason(s.push.approval) {
            let tone = match status {
                PushStatus::PolicyOff | PushStatus::NotApproved | PushStatus::Denied => {
                    Tone::Warning
                }
                _ => Tone::Info,
            };
            notices.push(toned_notice(t, "push-status-notice", tone, reason));
        } else if status == PushStatus::Off {
            if let Some(by) = s.push.superseded_by.as_ref() {
                notices.push(toned_notice(
                    t,
                    "push-superseded-notice",
                    Tone::Info,
                    &superseded_push_message(&by.host_name),
                ));
            } else if let Some(other) = s.push.active_other_host.as_ref() {
                notices.push(toned_notice(
                    t,
                    "push-other-host-notice",
                    Tone::Info,
                    &other_host_push_message(&other.host_name),
                ));
            }
        }
        if let Some(error) = s.push.error.as_deref()
            && status.disabled_reason(s.push.approval).is_none()
        {
            notices.push(toned_notice(t, "push-error-notice", Tone::Danger, error));
        }
    } else if let Some(error) = s.push.error.as_deref() {
        notices.push(toned_notice(t, "push-error-notice", Tone::Danger, error));
    }

    let hide_disabled = matches!(
        status,
        PushStatus::PolicyOff
            | PushStatus::NotApproved
            | PushStatus::Insecure
            | PushStatus::IosNotInstalled
            | PushStatus::Unsupported
            | PushStatus::Subscribing
            | PushStatus::Unsubscribing
    ) || (status == PushStatus::Denied && s.push.subscription_id.is_some());

    let displayed_checked = s.push.displayed_hide_content();
    let next_hide_content = if s.push.env.is_web
        && s.push.subscription_id.is_some()
        && s.push.confirmed_hide_content.is_none()
    {
        // Unconfirmed by the host (reload before confirmation, or an ambiguous/failed host
        // write): selecting retries the current desired value, never its inverse.
        s.push.hide_content
    } else {
        !displayed_checked
    };
    let hide_description = if s.push.env.is_web && s.push.subscription_id.is_some() {
        if s.push.subscribe_in_flight.is_some() || s.push.hide_content_sync_needed {
            "Updating notification privacy on the host…"
        } else if s.push.confirmed_hide_content.is_none() {
            "Notification privacy is not yet confirmed by the host. Select to retry."
        } else {
            DESCRIPTION_HIDE_CONTENT
        }
    } else {
        DESCRIPTION_HIDE_CONTENT
    };
    rows.push(hide_content_row(
        t,
        displayed_checked,
        next_hide_content,
        hide_description,
        hide_disabled,
    ));

    (rows, notices)
}

fn hide_content_row(
    t: &Tokens,
    checked: bool,
    next_value: bool,
    description: &str,
    disabled: bool,
) -> El {
    let c = &t.colors;
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(LABEL_HIDE_CONTENT).font(TEXT_XS_MEDIUM).color(c.foreground))
        .child(
            text(description)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap(),
        );
    let mut r = row()
        .key("push-hide-content")
        .role("checkbox")
        .label(LABEL_HIDE_CONTENT)
        .checked(checked)
        .disabled(disabled)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(checkbox(t, checked, disabled).a11y_hidden())
        .child(words);
    if disabled {
        r = r.opacity(0.6);
    } else {
        r = r
            .focusable(true)
            .hover(c.foreground.alpha(0.03))
            .press(c.foreground.alpha(0.06))
            .on_press(move |s: &mut State| s.push_set_hide_content(next_value));
    }
    r
}

/// Confirmation dialog when another host with a different VAPID key owns this browser's
/// single PushManager subscription (Standing Order 34; mirrors React `push-notifications-card.tsx`).
pub(crate) fn move_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(confirm) = s.push.pending_move_confirm.as_ref() else {
        return;
    };
    ConfirmDialog::new(
        PUSH_MOVE_CONFIRM,
        "Move push notifications here?",
        move_push_confirm_message(&confirm.other_host.host_name),
    )
    .confirm_label("Move push here")
    .cancel_label("Cancel")
    .loading(s.push.busy != PushBusy::Idle)
    .loading_label("Moving…")
    .open(s.overlays.is_open(PUSH_MOVE_CONFIRM))
    .on_cancel(|s: &mut State| s.push_cancel_move())
    .on_confirm(|s: &mut State| s.push_confirm_move())
    .build(t, layer);
}
