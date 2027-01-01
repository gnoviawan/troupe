use std::io::{self, Write};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use super::{QueuedWriter, MAX_QUEUED};

/// Waits for a permit before each write, then reports what was written.
struct Slow {
    permits: Receiver<io::Result<()>>,
    written: Sender<Vec<u8>>,
}

impl Write for Slow {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.permits.recv().unwrap_or(Ok(()))?;
        let _ = self.written.send(bytes.to_vec());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn slow() -> (QueuedWriter, Sender<io::Result<()>>, Receiver<Vec<u8>>) {
    let (permit, permits) = channel();
    let (written, seen) = channel();
    let writer = QueuedWriter::start("t", Box::new(Slow { permits, written })).expect("a thread");
    (writer, permit, seen)
}

const SOON: Duration = Duration::from_secs(10);

#[test]
fn a_write_returns_at_once_and_the_bytes_arrive_in_order() {
    let (mut writer, permit, seen) = slow();
    for text in ["one", "two", "three"] {
        writer.write_all(text.as_bytes()).expect("queued");
    }
    assert!(seen.try_recv().is_err(), "the terminal takes nothing yet");
    for text in ["one", "two", "three"] {
        permit.send(Ok(())).expect("the thread waits");
        assert_eq!(seen.recv_timeout(SOON).expect("written"), text.as_bytes());
    }
}

/// A pasted text is not cut off because the terminal closes its input right after it.
#[test]
fn what_is_queued_is_still_written_after_the_writer_is_dropped() {
    let (mut writer, permit, seen) = slow();
    writer.write_all(b"one").expect("queued");
    writer.write_all(b"two").expect("queued");
    drop(writer);
    drop(permit);
    let written: Vec<_> = seen.iter().collect();
    assert_eq!(written, [b"one".to_vec(), b"two".to_vec()]);
}

#[test]
fn input_that_nobody_reads_is_refused_at_a_limit_and_taken_again_later() {
    let (mut writer, permit, seen) = slow();
    let big = vec![b'x'; MAX_QUEUED + 1];
    writer.write_all(&big).expect("one large paste goes in");
    let refused = writer.write_all(b"more").expect_err("too much waits");
    assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
    permit.send(Ok(())).expect("the thread waits");
    assert_eq!(seen.recv_timeout(SOON).expect("written").len(), big.len());
    let started = std::time::Instant::now();
    while writer.write_all(b"more").is_err() {
        assert!(started.elapsed() < SOON, "there is room again");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_terminal_that_is_gone_reports_why() {
    let (mut writer, permit, _seen) = slow();
    let gone = io::Error::new(io::ErrorKind::ConnectionReset, "gone");
    permit.send(Err(gone)).expect("the thread waits");
    writer.write_all(b"one").expect("queued");
    let started = std::time::Instant::now();
    let error = loop {
        match writer.write_all(b"two") {
            Err(error) => break error,
            Ok(()) => assert!(started.elapsed() < SOON, "the error is passed on"),
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!((error.kind(), error.to_string()), (io::ErrorKind::ConnectionReset, "gone".into()));
}
