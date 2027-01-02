//! The pictures of their own that members have instead of a drawn face.
//!
//! They are in `crew-pictures/` next to the crew record, where no member works,
//! each called by its mark: the SHA-256 of its bytes. A member and a chat that
//! was kept carry the mark. Nothing a client sends is stored as it came: the
//! host decodes it within narrow bounds and writes a PNG of its own from the
//! pixels, so what else the file held, such as where a photo was taken, is gone.
//!
//! A picture nobody uses any more stays for [`KEPT_UNUSED`], which is counted
//! with the time of its file.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Cursor, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine;
use image::codecs::png::{PngDecoder, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, Limits};
use sha2::{Digest, Sha256};

use super::model::{CrewError, CrewMember, CrewState};
use super::rooms::files::private_folder;
use super::store::{io_error, CrewStore};
use crate::acp::atomic_file;

/// The most a picture that is sent may have, in bytes.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The most it may be wide and high.
pub const MAX_SIDE: u32 = 512;
/// What decoding one may take: four times its pixels at 16 bits a channel.
const MAX_MEMORY: u64 = 8 * 1024 * 1024;
/// How long one stays that nobody uses: another device may still show it, and
/// the one that sent it still has to give it to the member.
const KEPT_UNUSED: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The most that stay unused, the newest of them.
const MAX_UNUSED: usize = 200;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

const FOLDER: &str = "crew-pictures";

/// The folder with the pictures. Changed under the writer lock of the store.
pub(super) struct Pictures {
    folder: PathBuf,
}

fn is_mark(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// As much of a mark as a log gets.
fn short(mark: &str) -> &str {
    &mark[..8]
}

/// The marks that `state` uses.
fn used(state: &CrewState) -> BTreeSet<&str> {
    let members = state.members.iter().map(|member| &member.picture);
    let kept = state.retained_chats.iter().map(|chat| &chat.picture);
    members.chain(kept).flatten().map(String::as_str).collect()
}

/// The PNG the host keeps of what a client sent.
fn own_png(sent: &[u8]) -> Result<Vec<u8>, CrewError> {
    if !sent.starts_with(PNG) {
        return Err(CrewError::Invalid("a picture is sent as a PNG".into()));
    }
    let unreadable = |_| CrewError::Invalid("the picture cannot be read".into());
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    // Reads the head of the file, and refuses by what it says of the size.
    let decoder = PngDecoder::with_limits(Cursor::new(sent), limits).map_err(|error| {
        if matches!(error, image::ImageError::Limits(_)) {
            CrewError::TooLarge {
                what: "a picture (pixels on a side)".into(),
                limit: MAX_SIDE as usize,
            }
        } else {
            unreadable(error)
        }
    })?;
    let (width, height) = decoder.dimensions();
    if width != height {
        return Err(CrewError::Invalid(
            "a picture is as wide as it is high".into(),
        ));
    }
    let pixels = DynamicImage::from_decoder(decoder)
        .map_err(unreadable)?
        .into_rgba8();
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(unreadable)?;
    Ok(png)
}

fn decoded(data: &str) -> Result<Vec<u8>, CrewError> {
    let too_large = || CrewError::TooLarge {
        what: "a picture (bytes)".into(),
        limit: MAX_BYTES,
    };
    if data.len() > MAX_BYTES.div_ceil(3) * 4 {
        return Err(too_large());
    }
    let sent = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| CrewError::Invalid("the picture is not base64".into()))?;
    if sent.len() > MAX_BYTES {
        return Err(too_large());
    }
    Ok(sent)
}

impl Pictures {
    /// Those next to the record at `record`. The folder is made with the first.
    pub(super) fn beside(record: &Path) -> Self {
        Self {
            folder: record.with_file_name(FOLDER),
        }
    }

    /// Where the picture `mark` is. `None` for what is no mark, so no path is
    /// made of anything else.
    fn path(&self, mark: &str) -> Option<PathBuf> {
        is_mark(mark).then(|| self.folder.join(mark))
    }

    fn has(&self, mark: &str) -> bool {
        self.path(mark)
            .is_some_and(|path| fs::symlink_metadata(path).is_ok_and(|found| found.is_file()))
    }

    fn read(&self, mark: &str) -> Result<Vec<u8>, CrewError> {
        let path = self.path(mark).filter(|_| self.has(mark));
        let read = fs::read(path.ok_or(CrewError::UnknownPicture)?);
        read.map_err(|error| match error.kind() {
            ErrorKind::NotFound => CrewError::UnknownPicture,
            _ => io_error("reading a picture", &error),
        })
    }

