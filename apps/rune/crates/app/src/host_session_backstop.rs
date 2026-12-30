//! The backstop for a device session the host still refuses.
//!
//! A device-authenticated host admits HTTP with a signed session (`client::session`). When a
//! request is refused with a 401 that is not a device-trust code even after the session was
//! refreshed and the request sent again, it goes over the device-authenticated `/ws` link
//! instead (`http.invoke`, `host_socket_http`): the host admits a bridged request by the
//! socket's device. Without a live link the refusal is reported as it came.

use client::Config;
use client::http::HttpError;
use client::link::Status;
use client::ws::Output;

use crate::host_plaintext::{GatedHost, Held};

/// A request HTTP could not authenticate, with the refusal it got.
pub(crate) type Refused = (Held, HttpError);

/// Whether a finished request goes to the backstop instead of the app: a device-session
/// config whose request still ended in a session refusal.
pub(crate) fn needs_backstop<T>(config: &Config, result: &Result<T, HttpError>) -> bool {
    client::session::uses_session(config)
        && matches!(result, Err(error) if client::session::is_session_refusal(error))
}

/// Hand a finished request to `refused` when it needs the backstop, else to `deliver`.
pub(crate) fn route<T>(
    config: &Config,
    result: Result<T, HttpError>,
    held: impl FnOnce() -> Held,
    refused: impl FnOnce(Refused),
    deliver: impl FnOnce(Result<T, HttpError>),
) {
    if needs_backstop(config, &result)
        && let Err(error) = result
    {
        refused((held(), error));
    } else {
        deliver(result);
    }
}

/// Follow the link's status: `Live` is a socket signed in with this config's credential.
pub(crate) fn track_link(live: &mut bool, outputs: &[Output]) {
    for output in outputs {
        if let Output::Status(status) = output {
            *live = matches!(status, Status::Live);
        }
    }
}

fn route_name(held: &Held) -> &str {
    match held {
        Held::Request(request, _) | Held::Stream(request, _) => {
            request.path.split('?').next().unwrap_or_default()
        }
        Held::Media(_) => "/fs/raw",
        Held::WebImage(_) => "/chat/image",
    }
}

/// Send each refused request over the live `/ws` link, or report its refusal.
pub(crate) fn resend<H: GatedHost>(host: &mut H, link_live: bool, refused: Vec<Refused>) {
    for (held, refusal) in refused {
        let route = route_name(&held).to_owned();
        let held = if link_live {
            match crate::host_socket_http::bridge(host, held) {
                None => {
                    log::info!("[app] {route} was refused over HTTP after a session refresh; sent over the /ws link");
                    continue;
                }
                Some(held) => held,
            }
        } else {
            held
        };
        log::warn!("[app] {route} was refused over HTTP after a session refresh and no /ws link can carry it");
        match held {
            Held::Request(_, tag) | Held::Stream(_, tag) => host.push_refused(tag, refusal),
            Held::Media(path) | Held::WebImage(path) => host.push_media_refused(path, refusal),
        }
    }
}

#[cfg(test)]
#[path = "host_session_backstop_tests.rs"]
mod tests;
