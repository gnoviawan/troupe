use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Pdf,
}

impl MediaKind {
    pub const fn max_bytes(self) -> u64 {
        const MIB: u64 = 1024 * 1024;
        match self {
            MediaKind::Image => 25 * MIB,
            MediaKind::Video => 100 * MIB,
            MediaKind::Pdf => 50 * MIB,
        }
    }
}

pub const MEDIA_TYPES: &[(&str, MediaKind, &str)] = &[
    ("png", MediaKind::Image, "image/png"),
    ("jpg", MediaKind::Image, "image/jpeg"),
    ("jpeg", MediaKind::Image, "image/jpeg"),
    ("gif", MediaKind::Image, "image/gif"),
    ("webp", MediaKind::Image, "image/webp"),
    ("bmp", MediaKind::Image, "image/bmp"),
    ("avif", MediaKind::Image, "image/avif"),
    ("ico", MediaKind::Image, "image/x-icon"),
    ("svg", MediaKind::Image, "image/svg+xml"),
    ("mp4", MediaKind::Video, "video/mp4"),
    ("m4v", MediaKind::Video, "video/mp4"),
    ("webm", MediaKind::Video, "video/webm"),
    ("mov", MediaKind::Video, "video/quicktime"),
    ("ogv", MediaKind::Video, "video/ogg"),
    ("pdf", MediaKind::Pdf, "application/pdf"),
];

pub fn media_type_for_path(path: &Path) -> Option<(MediaKind, &'static str)> {
    let ext = path.extension()?.to_str()?;
    MEDIA_TYPES
        .iter()
        .find(|(known, _, _)| known.eq_ignore_ascii_case(ext))
        .map(|&(_, kind, mime)| (kind, mime))
}

pub fn log_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaErrorCode {
    UnsupportedMedia,
    FileTooLarge,
    NotFound,
    NotAFile,
    ReadError,
    InvalidPath,
    PathTraversal,
    /// Something else is there than what was asked for.
    CrewFileChanged,
    /// The disk with the file cannot be reached now.
    CrewFileAway,
}

impl MediaErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            MediaErrorCode::UnsupportedMedia => "UNSUPPORTED_MEDIA",
            MediaErrorCode::FileTooLarge => "FILE_TOO_LARGE",
            MediaErrorCode::NotFound => "NOT_FOUND",
            MediaErrorCode::NotAFile => "NOT_A_FILE",
            MediaErrorCode::ReadError => "READ_ERROR",
            MediaErrorCode::InvalidPath => "INVALID_PATH",
            MediaErrorCode::PathTraversal => "PATH_TRAVERSAL",
            MediaErrorCode::CrewFileChanged => "CREW_FILE_CHANGED",
            MediaErrorCode::CrewFileAway => "CREW_FILE_AWAY",
        }
    }
}

impl Serialize for MediaErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Set only on `FILE_TOO_LARGE`, so callers never parse the numbers out of the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MediaSizeLimit {
    pub size: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaReadError {
    pub code: MediaErrorCode,
    pub message: String,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub too_large: Option<MediaSizeLimit>,
}

impl MediaReadError {
    pub fn new(code: MediaErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            too_large: None,
        }
    }

    fn io(err: &io::Error) -> Self {
        if err.kind() == io::ErrorKind::NotFound {
            Self::new(MediaErrorCode::NotFound, "file not found")
        } else {
            Self::new(
                MediaErrorCode::ReadError,
                format!("failed to read file: {err}"),
            )
        }
    }

    fn too_large(kind: MediaKind, size: u64) -> Self {
        Self::over(kind.max_bytes(), size)
    }

    /// A file of `size` bytes, where `limit` are the most.
    pub fn over(limit: u64, size: u64) -> Self {
        Self {
            too_large: Some(MediaSizeLimit { size, limit }),
            ..Self::new(
                MediaErrorCode::FileTooLarge,
                format!("file too large ({size} bytes, max {limit})"),
            )
        }
    }
}

