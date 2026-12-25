//! The one-time usage stats notice (`PrivacyNoticeCard.tsx`): a small card where the toasts sit,
//! with one switch. The toasts rise above it while it shows, so nothing covers it.
//! Its controls leave the keyboard where it is, since it can sit over an open dialog.

use model::privacy::{PAGE, copy};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::overlay::OverlayMotion;
use ui::overlay::toast::WIDTH;
use ui::type_::{TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use crate::State;
use crate::first_run_view::touch;

pub(crate) const KEY: &str = "privacy-notice";

pub(crate) fn build(s: &State, t: &'static Tokens, phone: bool, width: f32, overlay: bool, inset: [f32; 2], layer: &mut Vec<El>) {
    if !s.session.privacy.notice.open || (phone && crate::phone::toasts_in_drawer(s)) {
        return;
    }
    s.session.privacy.notice.drawn.set(true);
    let card = card(s, t, phone, WIDTH.min(width - 2.0 * ui::overlay::CORNER_INSET));
    layer.push(if overlay { ui::overlay::corner(card) } else { card.pin(None, None, Some(inset[0]), Some(inset[1])) });
}

fn card(s: &State, t: &'static Tokens, phone: bool, width: f32) -> El {
    let c = &t.colors;
    let p = &s.session.privacy;
    let label = copy("answers.usage.label");
    let mut body = col()
        .key(KEY)
        .role("region")
        .label(copy("notice.title"))
        .w(width)
        .padding(16.0)
        .gap(12.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(copy("notice.title")).font(TEXT_SM_MEDIUM).color(c.foreground).role("heading").wrap())
                .child(text(copy("notice.body")).font(TEXT_XS).color(c.muted_foreground).wrap()),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .justify_between()
                .child(text(label).font(TEXT_XS_MEDIUM).color(c.foreground))
                .child(
                    Switch::new(p.notice_answers().usage)
                        .size(if phone { SwitchSize::Ios } else { SwitchSize::Sm })
                        .label(label)
                        .build(t)
                        .key("privacy-notice-usage")
                        .preserve_focus_on_press(true)
                        .on_press(|s: &mut State| s.privacy_notice_toggle()),
                ),
        );
    if p.notice.not_saved {
        body = body.child(text(copy("error.save")).key("privacy-notice-error").role("alert").font(TEXT_XS).color(c.destructive).wrap());
    }
    let settings = row()
        .key("privacy-notice-settings")
        .role("button")
        .label(copy("notice.settings"))
        .items_center()
        .hover_group()
        .child(text(copy("notice.settings")).font(TEXT_XS).color(c.muted_foreground).group_color(c.foreground))
        .focusable(true)
        .preserve_focus_on_press(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .press_on_return()
        .on_press(|s: &mut State| {
            s.privacy_notice_close("Privacy settings");
            s.open_settings(Some(PAGE));
        });
    body = body.child(
        row().w_full().gap(12.0).items_center().justify_between().child(touch(settings, phone)).child(touch(
            Button::new(copy("notice.gotIt"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("privacy-notice-got-it")
                .preserve_focus_on_press(true)
                .on_press(|s: &mut State| s.privacy_notice_close("Got it")),
            phone,
        )),
    );
    ui::overlay::animate(ui::paint::shadows(body, &t.shadows.elevation_md), OverlayMotion::Toast, t)
}
