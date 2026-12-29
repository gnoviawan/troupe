//! A `GET /fs/raw` read, or one of a file that Crew names by a key and not by a path, window by
//! window: a relay carries each reply as one socket message (`http.invoke` caps it at 3 MiB), so a
//! large image or video is read in pieces and joined.
//! React's `readWeb` in `src/renderer/lib/media-bytes-api.ts`.

use std::future::Future;

use client::http::{HttpError, RawWindow};

use crate::host::MediaFetched;

/// Bytes per window; mirrors `MEDIA_WINDOW_BYTES` in `src/renderer/lib/media-bytes-api.ts`.
pub(crate) const MEDIA_WINDOW_BYTES: u64 = 2 * 1024 * 1024;

/// A media read in flight: the file, the bytes joined so far, and where the next window starts.
#[derive(Debug, PartialEq)]
pub(crate) struct MediaRead {
    path: String,
    bytes: Vec<u8>,
    offset: u64,
}

/// What one window's reply leaves: the read waiting for its next window, or the finished read.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Next(MediaRead),
    Done(MediaFetched),
}

impl MediaRead {
    pub(crate) fn new(path: String) -> Self {
        Self {
            path,
            bytes: Vec::new(),
            offset: 0,
        }
    }

    /// The request for the next window.
    pub(crate) fn window_path(&self) -> String {
        use ui::composer::encode_query as encoded;
        let mut length = MEDIA_WINDOW_BYTES;
        let of = if let Some((group, file)) = model::crew_group_files::of_key(&self.path) {
            format!("group-file?group={}&file={}", encoded(group), encoded(file))
        } else if let Some(made) = model::crew_made::of_key(&self.path) {
            // Whether it can be reached, one byte says as well.
            if made.looks {
                length = 1;
            }
            let item = made.item.map(|item| format!("&item={}", encoded(item))).unwrap_or_default();
            format!("made-file?id={}&mark={}{item}", encoded(made.id), encoded(made.mark))
        } else {
            format!("raw?path={}", encoded(&self.path))
        };
        let offset = self.offset;
        format!("/fs/{of}&offset={offset}&length={length}")
    }

    /// End the read with `error`.
    pub(crate) fn fail(self, error: HttpError) -> MediaFetched {
        (self.path, Err(error))
    }

    /// Take in the next window's reply. A short window or a 416 ends the read, a 200 is the
    /// whole file, and any failure fails the read.
    pub(crate) fn advance(mut self, window: Result<RawWindow, HttpError>) -> Step {
        let result = match window {
            Err(error) => Err(error),
            Ok(RawWindow::Whole(bytes)) => Ok(bytes),
            Ok(RawWindow::PastEnd) => Ok(self.bytes),
            Ok(RawWindow::Part(part)) => {
                let last = (part.len() as u64) < MEDIA_WINDOW_BYTES;
                self.bytes.extend_from_slice(&part);
                self.offset += MEDIA_WINDOW_BYTES;
                if !last {
                    return Step::Next(self);
                }
                Ok(self.bytes)
            }
        };
        Step::Done((self.path, result))
    }
}

/// Read `path` whole, asking `get` for one window at a time.
pub(crate) async fn read_windows<F, Fut>(path: String, mut get: F) -> MediaFetched
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<RawWindow, HttpError>>,
{
    let mut read = MediaRead::new(path);
    loop {
        let window = get(read.window_path()).await;
        match read.advance(window) {
            Step::Next(next) => read = next,
            Step::Done(done) => return done,
        }
    }
}

#[cfg(test)]
#[path = "media_read_tests.rs"]
mod tests;
