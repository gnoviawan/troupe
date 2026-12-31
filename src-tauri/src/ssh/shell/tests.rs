use super::*;
use portable_pty::{Child, ChildKiller};

#[test]
fn output_reader_splits_batches_and_reports_eof() {
    let (tx, rx) = mpsc::channel(4);
    let mut reader = OutputReader {
        rx,
        pending: Vec::new(),
        pos: 0,
    };
    tx.try_send(b"hello".to_vec()).unwrap();
    tx.try_send(b"!".to_vec()).unwrap();
    drop(tx);

    let mut buf = [0u8; 3];
    assert_eq!(reader.read(&mut buf).unwrap(), 3);
    assert_eq!(&buf, b"hel");
    assert_eq!(reader.read(&mut buf).unwrap(), 2);
    assert_eq!(&buf[..2], b"lo");
    assert_eq!(reader.read(&mut buf).unwrap(), 1);
    assert_eq!(buf[0], b'!');
    // Sender gone: EOF, which ends the terminal reader thread.
    assert_eq!(reader.read(&mut buf).unwrap(), 0);
}

#[test]
fn input_writer_waits_for_the_channel_and_fails_once_the_session_is_gone() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (done, written) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut writer = InputWriter { tx };
        for text in [b"ls", b"cd"] {
            let _ = done.send(writer.write(text).map_err(|e| e.kind()));
        }
    });
    let Some(ShellCmd::Input(bytes, taken)) = rx.blocking_recv() else {
        panic!("expected input");
    };
    assert_eq!(bytes, b"ls");
    assert!(written.recv_timeout(Duration::from_millis(100)).is_err(), "the channel has not taken it");
    taken.send(()).expect("the writer waits");
    let soon = Duration::from_secs(10);
    assert_eq!(written.recv_timeout(soon).expect("returned"), Ok(2));
    // The session ends while the second write waits, or before it.
    drop(rx);
    assert_eq!(written.recv_timeout(soon).expect("returned"), Err(ErrorKind::BrokenPipe));
}

/// A remote program that doesn't read must not keep its connection open after the tab closed.
#[tokio::test(start_paused = true)]
async fn a_close_ends_the_wait_for_input_nobody_reads() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tx.send(ShellCmd::Resize(80, 24)).ok();
    tx.send(ShellCmd::Resize(100, 30)).ok();
    tx.send(ShellCmd::Close).ok();
    let stuck = std::future::pending::<Result<(), ()>>();
    let ended = tokio::time::timeout(Duration::from_secs(60), send_input(stuck, &mut rx, CLOSE_TIMEOUT));
    assert_eq!(ended.await.expect("the close ends it"), (Sent::Closed, Some((100, 30))));
}

/// What was typed right before a close still goes out to a program that reads.
#[tokio::test(start_paused = true)]
async fn a_close_gives_input_on_its_way_a_moment() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tx.send(ShellCmd::Close).ok();
    let arrived = AtomicBool::new(false);
    let slow = async {
        tokio::time::sleep(CLOSE_TIMEOUT / 2).await;
        arrived.store(true, Ordering::Release);
        Ok::<(), ()>(())
    };
    assert_eq!(send_input(slow, &mut rx, CLOSE_TIMEOUT).await, (Sent::Closed, None));
    assert!(arrived.load(Ordering::Acquire));
}

#[tokio::test]
async fn input_that_is_taken_or_fails_says_so() {
    let (_tx, mut rx) = mpsc::unbounded_channel();
    let taken = send_input(async { Ok::<(), &str>(()) }, &mut rx, CLOSE_TIMEOUT).await;
    assert_eq!(taken, (Sent::Taken, None));
    let failed = send_input(async { Err("gone") }, &mut rx, CLOSE_TIMEOUT).await;
    assert_eq!(failed, (Sent::Failed("gone"), None));
}

#[test]
fn child_reports_exit_after_the_shell_ends() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let state = Arc::new(EndState::default());
    let mut child = ShellChild {
        tx,
        state: state.clone(),
    };
    assert!(child.try_wait().unwrap().is_none());

    child.kill().unwrap();
    assert!(matches!(rx.try_recv().unwrap(), ShellCmd::Close));

    state.finish(ShellEnd::Exited(Some(3)));
    let status = child.try_wait().unwrap().expect("ended");
    assert_eq!(status.exit_code(), 3);
    assert_eq!(child.wait().unwrap().exit_code(), 3);

    // The first outcome wins.
    state.finish(ShellEnd::Lost("late".into()));
    assert_eq!(state.get(), Some(ShellEnd::Exited(Some(3))));
}

#[test]
fn exit_codes_follow_the_outcome() {
    assert_eq!(ShellEnd::Exited(Some(0)).exit_code(), 0);
    assert_eq!(ShellEnd::Exited(Some(130)).exit_code(), 130);
    assert_eq!(ShellEnd::Exited(None).exit_code(), 0);
    assert_eq!(ShellEnd::Closed.exit_code(), 0);
    assert_eq!(ShellEnd::Lost("reset".into()).exit_code(), 1);
}

#[test]
fn kill_after_end_does_not_error() {
    let (tx, rx) = mpsc::unbounded_channel();
    drop(rx);
    let mut child = ShellChild {
        tx,
        state: Arc::new(EndState::default()),
    };
    assert!(child.kill().is_ok());
}

#[test]
fn a_signal_ending_reports_a_failing_exit_code() {
    assert_eq!(signal_exit_code(&russh::Sig::INT), 130);
    assert_eq!(signal_exit_code(&russh::Sig::KILL), 137);
    assert_ne!(signal_exit_code(&russh::Sig::Custom("XCPU".to_string())), 0);
}
