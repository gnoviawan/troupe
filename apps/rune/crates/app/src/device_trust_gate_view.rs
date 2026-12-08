//! Full-screen "Waiting for approval" and "This device was not approved" gates
//! replacing the workspace shell for THIS client.
//!
//! Copy literals match `src/renderer/components/DevicePendingScreen.tsx` and
//! `DEVICE_TRUST_COPY` for 1:1 parity with the React client.

use model::device_trust::{ThisDeviceGate, copy};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// Full-screen "Waiting for approval" or "This device was not approved" gate
/// replacing the workspace shell for THIS client.
pub(crate) fn gate_screen(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let c = &t.colors;
    let btn_h = if phone { 44.0 } else { 36.0 };
    match &s.device_trust.gate {
        ThisDeviceGate::None => None,
        ThisDeviceGate::Waiting {
            approval_code,
            cancelling,
        } => {
            let mut body = col()
                .w_full()
                .max_w(384.0)
                .gap(20.0)
                .items_center()
                .child(Spinner::new().size(24.0).decorative().build(c.muted_foreground, false))
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(copy::WAITING_TITLE)
                                .font(sans(18.0, 600.0, 28.0))
                                .color(c.foreground)
                                .role("heading"),
                        )
                        .child(
                            text(copy::WAITING_DESCRIPTION)
                                .font(sans(14.0, 400.0, 20.0))
                                .color(c.muted_foreground)
                                .wrap()
                                .w_full()
                                .align(rune::Align::Center),
                        ),
                );
            if let Some(code) = approval_code {
                body = body.child(
                    col()
                        .key("device-pending-code-card")
                        .w_full()
                        .px(20.0)
                        .py(16.0)
                        .gap(4.0)
                        .items_center()
                        .radius(8.0)
                        .fill(c.card)
                        .border(1.0, c.border)
                        .child(
                            text("Approval code")
                                .font(sans(12.0, 500.0, 16.0))
                                .color(c.muted_foreground),
                        )
                        .child(
                            text(code.clone())
                                .key("device-pending-code")
                                .font(mono(24.0, 600.0, 32.0))
                                .color(c.foreground),
                        ),
                );
            }
            body = body.child(
                Button::new(if *cancelling { "Cancelling…" } else { "Cancel" })
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .disabled(*cancelling)
                    .build(t)
                    .key("device-pending-cancel")
                    .w_full()
                    .h(btn_h)
                    .on_press(|s: &mut State| s.cancel_pending_device()),
            );
            Some(
                col()
                    .key("device-pending-screen")
                    .w_full()
                    .h_full()
                    .fill(c.background)
                    .px(24.0)
                    .center()
                    .child(body),
            )
        }
        ThisDeviceGate::Rejected => {
            let body = col()
                .role("alert")
                .w_full()
                .max_w(384.0)
                .gap(16.0)
                .items_center()
                .child(
                    row()
                        .size(48.0, 48.0)
                        .radius(ui::paint::PILL)
                        .fill(c.destructive.alpha(0.1))
                        .center()
                        .a11y_hidden()
                        .child(icon(glyph("ShieldAlert"), 24.0).color(c.destructive)),
                )
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(copy::REJECTED_TITLE)
                                .font(sans(18.0, 600.0, 28.0))
                                .color(c.foreground)
                                .role("heading"),
                        )
                        .child(
                            text(copy::REJECTED_DESCRIPTION)
                                .font(sans(14.0, 400.0, 20.0))
                                .color(c.muted_foreground)
                                .wrap()
                                .w_full()
                                .align(rune::Align::Center),
                        ),
                )
                .child(
                    Button::new("Pair again")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key("device-rejected-pair-again")
                        .w_full()
                        .h(btn_h)
                        .on_press(|s: &mut State| s.pair_again_device()),
                );
            Some(
                col()
                    .key("device-rejected-screen")
                    .w_full()
                    .h_full()
                    .fill(c.background)
                    .px(24.0)
                    .center()
                    .child(body),
            )
        }
        ThisDeviceGate::HostKeyChanged => {
            let body = col()
                .role("alert")
                .w_full()
                .max_w(384.0)
                .gap(16.0)
                .items_center()
                .child(
                    row()
                        .size(48.0, 48.0)
                        .radius(ui::paint::PILL)
                        .fill(c.destructive.alpha(0.1))
                        .center()
                        .a11y_hidden()
                        .child(icon(glyph("ShieldAlert"), 24.0).color(c.destructive)),
                )
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(copy::HOST_KEY_CHANGED_TITLE)
                                .font(sans(18.0, 600.0, 28.0))
                                .color(c.foreground)
                                .role("heading"),
                        )
                        .child(
                            text(copy::HOST_KEY_CHANGED_DESCRIPTION)
                                .font(sans(14.0, 400.0, 20.0))
                                .color(c.muted_foreground)
                                .wrap()
                                .w_full()
                                .align(rune::Align::Center),
                        ),
                )
                .child(
                    Button::new("Clear saved trust and enter token")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key("device-recovery-enter-token")
                        .w_full()
                        .h(btn_h)
                        .on_press(|s: &mut State| s.recover_from_host_key_changed()),
                );
            Some(
                col()
                    .key("device-host-key-changed-screen")
                    .w_full()
                    .h_full()
                    .fill(c.background)
                    .px(24.0)
                    .center()
                    .child(body),
            )
        }
        ThisDeviceGate::AuthUnavailable => {
            let body = col()
                .role("alert")
                .w_full()
                .max_w(384.0)
                .gap(16.0)
                .items_center()
                .child(
                    row()
                        .size(48.0, 48.0)
                        .radius(ui::paint::PILL)
                        .fill(c.warning.alpha(0.12))
                        .center()
                        .a11y_hidden()
                        .child(icon(glyph("ShieldAlert"), 24.0).color(c.warning)),
                )
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(copy::AUTH_UNAVAILABLE_TITLE)
                                .font(sans(18.0, 600.0, 28.0))
                                .color(c.foreground)
                                .role("heading"),
                        )
                        .child(
                            text(copy::AUTH_UNAVAILABLE_DESCRIPTION)
                                .font(sans(14.0, 400.0, 20.0))
                                .color(c.muted_foreground)
                                .wrap()
                                .w_full()
                                .align(rune::Align::Center),
                        ),
                )
                .child(
                    Button::new("Enter access token")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key("device-recovery-enter-token")
                        .w_full()
                        .h(btn_h)
                        .on_press(|s: &mut State| s.recover_from_auth_unavailable()),
                );
            Some(
                col()
                    .key("device-auth-unavailable-screen")
                    .w_full()
                    .h_full()
                    .fill(c.background)
                    .px(24.0)
                    .center()
                    .child(body),
            )
        }
    }
}
