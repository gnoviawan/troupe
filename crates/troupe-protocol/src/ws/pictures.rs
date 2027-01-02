//! A member's own picture: the two requests that store one and read it again.
//! A member carries only its mark, as `picture`.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Payload of `crew_picture_add`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPictureAddPayload {
    /// The picture as base64: a PNG, as wide as it is high.
    pub data: String,
}

/// The reply to `crew_picture_add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPictureAdded {
    /// The mark of the stored picture, for `picture` of a member: the SHA-256
    /// of its bytes, in lowercase hex.
    pub picture: String,
}

/// Payload of `crew_picture_get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPictureGetPayload {
    /// The mark that a member carries as `picture`.
    pub picture: String,
}

/// The reply to `crew_picture_get`. What a mark stands for never changes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPicture {
    pub picture: String,
    /// The PNG as base64, written by the host from the pixels alone.
    pub data: String,
}

impl fmt::Debug for CrewPictureAddPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewPictureAddPayload")
            .field("characters", &self.data.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for CrewPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewPicture")
            .field("picture", &self.picture)
            .field("characters", &self.data.len())
            .finish_non_exhaustive()
    }
}
