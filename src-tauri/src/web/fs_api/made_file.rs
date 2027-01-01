//! `GET /fs/made-file`: the bytes of a file that stands under an answer of a
//! crew member (`crate::crew::made`). It is asked for by the id of its row and
//! the mark of its bytes, never by a path, and nothing but those bytes is served.

use axum::extract::{rejection::QueryRejection, Query};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use super::media_raw::{raw_permits, refuse, served, window_of};
use super::IpcBody;
use crate::crew::made::{hand_out, Handed, Wanted};
use crate::media_bytes::{MediaErrorCode, MediaReadError};

/// `offset` and `length` work as in `GET /fs/raw`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MadeFileQuery {
    /// The id of the row.
    pub id: String,
    /// Which bytes: the `mark` of the row or the item. Only the list of the files
    /// of a folder does without.
    pub mark: Option<String>,
    /// The number of a file in the list of a row that stands for many.
    pub item: Option<u32>,
    pub offset: Option<u64>,
    pub length: Option<u64>,
}

pub async fn made_file(query: Result<Query<MadeFileQuery>, QueryRejection>) -> Response {
    let failed = |error| refuse("a made file", error);
    let wanted = match query {
        Ok(Query(query)) => wanted(query),
        Err(_) => Err(MediaReadError::new(
            MediaErrorCode::InvalidPath,
            "want `id`",
        )),
    };
    let wanted = match wanted {
        Ok(wanted) => wanted,
        Err(error) => return failed(error),
    };
    let Ok(permit) = raw_permits().acquire_owned().await else {
        let says = "media reads are shut down";
        return failed(MediaReadError::new(MediaErrorCode::ReadError, says));
    };
    let Some(crew) = crate::crew::installed() else {
        return failed(MediaReadError::new(
            MediaErrorCode::NotFound,
            "file not found",
        ));
    };
    match hand_out(&crew, wanted).await {
        Ok(Handed::Items(items)) => {
            let list = Json(IpcBody::ok(items));
            ([(header::CACHE_CONTROL, "no-store")], list).into_response()
        }
        Ok(Handed::Bytes(window)) => {
            let is_shown = window.mime.starts_with("image/") || window.mime == "application/pdf";
            let mut response = served(window, permit);
            if !is_shown {
                // A page or a script never opens on this origin.
                response.headers_mut().insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            response
        }
        Err(error) => failed(error),
    }
}

fn wanted(query: MadeFileQuery) -> Result<Wanted, MediaReadError> {
    let (offset, length) = window_of(query.offset, query.length)?.unwrap_or((0, u64::MAX));
    Ok(Wanted {
        id: query.id,
        item: query.item,
        mark: query.mark,
        offset,
        length,
    })
}

#[cfg(test)]
#[path = "made_file_tests.rs"]
mod tests;
