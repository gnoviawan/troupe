//! `GET /chat/image?url=` — the web client's picture fetch (#2468).
//!
//! The browser asks the server, which fetches the https image from a public host and returns
//! the bytes. The page's `fetch` stays same-origin, so an image host that sends no CORS
//! headers still shows.

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::Query;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::chat_image::{self, Refuse};

/// The same sandbox as `/fs/raw` (`RAW_CSP`). An SVG opened as a top-level document must not
/// run script on the server origin. The chat client only reads the bytes.
const IMAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ImageQuery {
    /// The `https:` address of the picture.
    pub url: String,
}

pub async fn get_image(query: Result<Query<ImageQuery>, QueryRejection>) -> Response {
    let Some(url) = query
        .ok()
        .map(|Query(q)| q.url)
        .filter(|url| !url.is_empty())
    else {
        return (StatusCode::BAD_REQUEST, "missing image address").into_response();
    };
    match chat_image::load(&url).await {
        Ok(image) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, image.mime)
            .header(header::CACHE_CONTROL, "private, max-age=300")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CONTENT_SECURITY_POLICY, IMAGE_CSP)
            .body(Body::from(image.bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(
            Refuse::NotHttps
            | Refuse::Credentials
            | Refuse::NoHost
            | Refuse::Private
            | Refuse::NotImage,
        ) => StatusCode::BAD_REQUEST.into_response(),
        Err(Refuse::TooLarge) => StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(Refuse::Status(_) | Refuse::Network) => StatusCode::BAD_GATEWAY.into_response(),
    }
}
