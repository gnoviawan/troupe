//! `GET /fs/group-file`: the bytes of a file somebody sent to a group
//! (`crate::crew::rooms`). It is asked for by the ids of the group and the
//! file, never by a path, and only what a message of that group has is served.

use axum::extract::{rejection::QueryRejection, Query};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use serde::Deserialize;

use super::media_raw::{raw_permits, refuse, served, window_of};
use crate::crew::rooms::files::ANY_TYPE;
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::RoomsEngine;
use crate::media_bytes::{
    read_stored_window, MediaErrorCode, MediaKind, MediaReadError, MediaWindow, MEDIA_TYPES,
};

/// `offset` and `length` work as in `GET /fs/raw`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GroupFileQuery {
    /// The id of the group.
    pub group: String,
    /// The id of the file, as a message of the group names it.
    pub file: String,
    pub offset: Option<u64>,
    pub length: Option<u64>,
}

pub async fn group_file(query: Result<Query<GroupFileQuery>, QueryRejection>) -> Response {
    let Ok(Query(query)) = query else {
        return refuse(
            "",
            MediaReadError::new(MediaErrorCode::InvalidPath, "want `group` and `file`"),
        );
    };
    let Ok(permit) = raw_permits().acquire_owned().await else {
        return refuse(
            "",
            MediaReadError::new(MediaErrorCode::ReadError, "media reads are shut down"),
        );
    };
    let rooms = crate::crew::rooms::installed();
    let read = tokio::task::spawn_blocking(move || {
        let rooms = rooms.ok_or_else(not_found)?;
        read(&rooms, &query)
    })
    .await
    .unwrap_or_else(|_| {
        Err(MediaReadError::new(
            MediaErrorCode::ReadError,
            "read task failed",
        ))
    });
    match read {
        Ok(window) => {
            let is_picture = window.mime != ANY_TYPE;
            let mut response = served(window, permit);
            if !is_picture {
                // A page or a script somebody sent never opens on this origin.
                response.headers_mut().insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            response
        }
        Err(error) => refuse("a group's file", error),
    }
}

fn not_found() -> MediaReadError {
    MediaReadError::new(MediaErrorCode::NotFound, "file not found")
}

fn read(rooms: &RoomsEngine, query: &GroupFileQuery) -> Result<MediaWindow, MediaReadError> {
    let (offset, length) = window_of(query.offset, query.length)?.unwrap_or((0, u64::MAX));
    let failed = |_: RoomError| {
        MediaReadError::new(MediaErrorCode::ReadError, "the file could not be looked up")
    };
    let file = rooms
        .store()
        .sent_file(&query.group, &query.file)
        .map_err(|error| failed(error.into()))?
        .ok_or_else(not_found)?;
    let path = rooms
        .store()
        .files()
        .path(&file.id)
        .map_err(|_| not_found())?;
    read_stored_window(&path, picture_type(&file.mime_type), offset, length)
}

/// The type the bytes are served as: that of a picture, which the host read from
/// the bytes, and nothing else, because the rest is what a client said.
fn picture_type(stored: &str) -> &'static str {
    MEDIA_TYPES
        .iter()
        .find(|(_, kind, mime)| *kind == MediaKind::Image && *mime == stored)
        .map_or(ANY_TYPE, |(_, _, mime)| *mime)
}

#[cfg(test)]
#[path = "group_file_tests.rs"]
mod tests;