    /// Stores `png`, once however often it comes, and answers its mark.
    fn put(&self, png: &[u8]) -> io::Result<String> {
        let mark = format!("{:x}", Sha256::digest(png));
        private_folder(&self.folder)?;
        if self.has(&mark) {
            self.touch(&mark)?;
        } else {
            atomic_file::replace_private(&self.folder.join(&mark), png)?;
            log::info!(
                "[crew] stored the picture {} ({} bytes)",
                short(&mark),
                png.len()
            );
        }
        Ok(mark)
    }

    /// From now on counts how long nobody uses `mark`.
    fn touch(&self, mark: &str) -> io::Result<()> {
        let Some(path) = self.path(mark) else {
            return Ok(());
        };
        let file = fs::OpenOptions::new().write(true).open(path)?;
        file.set_modified(SystemTime::now())?;
        file.sync_all()
    }

    /// The record is about to go from `before` to `now`: what it will not use
    /// any more begins its time.
    pub(super) fn follow(&self, before: &CrewState, now: &CrewState) {
        for mark in used(before).difference(&used(now)) {
            match self.touch(mark) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    log::warn!("[crew] an unused picture may go early: {error}");
                }
                _ => {}
            }
        }
    }

    /// Removes what was unused for [`KEPT_UNUSED`] at `now`, and the oldest past
    /// [`MAX_UNUSED`]. A file that is no picture, such as a half-written one, is
    /// nobody's.
    pub(super) fn tidy(&self, state: &CrewState, now: SystemTime) {
        self.tidy_after(None, state, now);
    }

    /// The same after `new` was stored, which stays: its teammate comes next.
    fn tidy_after(&self, new: Option<&str>, state: &CrewState, now: SystemTime) {
        match self.remove_unused(&used(state), new, now) {
            Ok(0) => {}
            Ok(gone) => log::info!("[crew] removed {gone} picture(s) that nobody used"),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => log::warn!("[crew] the unused pictures were not removed: {error}"),
        }
    }

    fn remove_unused(
        &self,
        used: &BTreeSet<&str>,
        new: Option<&str>,
        now: SystemTime,
    ) -> io::Result<usize> {
        let mut unused = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let found = entry.metadata()?;
            let name = entry.file_name();
            if found.is_file() && !name.to_str().is_some_and(|name| used.contains(name)) {
                // A clock that went back makes none of them old.
                let age = now.duration_since(found.modified()?).unwrap_or_default();
                // Files from a clock that was ahead are as young as the new one.
                unused.push((name.to_str() != new, age, entry.path()));
            }
        }
        unused.sort();
        let mut gone = 0;
        for (at, (_, age, path)) in unused.into_iter().enumerate() {
            if at >= MAX_UNUSED || age >= KEPT_UNUSED {
                fs::remove_file(path)?;
                gone += 1;
            }
        }
        Ok(gone)
    }

    /// Refuses a picture of `member` that is not here, unless the member had it.
    pub(super) fn check(
        &self,
        member: &CrewMember,
        stored: Option<&CrewMember>,
    ) -> Result<(), CrewError> {
        let Some(mark) = &member.picture else {
            return Ok(());
        };
        let had_it = stored.is_some_and(|stored| stored.picture.as_ref() == Some(mark));
        if had_it || self.has(mark) {
            Ok(())
        } else {
            Err(CrewError::UnknownPicture)
        }
    }
}

impl CrewStore {
    /// Stores the picture in `data` (base64) and answers its mark. Blocking: it
    /// decodes, and waits for whoever changes the crew.
    pub fn add_picture(&self, data: &str) -> Result<String, CrewError> {
        self.writable()?;
        let png = own_png(&decoded(data)?)?;
        let _writer = self.writer.lock();
        let put = self.pictures.put(&png);
        let mark = put.map_err(|error| io_error("storing a picture", &error))?;
        if self.names_everybody() {
            self.pictures
                .tidy_after(Some(&mark), &self.state(), SystemTime::now());
        }
        Ok(mark)
    }

    /// The PNG with the mark `mark`. Blocking.
    pub fn picture(&self, mark: &str) -> Result<Vec<u8>, CrewError> {
        self.pictures.read(mark)
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
