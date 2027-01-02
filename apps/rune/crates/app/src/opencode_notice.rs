//! The notice of a failed OpenCode turn. A dismissal holds for that one failure, so the same
//! error shows again when the next turn fails with it.

use std::rc::Rc;

use model::acp::opencode_errors::{Failure, Kind};
use rune::El;
use theme::Tokens;
use ui::chat::opencode_notice::{Act, OnAct, Spec, notice};
use ui::composer::selector::opencode_connect::LABEL as CONNECT;

use crate::State;
use crate::crew::failures::Failure as MemberFailure;
use crate::login_terminal::opencode::From;

/// `None` when the chat's error is not one the host judged for OpenCode.
pub(crate) fn error_notice(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<Option<El>> {
    let acp = &s.session.chat.acp;
    let failure = acp.opencode_failure(session_id)?;
    let session = acp.sessions.get(session_id)?;
    if s.session.chat.reader.dismissed_error.get(session_id) == Some(&failure.dismiss_key()) {
        return Some(None);
    }
    let config = s.chat_config_id(session_id);
    let can_retry = !session.turn_busy() && (s.can_offer_retry(session_id) || s.can_retry_stopped(session_id));
    let retry = can_retry.then_some((Act::Retry, "Retry"));
    let by_hand = config.as_deref().and_then(|config| s.opencode_by_hand(config));
    let here = config.as_deref().filter(|_| by_hand.is_none());
    let mut body = failure.body(crate::ids::now_ms(), crate::ids::clock_time);
    let (mut primary, mut secondary) = (retry, Vec::new());
    match failure.kind {
        Kind::Command => primary = None,
        Kind::SignIn => {
            if let Some(config) = here {
                primary = (!s.opencode_signing_in(config)).then_some((Act::SignIn, "Sign in"));
                if primary.is_none() {
                    body = "Finish the sign-in in the terminal.".into();
                } else {
                    secondary.extend(retry);
                }
            } else {
                let advice = by_hand.unwrap_or_else(|| "To sign in by hand, run this in a terminal: opencode auth login".into());
                body = format!("The model provider refused access. {advice}");
            }
        }
        _ if failure.offers_provider() && here.is_some_and(|config| !s.opencode_signing_in(config)) => {
            secondary.push((Act::Connect, CONNECT));
        }
        _ => {}
    }
    let data = failure.details();
    let spec = Spec {
        key: format!("chat-error-{session_id}"),
        kind: failure.kind,
        title: failure.title(),
        body,
        code: session.last_error_code.flatten(),
        data: data.as_ref(),
        details_open: s.session.chat.reader.error_details.contains(session_id),
        primary,
        secondary,
        phone,
    };
    let id = session_id.to_owned();
    let on: OnAct<State> = Rc::new(move |s: &mut State, act| s.opencode_notice_act(&id, config.as_deref(), &failure, act));
    Some(Some(notice(t, spec, &on)))
}

impl State {
    /// Whether the chat's OpenCode was not signed in. A sign-in reaches only a new process.
    pub(crate) fn opencode_signed_out(&self, session: &str) -> bool {
        self.session.chat.acp.opencode_failure(session).is_some_and(|failure| failure.kind == Kind::SignIn)
    }

    /// The failure of a teammate's chat, as far as the host's verdict says more than its words.
    pub(crate) fn opencode_member_failure(&self, session: &str) -> Option<MemberFailure> {
        let failure = self.session.chat.acp.opencode_failure(session)?;
        match (failure.kind, failure.name.as_deref().unwrap_or_default()) {
            (Kind::SignIn, _) => Some(MemberFailure::SignedOutElsewhere),
            (Kind::Limit, "provider.rate-limit") => Some(MemberFailure::TooMany),
            (Kind::Limit, _) => Some(MemberFailure::AiLimit),
            (Kind::Failed, "provider.no-route") => Some(MemberFailure::ModelGone),
            (Kind::Failed, "provider.transport" | "provider.timeout") => Some(MemberFailure::Dropped),
            _ => None,
        }
    }

    /// Redraws the limit notices each half minute until their reset. Answers whether to
    /// redraw and when to look again.
    pub(crate) fn opencode_limit_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let due = &mut self.session.composer.limits.opencode_due;
        let redraw = due.is_some_and(|due| now >= due);
        if due.is_some() && !redraw {
            return (false, *due);
        }
        let now_ms = crate::ids::now_ms();
        let next = self.session.chat.acp.opencode_resets().filter(|at| *at > now_ms).reduce(f64::min);
        let next = next.map(|at| now + ((at - now_ms) / 1000.0).min(30.0) + 0.05);
        self.session.composer.limits.opencode_due = next;
        (redraw, next)
    }

    /// A new turn of an OpenCode chat starts: a dismissal of an earlier error ends.
    pub(crate) fn opencode_turn_sent(&mut self, session: &str) {
        if self.session.chat.acp.is_opencode(session) {
            self.session.chat.reader.dismissed_error.remove(session);
        }
    }

    fn opencode_notice_act(&mut self, session: &str, config: Option<&str>, failure: &Failure, act: Act) {
        match act {
            Act::SignIn | Act::Connect => {
                if let Some(config) = config {
                    self.opencode_sign_in(config, From::Chat { session: session.to_owned(), resend: act == Act::SignIn });
                }
            }
            // A sign-in made by hand reaches only a new process.
            Act::Retry if failure.kind == Kind::SignIn => self.opencode_resend(session),
            Act::Retry if self.can_offer_retry(session) => self.retry_last_turn(session),
            Act::Retry => self.retry_stopped(session),
            Act::Details => {
                let open = &mut self.session.chat.reader.error_details;
                if !open.remove(session) {
                    open.insert(session.to_owned());
                }
            }
            Act::Dismiss => {
                self.session.chat.reader.dismissed_error.insert(session.to_owned(), failure.dismiss_key());
            }
        }
    }
}
