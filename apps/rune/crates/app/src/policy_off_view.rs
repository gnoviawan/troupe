//! The full-screen "Turned off by your administrator" gate (`RemotePolicyOffScreen.tsx`):
//! the shield icon, the title and body, the unreachable line after a failed Try again, and
//! the Try again button (a spinner and "Checking…" while the re-probe is out).

use model::setup::policy_off::{BODY, CHECKING, RETRY, TITLE};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;

pub const SCREEN: &str = "policy-off-screen";
pub const RETRY_BUTTON: &str = "policy-off-retry";
pub const ERROR_LINE: &str = "policy-off-error";

pub(crate) fn screen(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let gate = &s.first_run.policy_off;
    let shield = theme::icons::named("ShieldAlert").unwrap_or(&theme::icons::X);
    let mut body = col()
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
                .child(icon(shield, 24.0).color(c.destructive)),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(text(TITLE).font(sans(18.0, 600.0, 28.0)).color(c.foreground).role("heading"))
                .child(
                    text(BODY)
                        .font(sans(14.0, 400.0, 20.0))
                        .color(c.muted_foreground)
                        .wrap()
                        .w_full()
                        .align(rune::Align::Center),
                ),
        );
    if let Some(error) = gate.error {
        body = body.child(
            text(error)
                .key(ERROR_LINE)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive)
                .role("alert")
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        );
    }
    let mut retry = Button::new(if gate.checking { CHECKING } else { RETRY })
        .variant(ButtonVariant::Default)
        .size(ButtonSize::Sm)
        .disabled(gate.checking);
    if gate.checking {
        retry = retry.leading(Spinner::new().size(16.0).decorative().build(c.primary_foreground, false));
    }
    body = body.child(
        retry
            .build(t)
            .key(RETRY_BUTTON)
            .w_full()
            .h(if phone { 44.0 } else { 36.0 })
            .on_press(|s: &mut State| s.policy_off_retry()),
    );
    col().key(SCREEN).w_full().h_full().fill(c.background).px(24.0).center().child(body)
}
