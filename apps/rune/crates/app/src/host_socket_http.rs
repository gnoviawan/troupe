//! Workspace HTTP carried inside the `/ws` link (`http.invoke`): React's `ipc/http-bridge.ts`.
//!
//! A Troupe Connect relay to an end-to-end-encrypted-only computer refuses plaintext HTTP, and
//! `host_plaintext` never sends workspace HTTP (paths, queries, file bodies) to a relay that has
//! not shown it forwards plaintext. Only the `/ws` and `/terminal/ws` channels are encrypted end
//! to end, so a request the gate keeps off the relay goes here instead: the computer replays it
//! through its own HTTP router with this socket's device attached and answers the route's
//! response, which is read exactly like an HTTP reply. The computer serves file, git, worktree,
//! project, search and GitHub routes; anything else keeps the gate's refusal. A streamed
//! (NDJSON) reply arrives whole, once the route finishes.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use client::CallId;
use client::http::{HttpError, HttpRequest, NdjsonLines, is_ndjson, parse_body, stream_result};
use client::ws::Output;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{HttpInvokeReply, WsError, http_invoke_path_allowed};

use crate::host::{Fetch, Fetched, MediaFetched, Streamed};
use crate::host_plaintext::{GatedHost, Held, e2ee_only_refusal};

/// Call handles of bridged requests: far above the app's own (`sync::next_call`), so a reply
/// is recognized here and never reaches the app.
pub(crate) const SOCKET_CALLS: CallId = 1 << 61;

/// What a bridged call answers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Bridged {
    Request(Fetch),
    Stream(Fetch),
    /// A `GET /fs/raw` of this path.
    Media(String),
}

/// A bridged reply, ready for the host's queues.
#[derive(Debug, PartialEq)]
pub(crate) enum Delivered {
    Fetched(Fetched),
    Media(MediaFetched),
    /// The frames before the outcome, then the outcome.
    Stream(Vec<Streamed>, Fetched),
}

/// Bridged replies by the host queue each joins. A stream's frames go to `streamed` and its
/// outcome to `fetched`, which the app reads after the frames, as over HTTP.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct SocketReplies {
    pub(crate) fetched: Vec<Fetched>,
    pub(crate) media: Vec<MediaFetched>,
    pub(crate) streamed: Vec<Streamed>,
}

impl SocketReplies {
    fn push(&mut self, delivered: Delivered) {
        match delivered {
            Delivered::Fetched(fetched) => self.fetched.push(fetched),
            Delivered::Media(media) => self.media.push(media),
            Delivered::Stream(frames, outcome) => {
                self.streamed.extend(frames);
                self.fetched.push(outcome);
            }
        }
    }
}

/// The bridged calls still waiting for their reply.
#[derive(Debug)]
pub(crate) struct SocketHttp {
    next: CallId,
    pending: HashMap<CallId, Bridged>,
}

impl Default for SocketHttp {
    fn default() -> Self {
        Self {
            next: SOCKET_CALLS,
            pending: HashMap::new(),
        }
    }
}

impl SocketHttp {
    fn start(&mut self, bridged: Bridged) -> CallId {
        self.next += 1;
        self.pending.insert(self.next, bridged);
        self.next
    }

    /// Take the bridged replies out of `outputs`; the rest go on to the app.
    pub(crate) fn intercept(&mut self, outputs: Vec<Output>) -> (Vec<Output>, SocketReplies) {
        let mut replies = SocketReplies::default();
        if self.pending.is_empty() {
            return (outputs, replies);
        }
        let rest = outputs
            .into_iter()
            .filter_map(|output| match output {
                Output::Reply { call, result } if self.pending.contains_key(&call) => {
                    if let Some(bridged) = self.pending.remove(&call) {
                        replies.push(deliver(bridged, result));
                    }
                    None
                }
                other => Some(other),
            })
            .collect();
        (rest, replies)
    }
}

/// The `http.invoke` payload for `request`, `None` for a route the computer does not carry.
pub(crate) fn request_payload(request: &HttpRequest) -> Option<Value> {
    if !http_invoke_path_allowed(&request.path) {
        return None;
    }
    let mut headers = Map::new();
    headers.insert("accept".into(), json!("application/x-ndjson, application/json"));
    let mut payload = json!({ "method": request.method.as_str(), "path": request.path });
    if let Some(body) = &request.body {
        headers.insert("content-type".into(), json!("application/json"));
        payload["bodyB64"] = json!(B64.encode(body.to_string()));
    }
    if let Some(id) = &request.command_id {
        headers.insert("x-command-id".into(), json!(id));
    }
    payload["headers"] = Value::Object(headers);
    Some(payload)
}

