//! The contract between a socket machine and the backend that runs it.

use std::sync::Arc;

use rune_core::machine::{Attempt, Effects};

use crate::device::DeviceAuth;

/// Reads the host-local credential each time the `/ws` socket authenticates:
/// the Rune desktop app reads `<state dir>/host-local.token`, which a
/// `troupe-server --desktop` host writes fresh at every start. Never logged.
#[derive(Clone)]
pub struct HostLocalCredential(Arc<dyn Fn() -> Option<String> + Send + Sync>);

impl HostLocalCredential {
    pub fn new(read: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// The credential now; `None` when it cannot be read.
    #[must_use]
    pub fn read(&self) -> Option<String> {
        (self.0)().filter(|token| !token.is_empty())
    }
}

impl std::fmt::Debug for HostLocalCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostLocalCredential(..)")
    }
}

impl PartialEq for HostLocalCredential {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HostLocalCredential {}

/// The page fragment after `hostLocalToken` is taken out. `token` is a secret:
/// [`Debug`] redacts it, and `hash` no longer contains it.
#[derive(Clone, PartialEq, Eq)]
pub struct HostLocalFragment {
    pub token: Option<String>,
    /// The original fragment with the `hostLocalToken` parameter removed.
    /// Keeps a leading `#` when any other parameter remains.
    pub hash: String,
}

impl std::fmt::Debug for HostLocalFragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostLocalFragment")
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("hash", &self.hash)
            .finish()
    }
}

/// Take `hostLocalToken` out of a URL fragment (`#hostLocalToken=…` or mixed
/// with a route such as `#/c/<id>&hostLocalToken=…`). The returned hash is
/// safe to keep in app state and in the address bar. An empty value is
/// removed and yields no token.
#[must_use]
pub fn take_host_local_token(hash: &str) -> HostLocalFragment {
    let prefixed = hash.starts_with('#');
    let body = hash.strip_prefix('#').unwrap_or(hash);
    if !body.contains("hostLocalToken=") {
        return HostLocalFragment { token: None, hash: hash.to_owned() };
    }
    let mut token = None;
    let mut kept = Vec::new();
    for part in body.split('&') {
        if let Some(value) = part.strip_prefix("hostLocalToken=") {
            if token.is_none() {
                let decoded = decode_fragment_component(value);
                if !decoded.is_empty() {
                    token = Some(decoded);
                }
            }
            continue;
        }
        if !part.is_empty() {
            kept.push(part);
        }
    }
    let mut cleaned = kept.join("&");
    if prefixed && !cleaned.is_empty() {
        cleaned.insert(0, '#');
    }
    HostLocalFragment { token, hash: cleaned }
}

/// `application/x-www-form-urlencoded` component decoding, matching
/// `URLSearchParams`. A broken `%` sequence keeps the raw text so a credential
/// is not dropped.
fn decode_fragment_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            if at + 2 >= bytes.len() {
                return value.to_owned();
            }
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or("");
            let Some(byte) = u8::from_str_radix(hex, 16).ok() else {
                return value.to_owned();
            };
            out.push(byte);
            at += 3;
        } else if bytes[at] == b'+' {
            out.push(b' ');
            at += 1;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_owned())
}

/// Who the client is and where the host lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// `http://host:port` or `https://host:port`, no trailing slash.
    pub base_url: String,
    /// The host's web auth token; `None` when the host runs without one.
    pub token: Option<String>,
    /// Per install or browser profile. Not a credential.
    pub device_id: String,
    /// Per window or tab. Not a credential. Every `commandId` this client
    /// mints starts with it (see [`crate::ledger`]).
    pub client_instance_id: String,
    /// Random and fresh for each client built: it seeds the backoff jitter and
    /// is part of every `commandId`, so a client rebuilt for the same window
    /// never reuses an earlier client's ids.
    pub seed: u64,
    /// The host this config was built for, when the caller knows it (a saved host, a relay
    /// pairing, a Connect launch). Device challenges naming any other host are not signed
    /// ([`crate::host_pin`]). `None` signs for whichever host answers (first sign-in, launcher).
    pub expected_host_id: Option<String>,
    /// The host-local credential, for the desktop app's own server only.
    pub host_local: Option<HostLocalCredential>,
    /// The signed-device credential layer. `None` keeps legacy bearer-token behaviour.
    pub device: Option<DeviceAuth>,
}

impl Config {
    /// The socket URL for `path` (`/ws`, `/terminal/ws`).
    #[must_use]
    pub fn socket_url(&self, path: &str) -> String {
        let base = self.base_url.trim_end_matches('/');
        let base = if let Some(rest) = base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            base.to_owned()
        };
        format!("{base}{path}")
    }
}

/// The app's handle for one request it asked a machine to send. The app mints
/// it, so it can match the reply before the machine has said anything. A
/// handle still in use is refused with a `duplicate_call` reply.
pub type CallId = u64;

/// What happened to a socket the machine opened, tagged with the attempt that
/// opened it. An event for an attempt the machine no longer holds is stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketEvent {
    Opened(Attempt),
    Text(Attempt, String),
    /// Asynchronous browser WebCrypto signature result for [`Effect::Sign`].
    Signed {
        socket: Attempt,
        signature: Option<String>,
    },
    /// The socket closed or failed; `code` is the close code when there was one.
    Closed {
        socket: Attempt,
        code: Option<u16>,
    },
}

/// An input to a machine. `now` is seconds on any monotonic clock.
#[derive(Clone, Debug, PartialEq)]
pub enum Event<C> {
    /// Connect, and keep reconnecting until [`Event::Stop`].
    Start,
    /// Close the socket and stay down.
    Stop,
    Socket(SocketEvent),
    /// A [`Effect::WakeAt`] came due (or any later time).
    Tick,
    /// A request from the app.
    Command(C),
}

/// What a machine asks its backend to do, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect<O> {
    /// Open a socket to `url`; report it with `socket`.
    Open {
        socket: Attempt,
        url: String,
    },
    /// Write one text frame.
    Send {
        socket: Attempt,
        text: String,
    },
    /// Sign `transcript` with the browser WebCrypto device key for `public_spki`
    /// and report [`SocketEvent::Signed`] on `socket`.
    Sign {
        socket: Attempt,
        public_spki: String,
        transcript: String,
        /// Wait for the key's pending IndexedDB commit first: the payload enrolls a
        /// new key ([`crate::device::enrolls_new_key`]).
        await_commit: bool,
    },
    Close {
        socket: Attempt,
    },
    /// Step the machine with [`Event::Tick`] at this time.
    WakeAt(f64),
    /// Hand this to the app.
    Output(O),
}

/// A socket machine: [`crate::ws::WsClient`] or [`crate::terminal::TerminalClient`].
pub trait Machine {
    type Command;
    type Output;
    /// The socket path under the base URL.
    const PATH: &'static str;

    fn step(&mut self, event: Event<Self::Command>, now: f64) -> Effects<Effect<Self::Output>>;
}
