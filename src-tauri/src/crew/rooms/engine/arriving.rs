//! A file on its way to a group. It comes in parts, each in a request of its own
//! that waits for the answer to the one before: a frame with all of it would hold
//! up everything behind it for as long as the line needs, and over a relay that
//! ends the link. What a part brought stays, so a client that lost its link goes
//! on where the host is.
//!
//! The parts wait in the folder of the files, and what is known of them only in
//! memory: a host that starts begins without any. The bytes get their final name
//! before the row, so a file that has a row is whole, and bytes without one are
//! left of a host that stopped in between and go with its next start.
//!
//! Lock order: the list, then the store. Whoever holds one file may take the list,
//! so nobody waits for a file with the list held.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use parking_lot::Mutex;

use super::files::{invalid, waited_since, MAX_WAIT_MS};
use super::{now, RoomsEngine, ROUND};
use crate::crew::rooms::files::{clean_name, is_file_id, type_of, RoomFile, MAX_FILE_BYTES};
use crate::crew::rooms::model::RoomError;
use crate::crew::rooms::store::{GroupFile, Waits};
use crate::crew::{CrewError, CrewState};

/// The most one part may hold, in bytes. It divides by 3, so a client can cut the
/// base64 it has and need not encode anything again.
pub const MAX_PART_BYTES: usize = 524_286;
/// How long the host waits for the next part of a file.
const MAX_PAUSE_MS: i64 = 60 * 60 * 1000;
/// The most that waits for messages in one group, in files and in bytes. A client
/// brings the files of a message one after the other, at most 8 of 10 MB, so those
/// of a send that runs are its newest and fit well: the oldest go first, and it
/// would take 120 MB that other clients bring meanwhile to reach one of them.
const MAX_WAITING: usize = 64;
const MAX_WAITING_BYTES: u64 = 200 * 1024 * 1024;

/// A part of a file as a client sends it.
pub struct Upload<'a> {
    pub group: &'a str,
    /// Chosen by the client, so sending it twice stores it once.
    pub id: &'a str,
    pub name: &'a str,
    pub mime_type: &'a str,
    /// The bytes of the whole file.
    pub size: u64,
    /// Where the part begins.
    pub offset: u64,
    /// Base64.
    pub data: &'a str,
}

/// What the host has of a file after a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The bytes from the start. The client goes on from here.
    pub bytes: u64,
    /// The file, once all of it is here.
    pub file: Option<RoomFile>,
}

impl From<RoomFile> for Received {
    fn from(file: RoomFile) -> Self {
        Self {
            bytes: file.size,
            file: Some(file),
        }
    }
}

/// The files on their way, by id.
pub(super) type Arriving = Mutex<HashMap<String, Arc<Coming>>>;

/// A file of which something is still to come.
pub(super) struct Coming {
    group: String,
    size: u64,
    parts: Mutex<Parts>,
}

struct Parts {
    received: u64,
    /// When the last one came.
    at: i64,
    /// The file is whole or was given up. Whoever waited for it looks again.
    is_over: bool,
}

/// What is known of the id of a part.
enum Known {
    Whole(RoomFile),
    Coming(Arc<Coming>),
}

impl RoomsEngine {
    /// Keeps a part of a file for a message that is still to be sent to the
    /// group. One that is here already, or that leaves a gap, changes nothing.
    pub fn take_part(&self, upload: &Upload<'_>) -> Result<Received, RoomError> {
        self.crew.writable()?;
        if !self.is_open() {
            return Err(RoomError::Unavailable);
        }
        let crew = self.crew.state();
        let group = crew
            .group(upload.group)
            .ok_or_else(|| CrewError::UnknownGroup(upload.group.to_string()))?;
        if group.archived {
            return Err(RoomError::Archived);
        }
        let bytes = checked(upload)?;
        if !self.is_cleared(upload.group) {
            return Err(RoomError::Unavailable);
        }
        let coming = match self.known(upload)? {
            Known::Whole(file) => return Ok(file.into()),
            Known::Coming(coming) => coming,
        };

        // Another connection may be sending the same file.
        let mut parts = coming.parts.lock();
        if parts.is_over {
            let stored = self.store.file(upload.id)?;
            return Ok(stored.map_or(
                Received {
                    bytes: 0,
                    file: None,
                },
                |stored| stored.file.into(),
            ));
        }
        parts.at = now();
        let end = upload.offset + bytes.len() as u64;
        let is_next = upload.offset <= parts.received && parts.received < end;
        if is_next || upload.size == 0 {
            let had = usize::try_from(parts.received - upload.offset).unwrap_or(bytes.len());
            self.store
                .files()
                .write_part(upload.id, parts.received, &bytes[had..])
                .map_err(RoomError::Disk)?;
            parts.received = end;
        }
        if parts.received < upload.size {
            return Ok(Received {
                bytes: parts.received,
                file: None,
            });
        }

        let finished = self.finish(upload);
        if finished.is_err() {
            // It begins anew under the same id.
            self.forget_bytes(upload.id);
        }
        parts.is_over = true;
        self.arriving.lock().remove(upload.id);
        drop(parts);
        let file = finished?;
        log::info!(
            "[crew-rooms] took file {} for {} ({} bytes)",
            file.id,
            upload.group,
            file.size
        );
        self.keep_only_in_a_group(upload.group)?;
        Ok(file.into())
    }

