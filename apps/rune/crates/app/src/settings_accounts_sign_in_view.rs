//! The Codex and Antigravity sign-in step and the row's sign-in dialog
//! (`CodexSignInStep`, `AntigravitySignInStep` and their dialogs).

use model::settings::accounts::Provider;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::overlay::Dialog;
use ui::settings::{Tone, toned_notice};
use ui::type_::{TEXT_SM, TEXT_XS_RELAXED};
use ui::{Button, ButtonSize, ButtonVariant};

use super::agent::install_action;
use super::sign_in::{ENTERPRISE, NOT_INSTALLED, Probe};
use super::{error_line, header};
use crate::State;
use crate::settings_accounts::AgentSignIn;

fn antigravity_pick(s: &State, enterprise: bool) -> &'static str {
    if enterprise {
        "Antigravity accounts use a Google login. Sign in with a Google account, or with Gemini Enterprise for a work account."
    } else if s.antigravity_is_old() {
        "Antigravity accounts use a Google login. Sign in with your Google account."
    } else if !s.host_is_local() {
        "Antigravity accounts use a Google login. Continue with Google signs in with a code, which works for personal Google accounts only."
    } else {
        "Antigravity accounts use a Google login. Continue with Google works for personal and Gemini Enterprise accounts."
    }
}

/// The description and the waiting line of a running Antigravity sign-in.
fn antigravity_wait(s: &State, sign: &AgentSignIn) -> (&'static str, &'static str) {
    let run = &sign.run;
    if run.confirm_after.is_some() {
        return ("Google accepted the sign-in. Troupe is checking that the account is signed in.", "Confirming the sign-in…");
    }
    if !sign.started {
        let description = if run.link && !s.antigravity_is_old() {
            "Antigravity is starting. Troupe shows the sign-in link as soon as it is ready."
        } else {
            "Antigravity is starting. Your browser opens the Google sign-in page as soon as it is ready."
        };
        let waiting = if s.antigravity_is_old() {
            "Starting Antigravity… this can take up to a minute on Windows."
        } else {
            "Starting Antigravity…"
        };
        return (description, waiting);
    }
    if run.signing_out {
        return ("Troupe signs out the current login before the new sign-in starts.", "Signing out…");
    }
    if run.code_sent {
        return ("Troupe sent your code to Antigravity.", "Checking the code…");
    }
    if run.link {
        return ("Open the sign-in link in any browser, sign in, then paste the authorization code here.", "Waiting for the authorization code…");
    }
    let description = if sign.method.as_deref() == Some(ENTERPRISE) {
        "Sign in with your Gemini Enterprise account in your browser, then come back here."
    } else {
        "Sign in with your Google account in your browser, then come back here."
    };
    (description, "Waiting for the sign-in in your browser…")
}

fn words(s: &State, sign: &AgentSignIn, enterprise: bool) -> (&'static str, &'static str) {
    const WAIT: &str = "Waiting for the sign-in…";
    match (sign.target.provider, sign.method.as_deref()) {
        (Provider::Codex, None) => ("Codex accounts use a ChatGPT login. Sign in with the browser, or use a device code on another device.", WAIT),
        (Provider::Codex, Some("chat-gpt")) => ("Your browser opened ChatGPT. Sign in with the account you want to add, then come back here.", WAIT),
        (Provider::Codex, Some(_)) => ("Enter the code from the sign-in window on any device, then come back here.", WAIT),
        (Provider::Antigravity, None) => (antigravity_pick(s, enterprise), WAIT),
        (Provider::Antigravity, Some(_)) => antigravity_wait(s, sign),
        _ => ("", WAIT),
    }
}

fn note(t: &Tokens, key: &str, words: &str) -> El {
    text(words.to_owned()).font(TEXT_XS_RELAXED).color(t.colors.muted_foreground).wrap().key(key.to_owned())
}