#[derive(Debug)]
pub struct MediaBytes {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Refuses a name whose MIME type differs from the file it resolves to (a
/// `photo.png` symlink to `clip.mp4`), so callers that type the bytes by the
/// requested name never mislabel them.
pub fn check_requested_type(requested: &Path, canonical: &Path) -> Result<(), MediaReadError> {
    let mime_of = |p: &Path| media_type_for_path(p).map(|(_, mime)| mime);
    if mime_of(requested) == mime_of(canonical) {
        return Ok(());
    }
    Err(MediaReadError::new(
        MediaErrorCode::UnsupportedMedia,
        "the file's media type does not match its name",
    ))
}

#[derive(Debug)]
pub struct MediaWindow {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub offset: u64,
    /// The whole file's length.
    pub size: u64,
}

struct OpenedMedia {
    file: fs::File,
    kind: MediaKind,
    mime: &'static str,
    size: u64,
}

fn open_media(path: &Path) -> Result<OpenedMedia, MediaReadError> {
    let canonical = path.canonicalize().map_err(|e| MediaReadError::io(&e))?;
    let (kind, mime) = media_type_for_path(&canonical).ok_or_else(|| {
        MediaReadError::new(
            MediaErrorCode::UnsupportedMedia,
            "not a supported image, video, or PDF file",
        )
    })?;
    check_requested_type(path, &canonical)?;
    let metadata = fs::metadata(&canonical).map_err(|e| MediaReadError::io(&e))?;
    if !metadata.is_file() {
        return Err(MediaReadError::new(
            MediaErrorCode::NotAFile,
            "path is not a regular file",
        ));
    }
    if metadata.len() > kind.max_bytes() {
        return Err(MediaReadError::too_large(kind, metadata.len()));
    }
    let file = fs::File::open(&canonical).map_err(|e| MediaReadError::io(&e))?;
    Ok(OpenedMedia {
        file,
        kind,
        mime,
        size: metadata.len(),
    })
}

pub fn read_media(path: &Path) -> Result<MediaBytes, MediaReadError> {
    let OpenedMedia {
        file,
        kind,
        mime,
        size,
    } = open_media(path)?;
    let cap = kind.max_bytes();
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| MediaReadError::io(&e))?;
    if bytes.len() as u64 > cap {
        return Err(MediaReadError::too_large(kind, bytes.len() as u64));
    }
    Ok(MediaBytes { bytes, mime })
}

/// Reads at most `length` bytes from `offset`. The size cap applies to the whole
/// file, so a file too large to read whole is refused for every window too.
pub fn read_media_window(
    path: &Path,
    offset: u64,
    length: u64,
) -> Result<MediaWindow, MediaReadError> {
    let OpenedMedia {
        file, mime, size, ..
    } = open_media(path)?;
    window_in(file, mime, size, offset, length)
}

/// [`read_media_window`] of a file the host keeps itself and knows the type of.
/// Its name says nothing.
pub fn read_stored_window(
    path: &Path,
    mime: &'static str,
    offset: u64,
    length: u64,
) -> Result<MediaWindow, MediaReadError> {
    let metadata = fs::symlink_metadata(path).map_err(|e| MediaReadError::io(&e))?;
    if !metadata.is_file() {
        return Err(MediaReadError::new(
            MediaErrorCode::NotAFile,
            "path is not a regular file",
        ));
    }
    let file = fs::File::open(path).map_err(|e| MediaReadError::io(&e))?;
    window_in(file, mime, metadata.len(), offset, length)
}

/// The window of a `file` that is open already and has `size` bytes.
pub fn window_in(
    mut file: fs::File,
    mime: &'static str,
    size: u64,
    offset: u64,
    length: u64,
) -> Result<MediaWindow, MediaReadError> {
    let mut bytes = Vec::new();
    if offset < size {
        let want = length.min(size - offset);
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| MediaReadError::io(&e))?;
        bytes.reserve(want as usize);
        file.take(want)
            .read_to_end(&mut bytes)
            .map_err(|e| MediaReadError::io(&e))?;
    }
    Ok(MediaWindow {
        bytes,
        mime,
        offset,
        size,
    })
}

/// The type of a picture that the host found by its bytes, when it is one that is
/// served as such.
pub fn picture_type(found: &str) -> Option<&'static str> {
    let mut types = MEDIA_TYPES.iter();
    let picture = types.find(|(_, kind, mime)| *kind == MediaKind::Image && *mime == found);
    picture.map(|(_, _, mime)| *mime)
}

#[cfg(test)]
#[path = "media_bytes_tests.rs"]
mod tests;
