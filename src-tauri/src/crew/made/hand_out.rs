//! Hands out the bytes of a file under an answer, for `GET /fs/made-file`. A
//! client names a row and the bytes it wants by their mark, and gets those or
//! none.

use std::collections::HashMap;
use std::fs::File;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Semaphore;
use troupe_protocol::ws::{CrewMadeItems, CrewMadeState};

use super::later::again;
use super::one::{head, open, One, Print, There, MAX_READ, MAX_READ_OF_MANY};
use super::record::Record;
use super::Kind;
use crate::crew::remembered::Hire;
use crate::crew::requests::in_time;
use crate::crew::rooms::files::{type_of, ANY_TYPE};
use crate::crew::CrewStore;
use crate::media_bytes::{
    picture_type, window_in, MediaErrorCode, MediaKind, MediaReadError, MediaWindow,
};

/// No larger file is handed out.
const MAX_BYTES: u64 = MediaKind::Video.max_bytes();

/// A disk that does not answer by then cannot be reached.
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// So many reads run at once, and one for each member. One that hangs keeps that
/// of the member, so no more threads than one ever wait for its disk, and gives
/// back the other when nobody waits any more: the files of others stay in reach.
const READS: usize = 4;

pub(super) struct Places {
    all: Semaphore,
    of_member: Mutex<HashMap<Hire, Arc<Semaphore>>>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            all: Semaphore::new(READS),
            of_member: Mutex::default(),
        }
    }
}

impl Places {
    /// Runs `work`, which reads a file of `hire`, and waits `limit` for it, with
    /// the time until there is a place.
    async fn read<T: Send + 'static>(
        &self,
        hire: &Hire,
        limit: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let own = {
            let mut places = self.of_member.lock();
            let own = places.entry(hire.clone());
            let own = own.or_insert_with(|| Arc::new(Semaphore::new(1)));
            Arc::clone(own)
        };
        let read = async {
            let own = own.acquire_owned().await.ok()?;
            let _place = self.all.acquire().await.ok()?;
            let work = move |_| {
                let _own = own;
                work()
            };
            in_time(limit, work).await
        };
        tokio::time::timeout(limit, read).await.ok().flatten()
    }
}

/// What a client asks for.
pub(crate) struct Wanted {
    /// The id of the row.
    pub id: String,
    /// The number of a file of a row for many.
    pub item: Option<u32>,
    pub mark: Option<String>,
    pub offset: u64,
    pub length: u64,
}

pub(crate) enum Handed {
    Bytes(MediaWindow),
    /// The files of a row for many, when no item was wanted.
    Items(CrewMadeItems),
}

fn refused(code: MediaErrorCode) -> MediaReadError {
    let says = match code {
        MediaErrorCode::NotFound => "file not found",
        MediaErrorCode::CrewFileChanged => "this is another file by now",
        MediaErrorCode::CrewFileAway => "the file cannot be reached now",
        _ => "want `id` and the `mark` of the file",
    };
    MediaReadError::new(code, says)
}

fn file_is_away() -> MediaReadError {
    refused(MediaErrorCode::CrewFileAway)
}

/// [`CrewStore::made_file`] for a client, which waits so long and no longer.
pub(crate) async fn hand_out(
    store: &Arc<CrewStore>,
    wanted: Wanted,
) -> Result<Handed, MediaReadError> {
    let row = store.made.rows(|record, _| record.id == wanted.id).pop();
    let (record, _) = row.ok_or_else(|| refused(MediaErrorCode::NotFound))?;
    let its = Arc::clone(store);
    let read = move || its.made_file(&wanted);
    let places = &store.made.places;
    let read = places.read(&record.hire(), ANSWERS_WITHIN, read).await;
    read.unwrap_or_else(|| Err(file_is_away()))
}

