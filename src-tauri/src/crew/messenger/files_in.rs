//! The files of messages: fetched whole, and put into the home folder of the
//! teammate they are for, in `phone/`. What the messenger says of a file is only
//! a hint, as with a file of a group (`crate::crew::rooms::files`).

use std::io;

use agent_client_protocol::schema::v1::{ContentBlock, ImageContent};
use base64::Engine as _;
use sha2::{Digest as _, Sha256};

use super::{Courier, Failed, FileCame, NotTaken};
use crate::crew::rooms::files::{
    clean_name, put_in, shown_to_agents, type_of, RoomFile, MAX_FILE_BYTES,
};
use crate::crew::rooms::text::{files_block, names_line, Given};
use crate::crew::{CrewStore, MemberId};

/// Where they are, below the home of a teammate.
const FOLDER: &str = "phone";

/// A file that is here whole.
pub(super) struct Fetched {
    pub file: RoomFile,
    pub bytes: Vec<u8>,
}

/// Why one is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Missing {
    TooBig,
    /// The messenger does not have it any more, or never gives it.
    Gone,
    /// It may work later.
    NoLine,
}

/// Fetches `came`. `name` is what it is known by here, the same each time.
pub(super) async fn fetch(
    courier: &dyn Courier,
    came: &FileCame,
    name: &str,
) -> Result<Fetched, Missing> {
    if came.bytes.is_some_and(|size| size > MAX_FILE_BYTES as u64) {
        return Err(Missing::TooBig);
    }
    let bytes = courier.fetch_file(&came.file, MAX_FILE_BYTES as u64).await;
    let bytes = bytes.map_err(|failed| match failed {
        Failed::NotTaken(NotTaken::TooBig | NotTaken::TooLong) => Missing::TooBig,
        Failed::NotTaken(_) => Missing::Gone,
        _ => Missing::NoLine,
    })?;
    let mime_type = type_of(&bytes, came.claimed_type.as_deref().unwrap_or_default());
    let file = RoomFile {
        id: id_of(name),
        name: match &came.name {
            Some(name) => clean_name(name),
            None => name_of_type(&mime_type).to_string(),
        },
        size: bytes.len() as u64,
        mime_type,
    };
    Ok(Fetched { file, bytes })
}

/// An id made of `name`, so that a file that is fetched again is the same one.
fn id_of(name: &str) -> String {
    let hash = Sha256::digest(name.as_bytes());
    let mut id = [0_u8; 16];
    id.copy_from_slice(&hash[..16]);
    uuid::Uuid::from_bytes(id).to_string()
}

/// A picture has no name in a messenger.
fn name_of_type(mime_type: &str) -> &'static str {
    match mime_type {
        "image/jpeg" => "picture.jpg",
        "image/png" => "picture.png",
        "image/webp" => "picture.webp",
        "image/gif" => "picture.gif",
        _ => "file",
    }
}

/// What a turn brings for its files.
#[derive(Default)]
pub(super) struct Brought {
    /// Their names, for the transcript.
    pub names: String,
    /// The hidden block for the agent.
    pub block: String,
    /// For an agent that takes pictures.
    pub pictures: Vec<ContentBlock>,
}

/// Puts `files` into the home of `member`. One that cannot be put there is named
/// without a path. It writes to the disk.
pub(super) fn bring(crew: &CrewStore, member: &MemberId, files: &[Fetched]) -> Brought {
    if files.is_empty() {
        return Brought::default();
    }
    let known: Vec<RoomFile> = files.iter().map(|fetched| fetched.file.clone()).collect();
    let shown = shown_to_agents(&known);
    let mut brought = Brought {
        names: names_line(&known),
        ..Brought::default()
    };
    let mut given = Vec::with_capacity(files.len());
    for Fetched { file, bytes } in files {
        let is_shown = shown.contains(file.id.as_str());
        if is_shown {
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            let picture = ImageContent::new(data, file.mime_type.clone());
            brought.pictures.push(ContentBlock::Image(picture));
        }
        let name = file.copy_name();
        let put = put(crew, member, &name, bytes);
        if let Err(error) = &put {
            let kind = error.kind();
            log::warn!("[crew-messenger] {member} did not get a file: {kind:?}");
        }
        given.push(Given {
            file: file.clone(),
            path: put.is_ok().then(|| format!("{FOLDER}/{name}")),
            is_too_large: file.is_for_agents() && !is_shown,
        });
    }
    brought.block = files_block(&given, &[], 0);
    brought
}

fn put(crew: &CrewStore, member: &MemberId, name: &str, bytes: &[u8]) -> io::Result<()> {
    // The folder is made when it is missing, so not for somebody who was let go.
    if crew.state().member(member.as_str()).is_none() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let home = crew.homes().checked_home(member)?;
    put_in(&home, &[FOLDER], name, bytes)
}
