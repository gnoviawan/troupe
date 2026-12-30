//! Outbound WebSocket dialing (plain or rustls) for the Connect relay.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    tungstenite::{client::IntoClientRequest, http::HeaderValue},
    WebSocketStream,
};

pub(crate) enum MaybeTls {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for MaybeTls {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for MaybeTls {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_flush(cx),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Self::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

fn tls_connector() -> &'static tokio_rustls::TlsConnector {
    static CONNECTOR: OnceLock<tokio_rustls::TlsConnector> = OnceLock::new();
    CONNECTOR.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS 1.2/1.3 supported")
            .with_root_certificates(roots)
            .with_no_client_auth();
        tokio_rustls::TlsConnector::from(Arc::new(cfg))
    })
}

/// Shared by the lookup of a host and all its addresses.
const TCP_DIAL_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IpFamily {
    V4,
    V6,
}

impl IpFamily {
    fn of(addr: &SocketAddr) -> Self {
        if addr.is_ipv4() {
            Self::V4
        } else {
            Self::V6
        }
    }
}

impl std::fmt::Display for IpFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::V4 => "IPv4",
            Self::V6 => "IPv6",
        })
    }
}

/// The IP family of one connection. A network path can stop for one family while the other one works, and the
/// resolver gives the same order every time. So the dial after a loss needs to know what the lost connection used.
#[derive(Default)]
pub(crate) struct DialRoute {
    /// Dialed last.
    pub(crate) avoid: Option<IpFamily>,
    /// Set once TCP is connected, even if TLS or the upgrade fails after that.
    pub(crate) used: OnceLock<IpFamily>,
}

impl DialRoute {
    /// What the next dial avoids after this connection failed or was lost.
    pub(crate) fn lost_on(&self) -> Option<IpFamily> {
        self.used.get().copied().or(self.avoid)
    }
}

/// Connects to the first address that answers. Each address gets an equal share of the time that is left, so one
/// that never answers leaves time for the others.
async fn dial(
    mut addrs: Vec<SocketAddr>,
    avoid: Option<IpFamily>,
    limit: Duration,
) -> Result<(TcpStream, IpFamily), String> {
    addrs.sort_by_key(|addr| Some(IpFamily::of(addr)) == avoid);
    let end = tokio::time::Instant::now() + limit;
    let mut failure = "ws host has no address".to_string();
    for (at, addr) in addrs.iter().enumerate() {
        let left = end.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left / (addrs.len() - at) as u32, TcpStream::connect(addr)).await {
            Ok(Ok(tcp)) => return Ok((tcp, IpFamily::of(addr))),
            Ok(Err(e)) => failure = format!("ws tcp connect failed: {e}"),
            Err(_) => failure = "ws tcp connect timed out".to_string(),
        }
    }
    Err(failure)
}

pub(crate) async fn connect_ws(
    ws_url: &str,
    extra_headers: &[(&'static str, &str)],
    route: &DialRoute,
) -> Result<WebSocketStream<MaybeTls>, String> {
    let parsed = url::Url::parse(ws_url).map_err(|e| format!("invalid ws url: {e}"))?;
    let raw_host = parsed.host_str().ok_or_else(|| "missing host in ws url".to_string())?;
    let dial_host = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host)
        .to_string();
    let is_tls = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        s => return Err(format!("unsupported ws scheme: {s}")),
    };
    let port = parsed.port().unwrap_or(if is_tls { 443 } else { 80 });

    let started = tokio::time::Instant::now();
    let addrs = tokio::time::timeout(TCP_DIAL_LIMIT, tokio::net::lookup_host((dial_host.as_str(), port)))
        .await
        .map_err(|_| "ws host lookup timed out".to_string())?
        .map_err(|e| format!("ws host lookup failed: {e}"))?
        .collect();
    let left = TCP_DIAL_LIMIT.saturating_sub(started.elapsed());
    let (tcp, family) = dial(addrs, route.avoid, left).await?;
    let _ = route.used.set(family);
    let _ = tcp.set_nodelay(true);

    let stream = if is_tls {
        let server_name = rustls_pki_types::ServerName::try_from(dial_host)
            .map_err(|_| "invalid TLS server name".to_string())?;
        let tls = tokio::time::timeout(Duration::from_secs(10), tls_connector().connect(server_name, tcp))
            .await
            .map_err(|_| "ws TLS handshake timed out".to_string())?
            .map_err(|e| format!("ws TLS handshake failed: {e}"))?;
        MaybeTls::Tls(Box::new(tls))
    } else {
        MaybeTls::Plain(tcp)
    };

    let mut req = ws_url.into_client_request().map_err(|e| format!("ws request build failed: {e}"))?;
    for (k, v) in extra_headers {
        let hv = HeaderValue::from_str(v).map_err(|_| "invalid ws header value".to_string())?;
        req.headers_mut().insert(*k, hv);
    }

    let (ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::client_async(req, stream))
        .await
        .map_err(|_| "ws upgrade timed out".to_string())?
        .map_err(|e| format!("ws upgrade failed: {e}"))?;
    Ok(ws)
}

#[cfg(test)]
#[path = "connect_relay_ws_tests.rs"]
mod tests;
