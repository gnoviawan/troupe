//! THIS device's request to make changes: its status line ("View only on {computer}" with Make changes, the code to show
//! with how a headless owner approves it, or why the computer said no for now). Copy is 1:1 with React
//! (`DeviceChangesBanner.tsx`). The host's side, Row B, is Remote access > Devices
//! (`settings_remote_access_devices_view.rs`).

use model::device_changes::{ChangesStatus, changes_status_line, copy, format_approval_code};
use model::remote_access;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;

/// THIS device, view only on a computer it opened through Troupe Connect: a
/// status line with **Make changes** while it has no open request, "Asking…",
/// "View only for now" with the code to show on the computer, or why the
/// computer said no for now. `None` for other devices. 1:1 with React
/// `DeviceChangesBanner.tsx`.
pub(crate) fn this_device_changes_banner(s: &State, t: &'static Tokens) -> Option<El> {
    let changes = &s.device_trust.this_changes;
    if changes.status == ChangesStatus::None {
        return None;
    }
    let c = &t.colors;
    let mut line = row()
        .key("device-changes-banner-line")
        .gap(8.0)
        .items_center();
    if changes.status == ChangesStatus::Asking {
        line = line.child(Spinner::new().size(12.0).build(c.muted_foreground, false));
    }
    let message = if matches!(changes.status, ChangesStatus::Requested { .. }) {
        remote_access::copy("banner.viewOnly.requested").to_owned()
    } else {
        changes_status_line(&changes.status, changes.host_name.as_deref())
    };
    line = line.child(
        text(message)
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .single_line()
            .truncate(),
    );
    if let Some(code) = changes.code() {
        line = line.child(
            text(format_approval_code(code))
                .key("device-changes-banner-code")
                .font(mono(14.0, 600.0, 18.0))
                .color(c.foreground),
        );
    }
    if changes.offers_ask() {
        line = line.child(
            Button::new(copy::MAKE_CHANGES)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key("device-changes-ask")
                .on_press(|s: &mut State| s.ask_to_make_changes()),
        );
    }
    let mut banner = col()
        .key("device-changes-banner")
        .role("status")
        .gap(4.0)
        .px(12.0)
        .py(6.0)
        .radius(8.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .child(line);
    // A headless owner approves with the CLI instead of another device.
    if let Some(code) = changes.code() {
        let words = remote_access::fill("banner.viewOnly.headless", &[("code", code)]);
        banner = banner.child(
            crate::settings_remote_access_view::muted_with_code(t, &words)
                .key("device-changes-headless"),
        );
    }
    Some(
        row()
            .key("device-changes-banner-layer")
            .paint_order(1)
            .pin(Some(16.0), None, Some(16.0), Some(12.0))
            .center()
            .child(banner),
    )
}