/// Send `held` through `http.invoke` instead of refusing it. Hands it back when it cannot go:
/// a route the computer does not carry, a web image, or no live link.
pub(crate) fn bridge<H: GatedHost>(host: &mut H, held: Held) -> Option<Held> {
    let (payload, bridged) = match &held {
        Held::Request(request, tag) => (request_payload(request), Bridged::Request(tag.clone())),
        Held::Stream(request, tag) => (request_payload(request), Bridged::Stream(tag.clone())),
        Held::Media(path) => (
            request_payload(&HttpRequest::get(&crate::host::raw_path(path))),
            Bridged::Media(path.clone()),
        ),
        Held::WebImage(_) => (None, Bridged::Media(String::new())),
    };
    let Some(payload) = payload else {
        return Some(held);
    };
    let route = payload["path"].as_str().unwrap_or_default().split('?').next().unwrap_or_default().to_owned();
    let Some(socket) = host.socket_http() else {
        return Some(held);
    };
    let call = socket.start(bridged);
    log::info!("[app] sending {route} over the encrypted /ws link instead of the relay");
    host.send_socket_call(call, payload);
    None
}

/// What a socket-level failure reads as: the computer cannot carry the route (an older
/// computer, or one that serves no HTTP router) keeps the gate's refusal; a lost link is a
/// network error, so a ledgered write is resent under its command id.
fn socket_error(error: WsError) -> HttpError {
    let refused = |status: u16| HttpError::Refused {
        status,
        code: error.code.clone(),
        message: error.message.clone(),
    };
    match error.code.as_str() {
        "HTTP_INVOKE_ROUTE_REFUSED" | "HTTP_INVOKE_UNAVAILABLE" | "not_implemented" | "unsupported" => {
            e2ee_only_refusal()
        }
        "HTTP_INVOKE_TOO_LARGE" => refused(413),
        "HTTP_INVOKE_TIMED_OUT" => refused(504),
        "HTTP_INVOKE_INVALID" => refused(400),
        "DEVICE_REVOKED" | "DEVICE_REJECTED" | "DEVICE_PENDING" | "unauthorized" => refused(401),
        "closed" | "timeout" | "encode_failed" | "bad_reply" => {
            log::warn!("[app] a workspace request over the /ws link was lost: {}", error.code);
            HttpError::Network(format!("the encrypted connection dropped ({})", error.code))
        }
        _ => refused(502),
    }
}

/// The route's status, content type and body.
fn reply_body(result: Result<Option<Value>, WsError>) -> Result<(u16, String, Vec<u8>), HttpError> {
    let value = result.map_err(socket_error)?.unwrap_or(Value::Null);
    let reply: HttpInvokeReply = serde_json::from_value(value)
        .map_err(|e| HttpError::Network(format!("unreadable http.invoke reply: {e}")))?;
    let body = B64
        .decode(reply.body_b64.as_bytes())
        .map_err(|e| HttpError::Network(format!("unreadable http.invoke body: {e}")))?;
    let content_type = reply.headers.get("content-type").cloned().unwrap_or_default();
    Ok((reply.status, content_type, body))
}

fn deliver(bridged: Bridged, result: Result<Option<Value>, WsError>) -> Delivered {
    let reply = reply_body(result);
    match bridged {
        Bridged::Request(tag) => {
            let result = reply.and_then(|(status, _, body)| parse_body(status, &body));
            Delivered::Fetched((tag, result))
        }
        Bridged::Media(path) => {
            let result = reply.and_then(|(status, _, body)| {
                if (200..300).contains(&status) {
                    return Ok(body);
                }
                match parse_body(status, &body) {
                    Err(error) => Err(error),
                    Ok(_) => Err(HttpError::Network(format!("HTTP {status}"))),
                }
            });
            Delivered::Media((path, result))
        }
        Bridged::Stream(tag) => match reply {
            Err(error) => Delivered::Stream(Vec::new(), (tag, Err(error))),
            Ok((status, content_type, body)) if !is_ndjson(&content_type) => {
                Delivered::Stream(Vec::new(), (tag, parse_body(status, &body)))
            }
            Ok((_, _, body)) => {
                let mut lines = NdjsonLines::default();
                let mut frames = lines.push(&body);
                frames.extend(lines.finish());
                let mut outcome = None;
                let mut streamed = Vec::new();
                for frame in frames {
                    match stream_result(&frame) {
                        Some(result) => outcome = Some(result),
                        None => streamed.push((tag.clone(), frame)),
                    }
                }
                let outcome = outcome
                    .unwrap_or_else(|| Err(HttpError::Network("the stream ended without a result".into())));
                Delivered::Stream(streamed, (tag, outcome))
            }
        },
    }
}

#[cfg(test)]
#[path = "host_socket_http_tests.rs"]
mod tests;
