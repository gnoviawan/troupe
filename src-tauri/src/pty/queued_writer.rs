//! Input for a terminal, written by a thread of its own.
//!
//! A terminal takes only some kilobytes while its program doesn't read (a running `sleep`, a
//! build). A write past that waits until it does, maybe for ever. The callers hold locks that
//! other terminals need, on threads that serve all clients, so none of them may wait: they put
//! the bytes in this queue, and only the thread of that one terminal waits.

use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

use parking_lot::Mutex;

/// Most bytes that wait for a program that doesn't read. More are refused.
const MAX_QUEUED: usize = 16 * 1024 * 1024;

/// A writer that takes its bytes at once and writes them in order in the background. Dropping it
/// lets the thread write what is queued and then close the terminal's input.
pub struct QueuedWriter {
    queue: mpsc::Sender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
    /// Why the thread stopped. An error shows up at the write after the one that failed.
    failed: Arc<Mutex<Option<(io::ErrorKind, String)>>>,
}

impl QueuedWriter {
    /// Move `inner` to a thread of its own. `terminal_id` names it in the log.
    pub fn start(terminal_id: &str, mut inner: Box<dyn Write + Send>) -> io::Result<Self> {
        let (queue, bytes) = mpsc::channel::<Vec<u8>>();
        let queued = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(Mutex::new(None));
        let (done, stopped, id) = (queued.clone(), failed.clone(), terminal_id.to_string());
        std::thread::Builder::new()
            .name("pty-writer".to_string())
            .spawn(move || {
                while let Ok(bytes) = bytes.recv() {
                    let written = inner.write_all(&bytes).and_then(|()| inner.flush());
                    done.fetch_sub(bytes.len(), Ordering::AcqRel);
                    if let Err(error) = written {
                        log::warn!("[PTY {id}] Input stopped: {error}");
                        *stopped.lock() = Some((error.kind(), error.to_string()));
                        break;
                    }
                }
            })?;
        Ok(Self {
            queue,
            queued,
            failed,
        })
    }

    fn stopped(&self) -> io::Error {
        match &*self.failed.lock() {
            Some((kind, text)) => io::Error::new(*kind, text.clone()),
            None => io::Error::new(io::ErrorKind::BrokenPipe, "the terminal takes no input"),
        }
    }
}

impl Write for QueuedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.failed.lock().is_some() {
            return Err(self.stopped());
        }
        let waiting = self.queued.fetch_add(bytes.len(), Ordering::AcqRel);
        if waiting > 0 && waiting + bytes.len() > MAX_QUEUED {
            self.queued.fetch_sub(bytes.len(), Ordering::AcqRel);
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the program in this terminal does not read its input",
            ));
        }
        self.queue
            .send(bytes.to_vec())
            .map_err(|_| self.stopped())?;
        Ok(bytes.len())
    }

    /// The thread flushes after every write.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "queued_writer_tests.rs"]
mod tests;
