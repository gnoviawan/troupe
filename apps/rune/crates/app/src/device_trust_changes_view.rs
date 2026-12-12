//! Views for requests to make changes: Paired devices Row B on the host
//! ("{device} wants to make changes", Approve / Deny) and THIS device's
//! "View only for now · show this code to make changes" line. Copy is 1:1
//! with React (`device-change-requests.tsx`, `DeviceChangesBanner.tsx`).

use model::device_changes::{changes_code_label, changes_request_title, copy, format_approval_code};
use rune::{El, col, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::DevicePublic;
use ui::settings::card;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn request_row(s: &State, t: &'static Tokens, device: &DevicePublic) -> El {
    let c = &t.colors;
    let busy = s.device_trust.list.is_busy(&device.id);
    let live_code = s.device_trust.list.pending_approval_codes.get(&device.id);
    let effective_code = s.effective_approval_code(&device.id);
    let row_error = s
        .device_trust
        .list
        .action_error
        .as_ref()
        .and_then(|(id, msg)| (id == &device.id).then_some(*msg));

    let title = row()
        .gap(6.0)
        .items_center()
        .child(icon(glyph("AlertTriangle"), 12.0).color(c.warning))
        .child(
            text(changes_request_title(&device.name))
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate(),
        );
    let mut details = col().grow(1.0).min_w(0.0).gap(4.0).child(title);
    if let Some(code) = live_code {
        details = details.child(
            row()
                .key(format!("change-request-check-{}", device.id))
                .gap(4.0)
                .items_center()
                .child(
                    text(format!("Check that {} shows", device.name))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text(format_approval_code(code))
                        .key(format!("change-request-code-{}", device.id))
                        .font(mono(14.0, 600.0, 18.0))
                        .color(c.foreground),
                )
                .child(text(".").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
        );
    } else {
        let empty_edit = rune::TextEdit::new("");
        let edit = s.device_trust.manual_codes.get(&device.id).unwrap_or(&empty_edit);
        let dev_id = device.id.clone();
        let dev_id_change = device.id.clone();
        details = details.child(
            text_input(edit, mono(12.0, 400.0, 16.0))
                .single_line()
                .align_y(rune::Align::Center)
                .key(format!("change-request-manual-code-{}", device.id))
                .label(changes_code_label(&device.name))
                .placeholder(copy::CODE_PLACEHOLDER.to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w(128.0)
                .h(28.0)
                .px(8.0)
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.input)
                .disabled(busy)
                .on_edit_menu(move |s: &mut State| s.manual_code_edit(&dev_id))
                .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&dev_id_change)),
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

    let approve_id = device.id.clone();
    let deny_id = device.id.clone();
    let actions = row()
        .gap(6.0)
        .items_center()
        .child(
            Button::new(copy::APPROVE)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(busy || effective_code.len() != 6)
                .build(t)
                .key(format!("change-request-approve-{}", device.id))
                .on_press(move |s: &mut State| s.approve_device_changes(&approve_id)),
        )
        .child(
            Button::new(copy::DENY)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .disabled(busy)
                .build(t)
                .key(format!("change-request-deny-{}", device.id))
                .on_press(move |s: &mut State| s.deny_device_changes(&deny_id)),
        );

    row()
        .key(format!("change-request-{}", device.id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .items_center()
        .fill(c.warning.alpha(0.07))
        .child(
            row()
                .w(28.0)
                .h(28.0)
                .radius(6.0)
                .border(1.0, c.border)
                .center()
                .child(icon(glyph("Smartphone"), 14.0).color(c.muted_foreground)),
        )
        .child(details)
        .child(actions)
}

/// Row B of Paired devices: devices asking to make changes. `None` when none ask.
pub(crate) fn change_requests_card(s: &State, t: &'static Tokens) -> Option<El> {
    if !s.device_trust_policy().allows_device_trust() {
        return None;
    }
    let rows: Vec<El> = s
        .device_trust
        .list
        .sorted_devices()
        .iter()
        .filter(|device| device.changes_requested)
        .map(|device| request_row(s, t, device))
        .collect();
    (!rows.is_empty()).then(|| card(t, "device-trust-change-requests", rows))
}

/// THIS device: view only for now, with the code to show on the computer.
/// `None` unless this device has an open request.
pub(crate) fn this_device_changes_banner(s: &State, t: &'static Tokens) -> Option<El> {
    if !matches!(
        s.device_trust.this_changes,
        model::device_changes::ThisDeviceChanges::Requested { .. }
    ) {
        return None;
    }
    let c = &t.colors;
    let mut line = row()
        .key("device-changes-banner")
        .role("status")
        .gap(8.0)
        .px(12.0)
        .py(6.0)
        .radius(8.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .items_center()
        .child(
            text(copy::VIEW_ONLY_FOR_NOW)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );
    if let Some(code) = s.device_trust.this_changes.code() {
        line = line.child(
            text(format_approval_code(code))
                .key("device-changes-banner-code")
                .font(mono(14.0, 600.0, 18.0))
                .color(c.foreground),
        );
    }
    Some(
        row()
            .key("device-changes-banner-layer")
            .paint_order(1)
            .pin(Some(16.0), None, Some(16.0), Some(12.0))
            .center()
            .child(line),
    )
}