/// The method buttons while no method runs, then the wait. The sign-in URL or device code
/// itself arrives as the agent's own prompt; neither is logged here.
pub(super) fn agent_sign_in_body(s: &State, t: &'static Tokens, sign: &AgentSignIn) -> Vec<El> {
    let p = sign.target.provider;
    let offered = s.offered_sign_in_methods(p);
    let (description, waiting) = words(s, sign, offered.iter().any(|(id, _)| *id == ENTERPRISE));
    let mut out = vec![header(t, &format!("Sign in to {}", sign.target.name), description)];
    if sign.method.is_none() {
        if sign.run.again {
            out.push(toned_notice(
                t,
                "sign-out-notice",
                Tone::Warning,
                "Signing in again signs out the current login first. If you cancel after that, this account stays signed out.",
            ));
        }
        let mut methods = col().key("methods").w_full().gap(8.0).items_stretch();
        for (i, (id, label)) in offered.into_iter().enumerate() {
            let variant = if i == 0 { ButtonVariant::Default } else { ButtonVariant::Secondary };
            methods = methods.child(
                Button::new(label)
                    .variant(variant)
                    .size(ButtonSize::Sm)
                    .build(t)
                    .key(format!("method-{id}"))
                    .on_press(move |s: &mut State| s.accounts_pick_sign_in_method(id.to_owned())),
            );
        }
        let code = s.offers_code_sign_in(p);
        if code {
            methods = methods.child(
                Button::new("Sign in with a code")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .build(t)
                    .key("method-code")
                    .on_press(|s: &mut State| s.accounts_pick_code_sign_in()),
            );
            methods = methods.child(note(t, "code-hint", "Use a code to sign in with a personal Google account from another browser or device."));
        }
        if s.offers_host_browser_sign_in(p) {
            methods = methods.child(
                Button::new("Sign in on the host's browser")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .build(t)
                    .key("method-host-browser")
                    .on_press(|s: &mut State| s.accounts_pick_host_browser_sign_in()),
            );
            methods = methods.child(note(
                t,
                "host-browser-hint",
                "For Gemini Enterprise. Opens a browser on the computer that runs Troupe, so use it when you are at that computer.",
            ));
        }
        out.push(methods);
        if sign.run.probe == Some(Probe::Starting) {
            out.push(note(t, "methods-loading", "Checking for other sign-in options…"));
        }
    } else {
        out.push(
            row()
                .key("waiting")
                .gap(8.0)
                .items_center()
                .child(ui::Spinner::new().size(16.0).decorative().build(t.colors.muted_foreground, false))
                .child(text(waiting).font(TEXT_SM).color(t.colors.muted_foreground)),
        );
    }
    if let Some(error) = &sign.error {
        out.push(error_line(t, "sign-in-error", error));
        if error.starts_with(NOT_INSTALLED) {
            out.extend(install_action(s, t));
        }
    }
    out
}

pub(super) fn agent_sign_in_footer(t: &'static Tokens, add_flow: bool) -> El {
    Button::new("Cancel").variant(ButtonVariant::Outline).size(ButtonSize::Sm).build(t).key("cancel").on_press(
        move |s: &mut State| {
            if add_flow {
                s.accounts_cancel_add_sign_in();
            } else {
                s.accounts_close_sign_in();
            }
        },
    )
}

/// A row's Codex or Antigravity sign-in dialog. Closing it cancels a running sign-in; a
/// stray press outside does not.
pub(super) fn agent_sign_in_dialog(s: &State, t: &'static Tokens, sign: &AgentSignIn, layer: &mut Vec<El>) {
    Dialog::new("account-sign-in", "")
        .keep_typed(sign.running())
        .width(400.0)
        .child(col().key("agent-sign-in").w_full().gap(16.0).items_stretch().children(agent_sign_in_body(s, t, sign)))
        .footer(agent_sign_in_footer(t, false))
        .open(true)
        .on_close(|s: &mut State| s.accounts_close_sign_in())
        .build(t, layer);
}
