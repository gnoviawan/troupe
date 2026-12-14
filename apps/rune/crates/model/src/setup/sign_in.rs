//! The error line under the access token screen's "Sign in with GitHub" (`WebTokenGateScreen.tsx`
//! `handleConnectSignIn`). A failure the sign-in recorded (a refused or unreachable Connect
//! request, `OAUTH_ORIGIN_UNAVAILABLE`'s "This browser blocked session storage…") shows its own
//! message; one with no message is "Could not reach Troupe Connect. Try again."

/// The line for a failure that carries no message (the screen's catch-all).
pub const COULD_NOT_REACH_CONNECT: &str = "Could not reach Troupe Connect. Try again.";

/// The line to show for the sign-in's recorded error, once Sign in was pressed on the screen.
#[must_use]
pub fn error_line(pressed: bool, recorded: Option<&str>) -> Option<String> {
    if !pressed {
        return None;
    }
    let message = crate::js_trim(recorded?);
    Some(if message.is_empty() { COULD_NOT_REACH_CONNECT.to_owned() } else { message.to_owned() })
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;
