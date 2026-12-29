//! Writing with the crew from a messenger on the phone, over `/ws`
//! (`crate::crew::messenger`): the `messenger` scope of the `crew` watch, and
//! the buttons of the page "Your phone".
//!
//! What a device sends may hold the key, so no answer and no log line here
//! quotes any of it.

use troupe_protocol::ws::{
    CrewMessenger, CrewMessengerCode, CrewMessengerConnectPayload, CrewMessengerReply,
    CrewMessengerSetPayload,
};

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::crew::messenger::link::{Refused, SCOPE};
use crate::crew::messenger::{installed, Kind};
use crate::web::push::answer_api::policy_refusal;
use crate::web::watch::WatchKind;

pub(super) fn watch_messenger(id: String, env: &HandlerEnv) -> WsReply {
    let Some(messenger) = installed() else {
        return not_offered(id);
    };
    let kind = WatchKind::Crew;
    let hub = env.relay.watches();
    let mut unread = None;
    let subscribed = hub.try_subscribe(kind, SCOPE, &env.out_tx, || {
        let state = messenger.watched();
        state.map_err(|why| unread = Some(why)).ok()
    });
    match unread {
        Some(why) => refusal(id, why),
        None => super::watch::watch_reply(id, kind, SCOPE, subscribed),
    }
}

pub(super) async fn handle_connect(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(messenger) = installed() else {
        return not_offered(id);
    };
    if let Some(refused) = approve_capability_refusal(&id, env) {
        return refused;
    }
    let Ok(asked) = CrewMessengerConnectPayload::deserialize(payload) else {
        return invalid(id, "malformed payload (want kind, key?)");
    };
    let Some(kind) = Kind::find(&asked.kind) else {
        return invalid(id, "this messenger is not known here");
    };
    match messenger.connect(kind, asked.key.as_deref()).await {
        Ok((view, code)) => {
            let reply = CrewMessengerReply { code, ..told(view) };
            done(id, reply)
        }
        Err(why) => refusal(id, why),
    }
}

pub(super) fn handle_set(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(messenger) = installed() else {
        return not_offered(id);
    };
    let Ok(CrewMessengerSetPayload { tells }) = CrewMessengerSetPayload::deserialize(payload)
    else {
        return invalid(id, "malformed payload (want tells)");
    };
    if tells {
        if let Some(refused) = approve_capability_refusal(&id, env) {
            return refused;
        }
    }
    match messenger.set_tells(tells) {
        Ok(view) => done(id, told(view)),
        Err(why) => refusal(id, why),
    }
}

/// Any device that may change something may end it.
pub(super) async fn handle_disconnect(id: String) -> WsReply {
    let Some(messenger) = installed() else {
        return not_offered(id);
    };
    match messenger.disconnect().await {
        Ok(ended) => done(
            id,
            CrewMessengerReply {
                key_left: ended.is_key_left,
                goes_on: ended.goes_on,
                ..told(ended.view)
            },
        ),
        Err(why) => refusal(id, why),
    }
}

/// How it stands now, and nothing that only one request tells.
fn told(messenger: CrewMessenger) -> CrewMessengerReply {
    CrewMessengerReply {
        messenger,
        code: None,
        key_left: false,
        goes_on: false,
    }
}

fn done(id: String, reply: CrewMessengerReply) -> WsReply {
    WsReply::ok(id, Some(json!(reply)))
}

fn not_offered(id: String) -> WsReply {
    let message = "Writing with the crew from a messenger is not available on this host";
    WsReply::err(id, WsErrorCode::Unsupported, message)
}

fn invalid(id: String, message: &str) -> WsReply {
    WsReply::err_with_code(id, "VALIDATION_ERROR", message)
}

fn refusal(id: String, why: Refused) -> WsReply {
    info!("[crew-messenger] refused: {why:?}");
    let (code, message) = match why {
        Refused::NotAKey => ("VALIDATION_ERROR", "there is no whole key in it"),
        Refused::WrongKey => (
            "CREW_MESSENGER_KEY_REFUSED",
            "the messenger does not know this key",
        ),
        Refused::InUse => (
            "CREW_MESSENGER_IN_USE",
            "another service already uses this contact",
        ),
        Refused::NoLine => (
            "CREW_MESSENGER_NO_LINE",
            "the messenger could not be asked right now",
        ),
        Refused::NotConnected => ("CREW_MESSENGER_NOT_CONNECTED", "nothing is connected"),
        Refused::NoKey => (
            "CREW_MESSENGER_NO_KEY",
            "the key that was kept cannot be read",
        ),
        Refused::Unavailable => (
            "CREW_MESSENGER_UNAVAILABLE",
            "the records of the messenger cannot be read",
        ),
        Refused::NotSaved => ("CREW_WRITE_FAILED", "it could not be saved"),
        Refused::Policy(policy) => match policy_refusal(policy) {
            Some(refused) => refused,
            None => return WsReply::err(id, WsErrorCode::Forbidden, "not allowed on this host"),
        },
    };
    WsReply::err_with_code(id, code, message)
}

#[cfg(test)]
#[path = "crew_messenger_tests.rs"]
mod tests;
