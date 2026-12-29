use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    extract::{rejection::QueryRejection, Query},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::resolve_request_path;
use crate::media_bytes::{
    check_requested_type, log_name, read_media, read_media_window, MediaErrorCode, MediaReadError,
    MediaSizeLimit, MediaWindow,
};

/// Each response holds a whole file (up to 100 MiB) in memory, so at most this
/// many are read or sent at once; further requests wait for a slot.
const MAX_CONCURRENT_RAW: usize = 4;
const CHUNK_BYTES: usize = 256 * 1024;
/// A client that stops reading frees its slot after this, so stalled
/// connections cannot block `/fs/raw` indefinitely.
const SLOT_DEADLINE: Duration = Duration::from_secs(120);

pub(super) fn raw_permits() -> Arc<Semaphore> {
    static PERMITS: OnceLock<Arc<Semaphore>> = OnceLock::new();
    PERMITS
        .get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_RAW)))
        .clone()
}

/// The sandbox CSP keeps an SVG opened as a top-level document from running
/// script against the server origin.
const RAW_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

/// `GET /fs/raw` query. `offset` and `length` together ask for one byte window,
/// so a client behind a size-capped carrier (the Connect relay, `http.invoke`)
/// can read a large file in pieces.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RawQuery {
    pub path: String,
    pub offset: Option<u64>,
    pub length: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
struct ByteWindow {
    offset: u64,
    length: u64,
}

impl RawQuery {
    fn window(&self) -> Result<Option<ByteWindow>, MediaReadError> {
        let window = window_of(self.offset, self.length)?;
        Ok(window.map(|(offset, length)| ByteWindow { offset, length }))
    }
}

/// The byte window a query asks for as its offset and length, `None` for the
/// whole file.
pub(super) fn window_of(
    offset: Option<u64>,
    length: Option<u64>,
) -> Result<Option<(u64, u64)>, MediaReadError> {
    match (offset, length) {
        (None, None) => Ok(None),
        (Some(offset), Some(length)) if length > 0 => Ok(Some((offset, length))),
        _ => Err(MediaReadError::new(
            MediaErrorCode::InvalidPath,
            "`offset` and `length` go together, and `length` must be positive",
        )),
    }
}

pub async fn raw(query: Result<Query<RawQuery>, QueryRejection>) -> Response {
    let Some(q) = query.ok().map(|Query(q)| q).filter(|q| !q.path.is_empty()) else {
        return refuse(
            "",
            MediaReadError::new(
                MediaErrorCode::InvalidPath,
                "missing or invalid `path` query parameter",
            ),
        );
    };
    let name = log_name(Path::new(&q.path));
    let window = match q.window() {
        Ok(window) => window,
        Err(err) => return refuse(&name, err),
    };
    let Ok(permit) = raw_permits().acquire_owned().await else {
        return refuse(
            &name,
            MediaReadError::new(MediaErrorCode::ReadError, "media reads are shut down"),
        );
    };
    let result = match resolve_request_path(Path::new(&q.path)) {
        Ok(path) => match check_requested_type(Path::new(&q.path), &path) {
            Ok(()) => read_blocking(path, window).await,
            Err(err) => Err(err),
        },
        Err((message, code)) => Err(MediaReadError::new(
            if code == "PATH_TRAVERSAL" {
                MediaErrorCode::PathTraversal
            } else {
                MediaErrorCode::ReadError
            },
            message,
        )),
    };
    match result {
        Ok(media) => {
            tracing::debug!(
                target: "termul::web::fs_api",
                file = %name,
                offset = media.offset,
                len = media.bytes.len(),
                size = media.size,
                "fs/raw served"
            );
            served(media, permit)
        }
        Err(err) => refuse(&name, err),
    }
}

/// The whole file answers 200, a window inside it 206 with its `Content-Range`,
/// and a window past the end 416 with `Content-Range: bytes */<size>`.
pub(super) fn served(media: MediaWindow, permit: OwnedSemaphorePermit) -> Response {
    let len = media.bytes.len() as u64;
    let content_range = if media.offset == 0 && len == media.size {
        None
    } else if len == 0 {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [(header::CONTENT_RANGE, format!("bytes */{}", media.size))],
        )
            .into_response();
    } else {
        Some(format!(
            "bytes {}-{}/{}",
            media.offset,
            media.offset + len - 1,
            media.size
        ))
    };
    let mut resp = (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(media.mime)),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(RAW_CSP),
            ),
            (header::CONTENT_LENGTH, HeaderValue::from(len)),
        ],
        body_holding(hold_slot(permit, SLOT_DEADLINE), media.bytes),
    )
        .into_response();
    if let Some(range) = content_range {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(value) = HeaderValue::from_str(&range) {
            resp.headers_mut().insert(header::CONTENT_RANGE, value);
        }
    }
    resp
}

