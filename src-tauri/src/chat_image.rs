//! Fetch a chat image for the web client (`GET /chat/image`).
//!
//! The page cannot `fetch` a cross-origin picture that sends no CORS headers, and Rune needs
//! the bytes to draw it. The server fetches it instead. The address comes from chat text, so
//! it is untrusted: https only, no credentials, and only public addresses (the same guard as
//! link previews). The host of a refusal is logged; the address is not, because it may carry
//! a token.

use std::sync::OnceLock;
use std::time::Duration;

use futures_util::StreamExt;
use url::Url;

use crate::mcp_catalog::icon::{guarded_resolver, sniff, system_lookup, Policy, Refused};

/// The host's image cap (`MEDIA_MAX_BYTES.image`).
const MAX_BYTES: usize = 25 * 1024 * 1024;
const MAX_REDIRECTS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct ImageBytes {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refuse {
    NotHttps,
    Credentials,
    NoHost,
    Private,
    TooLarge,
    NotImage,
    Status(u16),
    Network,
}

impl std::fmt::Display for Refuse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotHttps => "only https images load",
            Self::Credentials => "the image address has credentials",
            Self::NoHost => "the image address has no host",
            Self::Private => "the image host is not a public address",
            Self::TooLarge => "the image is too large",
            Self::NotImage => "the response is not an image",
            Self::Status(_) => "the image host refused the request",
            Self::Network => "the image request failed",
        })
    }
}

/// Parse `raw` without connecting. A domain is accepted here; DNS is checked on the fetch.
pub(crate) fn parse(raw: &str) -> Result<Url, Refuse> {
    if raw.len() > 4096 {
        return Err(Refuse::NotHttps);
    }
    let url = Url::parse(raw.trim()).map_err(|_| Refuse::NotHttps)?;
    if url.scheme() != "https" {
        return Err(Refuse::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refuse::Credentials);
    }
    match Policy::PUBLIC_HTTPS.check(&url) {
        Ok(()) => Ok(url),
        Err(Refused::NoHost) => Err(Refuse::NoHost),
        Err(Refused::NonPublicAddress) => Err(Refuse::Private),
        Err(_) => Err(Refuse::NotHttps),
    }
}

fn client() -> Result<&'static reqwest::Client, Refuse> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let policy = Policy::PUBLIC_HTTPS;
            reqwest::Client::builder()
                .timeout(TIMEOUT)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                    if attempt.previous().len() >= MAX_REDIRECTS {
                        return attempt.error(Refused::TooManyRedirects);
                    }
                    match policy.check(attempt.url()) {
                        Ok(()) => attempt.follow(),
                        Err(refused) => attempt.error(refused),
                    }
                }))
                .dns_resolver(guarded_resolver(policy.allows, system_lookup()))
                .build()
                .ok()
        })
        .as_ref()
        .ok_or(Refuse::Network)
}

pub(crate) fn mime_of(bytes: &[u8], content_type: Option<&str>) -> Option<String> {
    if let Some(kind) = sniff(bytes) {
        return Some(kind.mime().to_owned());
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp".to_owned());
    }
    if bytes.starts_with(&[0, 0, 1, 0]) {
        return Some("image/x-icon".to_owned());
    }
    if bytes.len() >= 12
        && bytes[4..12]
            .windows(4)
            .any(|mark| mark == b"avif" || mark == b"avis")
    {
        return Some("image/avif".to_owned());
    }
    let declared = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    (declared.starts_with("image/") && declared != "image/svg+xml").then(|| declared.to_owned())
}

/// Fetch `raw`. Refuses a private address, a non-image and a body over the cap.
pub(crate) async fn load(raw: &str) -> Result<ImageBytes, Refuse> {
    let url = parse(raw)?;
    let host = url.host_str().unwrap_or("").to_owned();
    let response = client()?
        .get(url)
        .header(reqwest::header::ACCEPT, "image/*")
        .send()
        .await
        .map_err(|error| {
            tracing::info!(target: "termul::web::chat_image", host = %host, "chat image fetch failed");
            let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
            while let Some(current) = source {
                if current.downcast_ref::<Refused>().is_some() {
                    return Refuse::Private;
                }
                source = current.source();
            }
            Refuse::Network
        })?;
    if !response.status().is_success() {
        tracing::info!(target: "termul::web::chat_image", host = %host, status = response.status().as_u16(), "chat image fetch refused");
        return Err(Refuse::Status(response.status().as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BYTES as u64)
    {
        return Err(Refuse::TooLarge);
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Refuse::Network)?;
        if body.len().saturating_add(chunk.len()) > MAX_BYTES {
            return Err(Refuse::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    let Some(mime) = mime_of(&body, content_type.as_deref()) else {
        tracing::info!(target: "termul::web::chat_image", host = %host, "chat image was not an image");
        return Err(Refuse::NotImage);
    };
    tracing::info!(target: "termul::web::chat_image", host = %host, bytes = body.len(), "chat image fetched");
    Ok(ImageBytes { mime, bytes: body })
}

#[cfg(test)]
#[path = "chat_image_tests.rs"]
mod tests;
