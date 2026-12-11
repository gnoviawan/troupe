//! Outbound WebSocket dialing (plain or rustls) for the Connect relay.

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

pub(crate) async fn connect_ws(
    ws_url: &str,
    extra_headers: &[(&'static str, &str)],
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

    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect((dial_host.as_str(), port)))
        .await
        .map_err(|_| "ws tcp connect timed out".to_string())?
        .map_err(|e| format!("ws tcp connect failed: {e}"))?;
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
