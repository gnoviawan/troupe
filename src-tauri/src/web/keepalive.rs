//! WebSocket keepalive cadence shared by the server's browser-facing sockets.
//!
//! Browser WebSockets never send their own pings (the WebSocket API hides
//! ping/pong control frames from JavaScript), so the server must emit them.
//! Otherwise a socket goes silent while its client is idle, and NATs or
//! proxies with idle timeouts close the connection even though both ends are
//! healthy.

use std::time::Duration;

/// Keepalive Ping interval for server-owned WebSockets.
///
/// 20s is well under common idle timeouts (60-300s, including tunnel and
/// proxy hops) yet light enough not to spam a recovering link. `/ws` also
/// advertises this cadence in its runtime policy; `/terminal/ws` uses the
/// same wire keepalive so both socket kinds stay open behind the same proxy.
pub(crate) const PING_INTERVAL: Duration = Duration::from_secs(20);

/// Reusable Ping payload. It is opaque protocol data: browsers must echo it
/// in the Pong, but neither endpoint correlates the payload. Must stay under
/// 125 bytes per RFC 6455 control-frame limits.
pub(crate) const PING_PAYLOAD: &[u8] = b"keepalive";