    /// The file `upload` is a part of, which begins with it when it is new.
    fn known(&self, upload: &Upload<'_>) -> Result<Known, RoomError> {
        let mut arriving = self.arriving.lock();
        if let Some(coming) = arriving.get(upload.id) {
            check_same(upload, &coming.group, coming.size)?;
            return Ok(Known::Coming(Arc::clone(coming)));
        }
        if let Some(GroupFile { group, file }) = self.store.file(upload.id)? {
            check_same(upload, &group, file.size)?;
            // Somebody took its bytes away.
            if !self.store.files().has(&file.id) {
                return Err(RoomError::FileNotFound);
            }
            self.store.waits_again(&file.id, now())?;
            return Ok(Known::Whole(file));
        }
        self.make_room(&mut arriving, upload)?;
        let coming = Arc::new(Coming {
            group: upload.group.to_string(),
            size: upload.size,
            parts: Mutex::new(Parts {
                received: 0,
                at: now(),
                is_over: false,
            }),
        });
        arriving.insert(upload.id.to_string(), Arc::clone(&coming));
        drop(arriving);
        // The next look then comes when it has waited for too long.
        self.wake();
        Ok(Known::Coming(coming))
    }

    /// Gives up the oldest files that wait for a message in the group, until
    /// `upload` fits too.
    fn make_room(
        &self,
        arriving: &mut HashMap<String, Arc<Coming>>,
        upload: &Upload<'_>,
    ) -> Result<(), RoomError> {
        let mut waiting = self.store.waiting_in(upload.group)?;
        waiting.extend(
            arriving
                .iter()
                .filter(|(_, coming)| coming.group == upload.group)
                .map(|(id, coming)| Waits {
                    since: coming.last_part_at(),
                    size: coming.size,
                    id: id.clone(),
                }),
        );
        waiting.sort_by_key(|file| file.since);
        let mut count = waiting.len() + 1;
        let mut bytes = upload.size + waiting.iter().map(|file| file.size).sum::<u64>();
        for file in waiting {
            if count <= MAX_WAITING && bytes <= MAX_WAITING_BYTES {
                break;
            }
            match arriving.get(&file.id) {
                Some(coming) if coming.end() => {
                    arriving.remove(&file.id);
                    self.forget_bytes(&file.id);
                }
                Some(_) => continue,
                // The next look removes it.
                None => self.store.stop_waiting(&file.id)?,
            }
            count -= 1;
            bytes -= file.size;
            log::warn!(
                "[crew-rooms] gave up file {}: too much waits in {}",
                file.id,
                upload.group
            );
        }
        Ok(())
    }

    /// Makes a file of the parts of `upload`, which are all here.
    fn finish(&self, upload: &Upload<'_>) -> Result<RoomFile, RoomError> {
        let files = self.store.files();
        let bytes = files.read_part(upload.id).map_err(RoomError::Disk)?;
        let file = GroupFile {
            group: upload.group.to_string(),
            file: RoomFile {
                id: upload.id.to_string(),
                name: clean_name(upload.name),
                mime_type: type_of(&bytes, upload.mime_type),
                size: bytes.len() as u64,
            },
        };
        files.keep_part(upload.id).map_err(RoomError::Disk)?;
        self.store.add_file(&file, now())?;
        Ok(file.file)
    }

