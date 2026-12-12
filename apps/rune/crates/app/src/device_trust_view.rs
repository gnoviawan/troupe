//! Views for device trust: pairing QR/code panel, Paired devices settings section
//! with approval/rejection/revocation, revoke confirmation dialog, and the
//! full-screen Waiting for approval / Rejected gates.
//!
//! Follows the Troupe design system: semantic tokens only, no coloured left bars,
//! neutral selection and badges, and 1:1 copy parity with the React client.

use ui::overlay::FieldMenu as _;
use model::device_trust::{
    DeviceDisplayState, DeviceTrustErrorKind, PairingStatus, RemotePolicy, access_change_blocked,
    copy, device_display_state, format_change_access_action, format_device_access,
    format_device_last_seen_with, format_device_state, format_pairing_countdown,
    is_compat_device, self_view_only_confirm_message,
};
use rune::{El, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::settings::{
    StatusTone, Tone, card, described, empty_state, segmented, status_word, toned_notice,
    toned_notice_with,
};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::device_trust::REVOKE_CONFIRM;
use crate::device_trust_access::ACCESS_CONFIRM;

const QR_SIDE: f32 = 160.0;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn status_tone(state: DeviceDisplayState) -> StatusTone {
    match state {
        DeviceDisplayState::Pending => StatusTone::Warning,
        DeviceDisplayState::Approved => StatusTone::Success,
        DeviceDisplayState::Revoked => StatusTone::Danger,
        DeviceDisplayState::Rejected => StatusTone::Muted,
    }
}

/// Notice rendered instead of pairing when the browser lacks a secure context
/// (plain HTTP LAN pages cannot use WebCrypto non-extractable keys).
pub(crate) fn secure_context_notice(t: &Tokens) -> El {
    let c = &t.colors;
    row()
        .key("device-trust-secure-context")
        .role("status")
        .w_full()
        .gap(10.0)
        .px(12.0)
        .py(10.0)
        .radius(8.0)
        .fill(c.muted.alpha(0.5))
        .border(1.0, c.border)
        .items_start()
        .child(icon(glyph("Lock"), 16.0).color(c.muted_foreground).mt(2.0).a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(copy::SECURE_CONTEXT_TITLE)
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.foreground)
                        .wrap(),
                )
                .child(
                    text(copy::SECURE_CONTEXT_DESCRIPTION)
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
}

/// Pairing QR/code panel powered by `pairing.create`.
pub(crate) fn pairing_panel(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    if s.device_trust_secure_context_required() {
        return secure_context_notice(t);
    }

    let policy = s.device_trust_policy();
    let pairing = &s.device_trust.pairing;
    if policy == RemotePolicy::Unresolved {
        return row()
            .key("device-trust-pairing-unresolved")
            .w_full()
            .py(24.0)
            .gap(8.0)
            .center()
            .child(Spinner::new().size(14.0).build(c.muted_foreground, false))
            .child(
                text(copy::CHECKING_REMOTE_POLICY)
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            );
    }
    if policy == RemotePolicy::Off || pairing.status == PairingStatus::PolicyOff {
        return col()
            .key("device-trust-pairing-policy-off")
            .w_full()
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .px(12.0)
                    .py(10.0)
                    .radius(6.0)
                    .fill(c.muted.alpha(0.5))
                    .border(1.0, c.border)
                    .items_start()
                    .child(icon(glyph("AlertCircle"), 16.0).color(c.muted_foreground).mt(2.0).a11y_hidden())
                    .child(
                        text(copy::ADMIN_OFF)
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
            )
            .child(
                Button::new("Copy link")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .icon(glyph("Copy"))
                    .disabled(true)
                    .build(t)
                    .key("device-trust-pairing-copy")
                    .label("Copy server link")
                    .w_full()
                    .h(if phone { 44.0 } else { 32.0 }),
            );
    }

    let can_full = s.device_trust_can_full_control();
    let effective = pairing.resolve_access(can_full, policy);
    let chosen = if effective == DeviceAccess::FullControl { 1 } else { 0 };
    let selector_disabled = pairing.error_kind == Some(DeviceTrustErrorKind::NotAllowed);
    let access_row = row()
        .key("device-trust-access-row")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(text("Access").font(sans(12.0, 500.0, 16.0)).color(c.foreground))
        .child(segmented(
            t,
            "device-trust-access",
            "Device access",
            &[
                (copy::VIEW_ONLY_LABEL, None),
                (copy::FULL_CONTROL_LABEL, None),
            ],
            chosen,
            false,
            move |idx, item| {
                let item_disabled = selector_disabled || (idx == 1 && !can_full);
                let item = item.key(if idx == 0 {
                    "device-trust-access-view-only"
                } else {
                    "device-trust-access-full-control"
                });
                if item_disabled {
                    item.disabled(true).opacity(0.45)
                } else {
                    let target = if idx == 1 {
                        DeviceAccess::FullControl
                    } else {
                        DeviceAccess::ViewOnly
                    };
                    item.on_press(move |s: &mut State| s.set_device_pairing_access(target))
                }
            },
        ));

    if pairing.status == PairingStatus::Error {
        let can_retry = matches!(
            pairing.error_kind,
            Some(DeviceTrustErrorKind::Network | DeviceTrustErrorKind::Unavailable)
        );
        let msg = pairing
            .error_message
            .unwrap_or(copy::PAIRING_NETWORK_ERROR);
        let mut box_el = col()
            .key("device-trust-pairing-error")
            .w_full()
            .gap(10.0)
            .child(access_row)
            .child(toned_notice(t, "device-trust-pairing-alert", Tone::Danger, msg));
        if can_retry {
            box_el = box_el.child(
                Button::new("Try again")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("device-trust-pairing-retry")
                    .self_start()
                    .on_press(|s: &mut State| s.start_device_pairing()),
            );
        }
        return box_el;
    }

    if pairing.status != PairingStatus::Ready
        || pairing.url.is_none()
        || pairing.url_access != Some(pairing.effective_access)
    {
        return col()
            .key("device-trust-pairing-loading")
            .w_full()
            .gap(10.0)
            .child(access_row)
            .child(
                row()
                    .w_full()
                    .py(24.0)
                    .gap(8.0)
                    .center()
                    .child(Spinner::new().size(14.0).build(c.muted_foreground, false))
                    .child(
                        text("Creating pairing code")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            );
    }

    let mut panel = col()
        .key("device-trust-pairing-panel")
        .w_full()
        .gap(10.0)
        .child(access_row);

    if let Some(qr) = &s.device_trust.qr {
        panel = panel.child(
            row().w_full().justify_center().child(
                row()
                    .padding(8.0)
                    .radius(8.0)
                    .fill(rune::Color::WHITE)
                    .child(
                        el()
                            .key("device-trust-pairing-qr")
                            .role("img")
                            .label("Pairing QR code")
                            .w(QR_SIDE)
                            .h(QR_SIDE)
                            .pixels(qr),
                    ),
            ),
        );
    }

    if let Some(origin) = pairing.display_origin() {
        panel = panel.child(
            text(origin)
                .key("device-trust-pairing-origin")
                .font(mono(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        );
    }

    let countdown = format_pairing_countdown(pairing.remaining_ms);
    let regen_label = if pairing.regenerating { "Refreshing…" } else { "New code" };
    panel = panel.child(
        row()
            .key("device-trust-pairing-countdown-row")
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                row()
                    .gap(6.0)
                    .items_center()
                    .child(icon(glyph("Clock"), 14.0).color(c.muted_foreground).a11y_hidden())
                    .child(
                        text(countdown)
                            .key("device-trust-pairing-countdown")
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground),
                    ),
            )
            .child(
                Button::new(regen_label)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .icon(glyph("RefreshCw"))
                    .disabled(pairing.regenerating)
                    .build(t)
                    .key("device-trust-pairing-regenerate")
                    .on_press(|s: &mut State| s.start_device_pairing()),
            ),
    );

    if policy == RemotePolicy::ViewOnly {
        panel = panel.child(
            text(copy::ADMIN_VIEW_ONLY)
                .key("device-trust-pairing-view-only-notice")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        );
    }

    let warning = if pairing.effective_access == DeviceAccess::FullControl {
        copy::FULL_CONTROL_WARNING
    } else {
        copy::VIEW_ONLY_WARNING
    };
    panel = panel.child(
        row()
            .key("device-trust-pairing-warning")
            .w_full()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(6.0)
            .fill(c.warning.alpha(0.1))
            .border(1.0, c.warning.alpha(0.3))
            .items_start()
            .child(icon(glyph("ShieldAlert"), 16.0).color(c.warning).mt(1.0).a11y_hidden())
            .child(
                text(warning)
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.warning)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            ),
    );

    let copied = s.device_trust.copied_until.is_some();
    panel.child(
        Button::new(if copied { "Copied" } else { "Copy link" })
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(glyph(if copied { "Check" } else { "Copy" }))
            .build(t)
            .key("device-trust-pairing-copy")
            .label("Copy server link")
            .w_full()
            .h(if phone { 44.0 } else { 32.0 })
            .on_press(|s: &mut State, tx: &mut Tx| s.copy_pairing_link(tx)),
    )
}

fn device_row(s: &State, t: &'static Tokens, device: &DevicePublic, now_ms: u64) -> El {
    let c = &t.colors;
    let state = device_display_state(device);
    let is_current = s
        .device_trust
        .list
        .current_device_id
        .as_deref()
        .is_some_and(|cur| cur == device.id);
    let is_busy = s.device_trust.list.is_busy(&device.id);
    let live_code = s.device_trust.list.pending_approval_codes.get(&device.id);
    let effective_code = s.effective_approval_code(&device.id);
    let row_error = s
        .device_trust
        .list
        .action_error
        .as_ref()
        .and_then(|(id, msg)| (id == &device.id).then_some(*msg));

    let mut heading = row()
        .gap(8.0)
        .items_center()
        .child(
            text(device.name.clone())
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate(),
        );
    if is_current {
        heading = heading.child(
            row()
                .key(format!("device-this-{}", device.id))
                .px(6.0)
                .py(2.0)
                .radius(6.0)
                .fill(c.foreground.alpha(0.08))
                .child(
                    text(copy::THIS_DEVICE_BADGE)
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.foreground)
                        .single_line(),
                ),
        );
    }
    heading = heading.child(status_word(
        t,
        &format!("device-state-{}", device.id),
        status_tone(state),
        format_device_state(state),
        false,
    ));

    let meta = format!(
        "{} · {} · Last seen {}",
        device.platform,
        format_device_access(device.access),
        format_device_last_seen_with(device.last_seen, now_ms, |ms| {
            crate::ids::short_date_with_year(ms as f64)
        })
    );
    let mut details = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(heading)
        .child(
            text(meta)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );

    if device.compat || device.requires_token_rotation {
        details = details.child(
            text(copy::LEGACY_COMPAT_WARNING)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.warning)
                .wrap(),
        );
    }

    if state == DeviceDisplayState::Pending {
        let code_control = if let Some(code) = live_code {
            row()
                .key(format!("device-approval-code-{}", device.id))
                .gap(6.0)
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.border)
                .items_center()
                .child(
                    text("Approval code")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text(code.clone())
                        .font(mono(14.0, 600.0, 18.0))
                        .color(c.foreground),
                )
        } else {
            let empty_edit = rune::TextEdit::new("");
            let edit = s
                .device_trust
                .manual_codes
                .get(&device.id)
                .unwrap_or(&empty_edit);
            let dev_id = device.id.clone();
            let dev_id_change = device.id.clone();
            text_input(edit, mono(12.0, 400.0, 16.0))
                .single_line()
                .align_y(rune::Align::Center)
                .key(format!("device-manual-code-{}", device.id))
                .label(format!("Approval code for {}", device.name))
                .placeholder("6-digit code".to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w(128.0)
                .h(28.0)
                .px(8.0)
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.input)
                .disabled(is_busy)
                .on_edit_menu(move |s: &mut State| s.manual_code_edit(&dev_id))
                .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&dev_id_change))
        };
        details = details.child(row().pt(4.0).items_center().gap(8.0).child(code_control));
    }

    // Administrator view-only policy blocks raising a device to full control.
    let access_blocked = access_change_blocked(device.access, s.device_trust_policy());
    // Legacy token clients bypass the host's access guard, so the host refuses them.
    let compat_locked = is_compat_device(device);
    if state == DeviceDisplayState::Approved && compat_locked {
        details = details.child(
            text(copy::COMPAT_ACCESS_LOCKED)
                .key(format!("device-access-compat-{}", device.id))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    if state == DeviceDisplayState::Approved && access_blocked && !compat_locked {
        details = details.child(
            text(copy::ADMIN_VIEW_ONLY)
                .key(format!("device-access-admin-{}", device.id))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }

    if let Some(err_msg) = row_error {
        details = details.child(
            text(err_msg)
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive)
                .wrap(),
        );
    }

    let mut actions = row().gap(6.0).items_center();
    if s.device_trust_policy().allows_device_trust() {
        if state == DeviceDisplayState::Pending {
            let approve_id = device.id.clone();
            let approve_access = device.access;
            let reject_id = device.id.clone();
            actions = actions
                .child(
                    Button::new("Approve")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .disabled(is_busy || effective_code.len() != 6)
                        .build(t)
                        .key(format!("device-approve-{}", device.id))
                        .on_press(move |s: &mut State| s.approve_device(&approve_id, approve_access)),
                )
                .child(
                    Button::new("Reject")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .disabled(is_busy)
                        .build(t)
                        .key(format!("device-reject-{}", device.id))
                        .on_press(move |s: &mut State| s.reject_device(&reject_id)),
                );
        } else if state == DeviceDisplayState::Approved {
            let target = device.clone();
            let access_target = device.clone();
            actions = actions.child(
                Button::new(format_change_access_action(device.access))
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .disabled(is_busy || access_blocked || compat_locked)
                    .build(t)
                    .key(format!("device-access-{}", device.id))
                    .on_press(move |s: &mut State| s.request_device_access_change(access_target.clone())),
            );
            actions = actions.child(
                Button::new("Revoke")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .ink(c.destructive)
                    .disabled(is_busy)
                    .build(t)
                    .key(format!("device-revoke-{}", device.id))
                    .on_press(move |s: &mut State| s.request_revoke_device(target.clone())),
            );
        }
    }

    row()
        .key(format!("device-row-{}", device.id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .items_center()
        .child(details)
        .child(actions)
}

/// Settings → About → Paired devices group.
pub(crate) fn devices_group(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let policy = s.device_trust_policy();
    let list = &s.device_trust.list;
    let policy_unresolved = policy == RemotePolicy::Unresolved;
    let policy_off =
        policy == RemotePolicy::Off || list.error_kind == Some(DeviceTrustErrorKind::PolicyOff);

    let mut actions = Vec::new();
    if !policy_unresolved && !policy_off && s.device_trust_can_pair_from_section() {
        actions.push(
            Button::new(if s.device_trust.pairing_open {
                "Hide pairing QR"
            } else {
                "Pair a device"
            })
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(glyph("QrCode"))
            .disabled(s.pairing_blocked_by_relay_only())
            .build(t)
            .key("device-trust-pair-toggle")
            .on_press(|s: &mut State| s.toggle_device_pairing()),
        );
    }
    if !policy_unresolved && !policy_off && !list.loading {
        actions.push(
            Button::new(if list.refreshing { "Refreshing…" } else { "Refresh" })
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .icon(glyph("RefreshCw"))
                .disabled(list.refreshing)
                .build(t)
                .key("device-trust-refresh")
                .label("Refresh devices")
                .on_press(|s: &mut State| s.refresh_devices()),
        );
    }

    let mut content = Vec::new();
    if policy_unresolved {
        let spinner_row = row()
            .key("device-trust-policy-unresolved")
            .w_full()
            .py(24.0)
            .gap(8.0)
            .center()
            .child(Spinner::new().size(14.0).build(c.muted_foreground, false))
            .child(
                text(copy::CHECKING_REMOTE_POLICY)
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            );
        content.push(card(t, "device-trust-policy-unresolved-card", vec![spinner_row]));
    } else {
        if s.device_trust_can_pair_from_section() && s.pairing_blocked_by_relay_only() {
            content.push(toned_notice(t, "device-trust-pair-relay-only", Tone::Info, copy::PAIRING_RELAY_ONLY));
        }
        if s.device_trust.pairing_open && s.device_trust_can_pair_from_section() {
            let panel = col()
                .key("device-trust-pairing-body")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(pairing_panel(s, t, phone));
            content.push(card(t, "device-trust-pairing-card", vec![panel]));
        }

        if list.loading {
            let spinner_row = row()
                .key("device-trust-loading")
                .w_full()
                .py(24.0)
                .gap(8.0)
                .center()
                .child(Spinner::new().size(14.0).build(c.muted_foreground, false))
                .child(
                    text("Loading paired devices")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                );
            content.push(card(t, "device-trust-loading-card", vec![spinner_row]));
        } else if policy_off {
            content.push(toned_notice(
                t,
                "device-trust-policy-off",
                Tone::Info,
                copy::ADMIN_OFF,
            ));
        } else if let Some(err_msg) = list.error_message {
            let retry = (list.error_kind != Some(DeviceTrustErrorKind::NotAllowed)).then(|| {
                Button::new("Try again")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("device-trust-retry")
                    .on_press(|s: &mut State| s.refresh_devices())
            });
            content.push(col().key("device-trust-error").w_full().child(toned_notice_with(
                t,
                "device-trust-error-notice",
                Tone::Danger,
                err_msg,
                retry,
            )));
        } else {
            let sorted = list.sorted_devices();
            if sorted.is_empty() {
                content.push(empty_state(
                    t,
                    "device-trust-empty",
                    "Smartphone",
                    copy::EMPTY_TITLE,
                    copy::EMPTY_DESCRIPTION,
                    None,
                ));
            } else {
                let now_ms = s.device_trust_now_ms();
                let rows = sorted
                    .iter()
                    .map(|device| device_row(s, t, device, now_ms))
                    .collect();
                content.push(card(t, "device-trust-list-card", rows));
            }
        }
    }

    described(
        t,
        "paired-devices",
        "Paired devices",
        "Manage devices that can connect to this Troupe host.",
        actions,
        content,
    )
}

/// Destructive confirmation dialog for revoking an approved device.
pub(crate) fn revoke_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(target) = s.device_trust.revoke_target.as_ref() else {
        return;
    };
    let is_current = s
        .device_trust
        .list
        .current_device_id
        .as_deref()
        .is_some_and(|cur| cur == target.id);
    let title = if is_current {
        "Revoke this device?"
    } else {
        "Revoke device?"
    };
    let message = if is_current {
        format!(
            "Warning: {} is this device. Revoking it will disconnect your session immediately and require pairing again from another trusted device.",
            target.name
        )
    } else {
        format!(
            "{} will be disconnected and must pair again to reconnect.",
            target.name
        )
    };
    let confirm_label = if is_current {
        "Revoke this device"
    } else {
        "Revoke"
    };
    let loading = s.device_trust.list.is_busy(&target.id);
    let dialog_error = s
        .device_trust
        .list
        .action_error
        .as_ref()
        .and_then(|(id, msg)| (id == &target.id).then_some(*msg));
    let mut dialog = ConfirmDialog::new(REVOKE_CONFIRM, title, message)
        .variant(ConfirmVariant::Danger)
        .confirm_label(confirm_label)
        .cancel_label("Cancel")
        .loading(loading)
        .open(s.overlays.is_open(REVOKE_CONFIRM))
        .on_cancel(|s: &mut State| s.cancel_revoke_device())
        .on_confirm(|s: &mut State| s.confirm_revoke_device());
    if let Some(err_msg) = dialog_error {
        dialog = dialog.extra(
            text(err_msg)
                .key("device-revoke-dialog-error")
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    dialog.build(t, layer);
}

/// Confirmation before THIS device lowers itself to view-only: it loses its own
/// full control, including managing paired devices, until another full-control
/// device changes it back.
pub(crate) fn access_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(target) = s.device_trust.access_confirm_target.as_ref() else {
        return;
    };
    let loading = s.device_trust.list.is_busy(&target.id);
    let dialog_error = s
        .device_trust
        .list
        .action_error
        .as_ref()
        .and_then(|(id, msg)| (id == &target.id).then_some(*msg));
    let mut dialog = ConfirmDialog::new(
        ACCESS_CONFIRM,
        copy::SELF_VIEW_ONLY_CONFIRM_TITLE,
        self_view_only_confirm_message(&target.name),
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label(copy::SELF_VIEW_ONLY_CONFIRM_LABEL)
    .cancel_label("Cancel")
    .loading(loading)
    .open(s.overlays.is_open(ACCESS_CONFIRM))
    .on_cancel(|s: &mut State| s.cancel_device_access_change())
    .on_confirm(|s: &mut State| s.confirm_device_access_change());
    if let Some(err_msg) = dialog_error {
        dialog = dialog.extra(
            text(err_msg)
                .key("device-access-dialog-error")
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    dialog.build(t, layer);
}