pub(super) fn refuse(name: &str, err: MediaReadError) -> Response {
    tracing::warn!(
        target: "termul::web::fs_api",
        file = %name,
        code = err.code.as_str(),
        "fs/raw refused"
    );
    (status_for(err.code), Json(RawFailure::from(err))).into_response()
}

/// Holds a read slot until it is dropped or `deadline` passes, whichever is
/// first. The deadline runs on its own task, so it fires even while the body
/// is not being polled.
struct SlotGuard(Arc<Mutex<Option<OwnedSemaphorePermit>>>);

impl Drop for SlotGuard {
    fn drop(&mut self) {
        release(&self.0);
    }
}

fn release(slot: &Mutex<Option<OwnedSemaphorePermit>>) {
    drop(slot.lock().unwrap_or_else(|e| e.into_inner()).take());
}

fn hold_slot(permit: OwnedSemaphorePermit, deadline: Duration) -> SlotGuard {
    let slot = Arc::new(Mutex::new(Some(permit)));
    let expiring = Arc::downgrade(&slot);
    tokio::spawn(async move {
        tokio::time::sleep(deadline).await;
        if let Some(slot) = expiring.upgrade() {
            release(&slot);
        }
    });
    SlotGuard(slot)
}

/// Streams `bytes` in chunks and keeps `slot` until the last chunk is sent or
/// the body is dropped.
fn body_holding(slot: SlotGuard, bytes: Vec<u8>) -> Body {
    let bytes = Bytes::from(bytes);
    let stream = futures::stream::unfold((bytes, slot), |(rest, slot)| async move {
        if rest.is_empty() {
            return None;
        }
        let mut rest = rest;
        let chunk = rest.split_to(rest.len().min(CHUNK_BYTES));
        Some((Ok::<_, std::convert::Infallible>(chunk), (rest, slot)))
    });
    // Fuse the stream: the HTTP stack polls once more after the stream
    // returns `None`, and an unfused `unfold` panics on that poll.
    Body::from_stream(stream.fuse())
}

/// The `IpcBody` failure shape plus the `FILE_TOO_LARGE` size and limit.
#[derive(Serialize)]
struct RawFailure {
    success: bool,
    error: String,
    code: MediaErrorCode,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    too_large: Option<MediaSizeLimit>,
}

impl From<MediaReadError> for RawFailure {
    fn from(err: MediaReadError) -> Self {
        Self {
            success: false,
            error: err.message,
            code: err.code,
            too_large: err.too_large,
        }
    }
}

async fn read_blocking(
    path: PathBuf,
    window: Option<ByteWindow>,
) -> Result<MediaWindow, MediaReadError> {
    tokio::task::spawn_blocking(move || match window {
        None => read_media(&path).map(|media| MediaWindow {
            size: media.bytes.len() as u64,
            bytes: media.bytes,
            mime: media.mime,
            offset: 0,
        }),
        Some(ByteWindow { offset, length }) => read_media_window(&path, offset, length),
    })
    .await
    .unwrap_or_else(|e| {
        Err(MediaReadError::new(
            MediaErrorCode::ReadError,
            format!("read task failed: {e}"),
        ))
    })
}

fn status_for(code: MediaErrorCode) -> StatusCode {
    match code {
        MediaErrorCode::PathTraversal | MediaErrorCode::InvalidPath => StatusCode::BAD_REQUEST,
        MediaErrorCode::NotFound => StatusCode::NOT_FOUND,
        MediaErrorCode::NotAFile => StatusCode::UNPROCESSABLE_ENTITY,
        MediaErrorCode::FileTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        MediaErrorCode::UnsupportedMedia => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        MediaErrorCode::ReadError => StatusCode::INTERNAL_SERVER_ERROR,
        MediaErrorCode::CrewFileChanged => StatusCode::CONFLICT,
        MediaErrorCode::CrewFileAway => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[cfg(test)]
#[path = "media_raw_body_props_tests.rs"]
mod body_props_tests;
#[cfg(test)]
#[path = "media_raw_tests.rs"]
mod tests;
