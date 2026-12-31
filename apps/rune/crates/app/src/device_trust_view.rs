//! Views for device trust: the pairing QR/code panel (Remote access > Add a device > Pair
//! without GitHub), and the remove and self-downgrade confirmation dialogs. The device rows
//! are `settings_remote_access_devices_view`'s.
//!
//! Follows the Troupe design system: semantic tokens only, no coloured left bars,
//! neutral selection and badges, and 1:1 copy parity with the React client.

use model::device_trust::{
    DeviceTrustErrorKind, PairingStatus, RemotePolicy, copy, format_pairing_countdown,
    self_view_only_confirm_message,
};
use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use troupe_protocol::ws::DeviceAccess;
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::settings::{Tone, segmented, toned_notice};
use ui::type_::{MONO_XS, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::device_trust::REVOKE_CONFIRM;
use crate::device_trust_access::ACCESS_CONFIRM;

const QR_SIDE: f32 = 160.0;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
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
                        .font(TEXT_XS_MEDIUM)
                        .color(c.foreground)
                        .wrap(),
                )
                .child(
                    text(copy::SECURE_CONTEXT_DESCRIPTION)
                        .font(TEXT_XS)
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
                    .font(TEXT_XS)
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
                            .font(TEXT_XS)
                            .color(c.muted_foreground)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
            )
            .child(
                Button::new("Copy link")
                    .variant(ButtonVariant::Secondary)
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .icon(glyph("Copy"))
                    .disabled(true)
                    .build(t)
                    .key("device-trust-pairing-copy")
                    .label("Copy server link")
                    .w_full(),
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
        .child(text("Access").font(TEXT_XS_MEDIUM).color(c.foreground))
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
                            .font(TEXT_XS)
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
                .font(MONO_XS)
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
                            .font(TEXT_XS)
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
                .font(TEXT_XS)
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
                    .font(TEXT_XS)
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
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .icon(glyph(if copied { "Check" } else { "Copy" }))
            .build(t)
            .key("device-trust-pairing-copy")
            .label("Copy server link")
            .w_full()
            .on_press(|s: &mut State, tx: &mut Tx| s.copy_pairing_link(tx)),
    )
}

/// Destructive confirmation dialog for revoking an approved device.
pub(crate) fn revoke_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(target) = s.device_trust.revoke_target.as_ref() else {
        return;
    };
    // "Remove {device}? It will need to sign in or pair again." (#2840 spec, Devices).
    // Removing the device in use warns it disconnects now (React `devices.remove.confirmSelf`).
    let is_self = s.device_trust.list.current_device_id.as_deref() == Some(target.id.as_str());
    let key = if is_self {
        "devices.remove.confirmSelf"
    } else if model::device_trust::is_compat_device(target) {
        "devices.remove.confirmLegacy"
    } else {
        "devices.remove.confirm"
    };
    // Split the template, then fill: a device named "Work? Laptop" stays whole in the title.
    let template = model::remote_access::copy(key);
    let vars = [("device", target.name.as_str())];
    let (title, message) = match template.split_once("? ") {
        Some((question, rest)) => (
            model::remote_access::fill_text(&format!("{question}?"), &vars),
            model::remote_access::fill_text(rest, &vars),
        ),
        None => (model::remote_access::fill_text(template, &vars), String::new()),
    };
    let confirm_label = model::remote_access::copy("devices.menu.remove");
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
        .loading_label("Removing…")
        .open(s.overlays.is_open(REVOKE_CONFIRM))
        .on_cancel(|s: &mut State| s.cancel_revoke_device())
        .on_confirm(|s: &mut State| s.confirm_revoke_device());
    if let Some(err_msg) = dialog_error {
        dialog = dialog.extra(
            text(err_msg)
                .key("device-revoke-dialog-error")
                .role("alert")
                .font(TEXT_XS)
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
    .loading_label("Changing…")
    .open(s.overlays.is_open(ACCESS_CONFIRM))
    .on_cancel(|s: &mut State| s.cancel_device_access_change())
    .on_confirm(|s: &mut State| s.confirm_device_access_change());
    if let Some(err_msg) = dialog_error {
        dialog = dialog.extra(
            text(err_msg)
                .key("device-access-dialog-error")
                .role("alert")
                .font(TEXT_XS)
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    dialog.build(t, layer);
}