    /// Forgets the file `id` when it is dead still, and removes its bytes then: it
    /// may have come again since it was looked up. The list is held, so it cannot
    /// begin anew in between.
    pub(super) fn forget_dead(&self, id: &str) -> Result<bool, RoomError> {
        let _arriving = self.arriving.lock();
        let is_dead = self.store.forget_dead(id, waited_since())?;
        if is_dead {
            self.forget_bytes(id);
        }
        Ok(is_dead)
    }

    /// Removes what is there of a file that has no row.
    fn forget_bytes(&self, id: &str) {
        let files = self.store.files();
        for removed in [files.remove_part(id), files.remove(id)] {
            if let Err(error) = removed {
                log::warn!(
                    "[crew-rooms] bytes of file {id} are left until the next start: {}",
                    error.kind()
                );
            }
        }
    }

    pub(super) fn has_parts_to_give_up(&self) -> bool {
        let (crew, now) = (self.crew.state(), now());
        self.arriving
            .lock()
            .values()
            .any(|coming| coming.is_given_up(&crew, now))
    }

    /// Removes the parts of files that nobody goes on with.
    pub(super) fn give_up_parts(&self) {
        let (crew, now) = (self.crew.state(), now());
        self.arriving.lock().retain(|id, coming| {
            let stays = !coming.is_given_up(&crew, now) || !coming.end();
            if !stays {
                self.forget_bytes(id);
                log::info!("[crew-rooms] gave up file {id}, which did not come whole");
            }
            stays
        });
    }

    /// How long it is until a file that nobody goes on with, or that no message
    /// has, is to be removed. `None` when there is none.
    pub(super) fn next_file_goes_in(&self) -> Option<Duration> {
        let part = self
            .arriving
            .lock()
            .values()
            .map(|coming| coming.last_part_at() + MAX_PAUSE_MS)
            .min();
        let waiting = self.store.oldest_waiting().ok().flatten();
        let whole = waiting.map(|at| at.saturating_add(MAX_WAIT_MS));
        let goes = part.into_iter().chain(whole).min()?;
        let left = u64::try_from(goes.saturating_sub(now())).unwrap_or(0);
        // Never at once: what could not be removed would keep the queue busy.
        Some(Duration::from_millis(left).max(ROUND))
    }
}

impl Coming {
    /// Now, when one is just being written.
    fn last_part_at(&self) -> i64 {
        self.parts.try_lock().map_or_else(now, |parts| parts.at)
    }

    #[cfg(test)]
    pub(super) fn last_part_came(&self, at: i64) {
        self.parts.lock().at = at;
    }

    /// Whether nobody goes on with it, or its group is gone.
    fn is_given_up(&self, crew: &CrewState, now: i64) -> bool {
        crew.group(&self.group).is_none() || self.last_part_at() < now.saturating_sub(MAX_PAUSE_MS)
    }

    /// Ends it unless a part is just being written. Answers whether it did.
    fn end(&self) -> bool {
        let Some(mut parts) = self.parts.try_lock() else {
            return false;
        };
        parts.is_over = true;
        true
    }
}

/// The bytes of a part that fits what it says about itself.
fn checked(upload: &Upload<'_>) -> Result<Vec<u8>, RoomError> {
    if !is_file_id(upload.id) {
        return Err(invalid("a file id is a UUID in lower case"));
    }
    if upload.size > MAX_FILE_BYTES as u64 {
        return Err(invalid(format!(
            "a file may hold {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        )));
    }
    // Four characters hold three bytes; looked at before anything is decoded.
    if upload.data.len() > MAX_PART_BYTES / 3 * 4 {
        return Err(invalid(format!(
            "a part of a file may hold {MAX_PART_BYTES} bytes"
        )));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(upload.data)
        .map_err(|_| invalid("the data of a file is base64"))?;
    let end = upload.offset.checked_add(bytes.len() as u64);
    if end.is_none_or(|end| end > upload.size) {
        return Err(invalid("the part goes past the end of the file"));
    }
    Ok(bytes)
}

/// Refuses an id that is taken by another file.
fn check_same(upload: &Upload<'_>, group: &str, size: u64) -> Result<(), RoomError> {
    if group != upload.group {
        return Err(invalid("another group has a file with this id"));
    }
    if size != upload.size {
        return Err(invalid("the file with this id has another size"));
    }
    Ok(())
}
