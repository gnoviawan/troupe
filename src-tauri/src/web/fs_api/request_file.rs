//! `GET /fs/request-file`: the bytes of a file that a waiting crew request would
//! send (`crate::crew::requests`). It is asked for by the ids of the request and
//! the file, never by a path, and what is served is the host's own copy.

use axum::extract::{rejection::QueryRejection, Query};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use serde::Deserialize;

use super::media_raw::{raw_permits, refuse, served, window_of};
use crate::crew::CrewStore;
use crate::media_bytes::{read_stored_window, MediaErrorCode, MediaReadError, MediaWindow};

/// `offset` and `length` work as in `GET /fs/raw`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RequestFileQuery {
    /// The id of the request.
    pub request: String,
    /// The id of the file, as the request names it while it waits.
    pub file: String,
    pub offset: Option<u64>,
    pub length: Option<u64>,
}

pub async fn request_file(query: Result<Query<RequestFileQuery>, QueryRejection>) -> Response {
    let failed = |code, says| refuse("a request's file", MediaReadError::new(code, says));
    let Ok(Query(query)) = query else {
        return failed(MediaErrorCode::InvalidPath, "want `request` and `file`");
    };
    let Ok(permit) = raw_permits().acquire_owned().await else {
        return failed(MediaErrorCode::ReadError, "media reads are shut down");
    };
    let crew = crate::crew::installed();
    let read = tokio::task::spawn_blocking(move || {
        let crew = crew.ok_or_else(not_found)?;
        read(&crew, &query)
    });
    let Ok(read) = read.await else {
        return failed(MediaErrorCode::ReadError, "read task failed");
    };
    match read {
        Ok(window) => {
            let is_picture = window.mime.starts_with("image/");
            let mut response = served(window, permit);
            if !is_picture {
                response.headers_mut().insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            response
        }
        Err(error) => refuse("a request's file", error),
    }
}

fn not_found() -> MediaReadError {
    MediaReadError::new(MediaErrorCode::NotFound, "file not found")
}

fn read(crew: &CrewStore, query: &RequestFileQuery) -> Result<MediaWindow, MediaReadError> {
    let (offset, length) = window_of(query.offset, query.length)?.unwrap_or((0, u64::MAX));
    let copy = crew.requests.file_of(&query.request, &query.file);
    let copy = copy.ok_or_else(not_found)?;
    read_stored_window(&copy.path(), copy.mime, offset, length)
}

#[cfg(test)]
#[path = "request_file_tests.rs"]
mod tests;