impl CrewStore {
    /// It reads the disk, so it may hang.
    fn made_file(&self, wanted: &Wanted) -> Result<Handed, MediaReadError> {
        let not_found = || refused(MediaErrorCode::NotFound);
        let mut rows = self.made.rows(|record, _| record.id == wanted.id);
        let (record, home) = rows.pop().ok_or_else(not_found)?;
        let files = record.many().map(|many| many.files.len());
        let item = wanted.item.map(|item| item as usize);
        let items: Range<usize> = match (files, item) {
            (None, None) => 0..0,
            (Some(len), None) => 0..len,
            (Some(len), Some(item)) if item < len => item..item + 1,
            _ => return Err(not_found()),
        };
        let is_one = files.is_none() || item.is_some();
        if is_one && wanted.mark.is_none() {
            return Err(refused(MediaErrorCode::InvalidPath));
        }
        // The row shows what this finds, whatever is answered.
        let record = self.looked_at(record, &home, items);
        let (file, max_read) = match (record.file(), record.many(), item) {
            (Some(file), ..) => (file, MAX_READ),
            (_, Some(many), Some(item)) => (&many.files[item], MAX_READ_OF_MANY),
            (_, Some(many), None) => {
                return Ok(Handed::Items(CrewMadeItems {
                    count: many.count,
                    items: many.items(&home),
                }));
            }
            _ => return Err(not_found()),
        };
        file.hand_out(&home, wanted, max_read).map(Handed::Bytes)
    }

    /// A file that is gone is gone from every answer that has a row for it.
    fn looked_at(&self, record: Record, home: &Path, items: Range<usize>) -> Record {
        let Some(next) = again(&record, home, items, &[]) else {
            return record;
        };
        let news = next.clone();
        self.made.commit(None, |held| {
            held.put(news);
            Vec::new()
        });
        let is_gone = |file: &&One| file.state == CrewMadeState::Gone;
        if let Some(gone) = next.file().filter(is_gone) {
            let is_same = |file: &One| file.at == gone.at;
            let is_its =
                |row: &Record| row.hire() == next.hire() && row.file().is_some_and(is_same);
            self.look_again(is_its, &[]);
        }
        next
    }
}

impl One {
    fn hand_out(
        &self,
        home: &Path,
        wanted: &Wanted,
        max_read: u64,
    ) -> Result<MediaWindow, MediaReadError> {
        let mut file = match open(home, &self.at) {
            There::It(file) => file,
            There::Gone => return Err(refused(MediaErrorCode::NotFound)),
            There::Away => return Err(file_is_away()),
        };
        let away = |_| file_is_away();
        let size = file.metadata().map_err(away)?.len();
        if size > MAX_BYTES {
            return Err(MediaReadError::over(MAX_BYTES, size));
        }
        let is_it = |now: &Print| Some(&now.mark) == wanted.mark.as_ref();
        let now = Print::of(&mut file, Some(&self.now), max_read).map_err(away)?;
        if !is_it(&now) {
            return Err(refused(MediaErrorCode::CrewFileChanged));
        }
        let mime = self.mime(&mut file).map_err(away)?;
        let reader = file.try_clone().map_err(away)?;
        let window = window_in(reader, mime, size, wanted.offset, wanted.length)?;
        // Somebody may have written meanwhile.
        let after = Print::of(&mut file, Some(&now), max_read).map_err(away)?;
        if is_it(&after) {
            Ok(window)
        } else {
            Err(refused(MediaErrorCode::CrewFileChanged))
        }
    }

    /// The type it is served as: that of a picture or a PDF, when it is what it is
    /// called.
    fn mime(&self, file: &mut File) -> std::io::Result<&'static str> {
        Ok(match self.kind {
            Kind::Pdf if self.fits => "application/pdf",
            Kind::Picture if self.fits => {
                let found = type_of(&head(file)?, "");
                picture_type(&found).unwrap_or(ANY_TYPE)
            }
            _ => ANY_TYPE,
        })
    }
}

#[cfg(test)]
#[path = "hand_out_tests.rs"]
mod tests;
