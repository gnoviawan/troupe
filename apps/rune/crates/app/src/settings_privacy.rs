//! Settings → Privacy (`PrivacyPage.tsx`), and the parts it shares with the onboarding step
//! (`PrivacyParts.tsx`). The state is `privacy`.

use model::privacy::{Change, Choice, OffReason, copy};
use rune::{El, Span, Tx, col, row, text};
use theme::Tokens;
use ui::settings::{StatusTone, Tone, card, described, notice, setting, status_word, switch_row_with, toned_notice, toned_notice_with};
use ui::type_::{MONO_XS, TEXT_XS, TEXT_XS_RELAXED};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::first_run_view::touch;

pub(crate) const LOADING: &str = "Loading privacy settings…";

pub(crate) fn loading_line(t: &Tokens) -> El {
    let c = &t.colors;
    row()
        .key("privacy-loading")
        .role("status")
        .label(LOADING)
        .gap(8.0)
        .items_center()
        .child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false))
        .child(text(LOADING).font(TEXT_XS).color(c.muted_foreground))
}

pub(crate) fn retry_notice(t: &'static Tokens, key: &str, words: &str, disabled: bool, finger: bool, retry: impl Fn(&mut State) + 'static) -> El {
    let again = touch(
        Button::new("Try again")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .disabled(disabled)
            .build(t)
            .key(format!("{key}-retry"))
            .on_press(move |s: &mut State| {
                if !disabled {
                    retry(s);
                }
            }),
        finger,
    );
    toned_notice_with(t, key, Tone::Danger, words, Some(again))
}

pub(crate) fn docs_link(t: &'static Tokens, finger: bool) -> El {
    let c = &t.colors;
    let words = copy("docs.link");
    let link = row()
        .key("privacy-docs")
        .role("button")
        .label(words)
        .items_center()
        .child(text(words).font(TEXT_XS).color(c.foreground).spans(vec![Span::new(0, words.len()).underline(c.foreground)]).single_line())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .press_on_return()
        .on_press(|_: &mut State, tx: &mut Tx| {
            if tx.open_url(copy("docs.url")).is_err() {
                log::warn!("[privacy] could not open the telemetry docs");
            }
        });
    touch(link, finger)
}

fn with_code(t: &Tokens, ink: rune::Color, parts: &[(&str, bool)]) -> El {
    let c = &t.colors;
    let mut words = String::new();
    let mut spans = Vec::new();
    for (part, code) in parts {
        let start = words.len();
        words.push_str(part);
        if *code {
            spans.push(Span::new(start, words.len()).mono().color(c.foreground).bg(c.muted, 2.0));
        }
    }
    text(words).font(TEXT_XS_RELAXED).color(ink).wrap().spans(spans)
}

pub(crate) fn off_row(t: &'static Tokens, reason: &OffReason) -> El {
    row()
        .key("telemetry-off")
        .role("status")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_start()
        .child(row().pt(2.0).child(status_word(t, "telemetry-off-word", StatusTone::Warning, copy("off.word"), false)))
        .child(
            with_code(
                t,
                t.colors.secondary_foreground,
                &[(copy("off.before"), false), (" ", false), (&reason.code, true), (" ", false), (reason.text, false)],
            )
            .grow(1.0)
            .min_w(0.0),
        )
}

fn error_notice(s: &State, t: &'static Tokens) -> Option<El> {
    s.session.privacy.error.map(|key| toned_notice(t, "privacy-error", Tone::Danger, copy(key)))
}

pub fn page(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let finger = phone || ui::pointer::coarse();
    let p = &s.session.privacy;
    let Some(view) = &p.view else {
        return vec![match p.error {
            Some(key) => retry_notice(t, "privacy-error", copy(key), false, finger, State::privacy_reload),
            None => loading_line(t),
        }];
    };
    let off = view.off_reason();
    let on = off.is_none();
    let locked = !on || p.view_only;
    let mut out = Vec::new();
    if p.view_only {
        out.push(notice(t, "privacy-view-only", copy("viewOnly")));
    }
    out.extend(error_notice(s, t));

    let switch = |key: &str, name: &str, checked: bool, change: fn(bool) -> Change| {
        switch_row_with(t, key, copy(&format!("{name}.label")), copy(&format!("{name}.description")), checked, locked, |toggle| {
            toggle.on_press(move |s: &mut State| s.privacy_change(change(!checked)))
        })
    };
    let mut rows: Vec<El> = off.iter().map(|reason| off_row(t, reason)).collect();
    rows.push(switch("telemetry-anonymous", "anonymous", on && view.anonymous, |yes| Change {
        anonymous: Some(yes),
        ..Change::default()
    }));
    rows.push(switch("telemetry-usage", "usage", on && view.usage_on(), |yes| Change {
        usage: Some(Choice::answered(yes)),
        noticed: Some(true),
        ..Change::default()
    }));
    rows.push(switch("telemetry-errors", "errors", on && view.answers().errors, |yes| Change {
        errors: Some(Choice::answered(yes)),
        noticed: Some(true),
        ..Change::default()
    }));
    out.push(described(t, "privacy-sharing", copy("sharing.title"), copy("sharing.description"), vec![], vec![card(t, "privacy-sharing-card", rows)]));
    if on {
        out.push(described(
            t,
            "privacy-install",
            copy("install.title"),
            copy("install.description"),
            vec![],
            vec![card(t, "privacy-install-card", vec![install_row(t, &view.install_id, locked, finger)])],
        ));
        out.push(footnote(t, finger));
    }
    out
}

fn install_row(t: &'static Tokens, install_id: &str, locked: bool, finger: bool) -> El {
    let c = &t.colors;
    let reset = Button::new(copy("install.reset"))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .disabled(locked)
        .build(t)
        .key("telemetry-reset-id")
        .on_press(move |s: &mut State| {
            if !locked {
                s.privacy_change(Change { reset_install_id: Some(true), ..Change::default() });
            }
        });
    let id = text(install_id.to_owned()).key("telemetry-install-id-value").font(MONO_XS).color(c.secondary_foreground).wrap().selectable(true);
    col()
        .w_full()
        .child(setting(t, "telemetry-install-id", copy("install.label"), "", Some(touch(reset, finger))))
        .child(row().w_full().px(16.0).pb(12.0).child(id))
}

fn footnote(t: &'static Tokens, finger: bool) -> El {
    let c = &t.colors;
    col()
        .key("privacy-footnote")
        .w_full()
        .pt(24.0)
        .gap(4.0)
        .items_start()
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
        .child(with_code(
            t,
            c.muted_foreground,
            &[
                (copy("footnote.before"), false),
                (" ", false),
                ("DO_NOT_TRACK=1", true),
                (" ", false),
                (copy("footnote.or"), false),
                (" ", false),
                ("TROUPE_TELEMETRY=off", true),
                (" ", false),
                (copy("footnote.after"), false),
            ],
        ))
        .child(docs_link(t, finger))
}

#[cfg(test)]
#[path = "settings_privacy_tests.rs"]
mod tests;
