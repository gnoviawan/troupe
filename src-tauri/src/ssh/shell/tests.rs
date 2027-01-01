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

/// Takes each piece after `slow`, or never.
struct Program {
    slow: Option<Duration>,
    /// How long it takes a resize, or never.
    slow_resize: Option<Duration>,
    got: Mutex<Vec<String>>,
}

impl Program {
    fn new(slow: Option<Duration>) -> Self {
        Self { slow, slow_resize: Some(Duration::ZERO), got: Mutex::default() }
    }

    fn got(&self) -> Vec<String> {
        self.got.lock().unwrap().clone()
    }
}

impl Remote for Program {
    async fn data(&self, bytes: &[u8]) -> Result<(), String> {
        match self.slow {
            Some(time) => tokio::time::sleep(time).await,
            None => std::future::pending().await,
        }
        if bytes == b"broken" {
            return Err("gone".to_string());
        }
        self.got.lock().unwrap().push(String::from_utf8_lossy(bytes).into_owned());
        Ok(())
    }

    async fn resize(&self, cols: u16, rows: u16) {
        match self.slow_resize {
            Some(time) => tokio::time::sleep(time).await,
            None => std::future::pending().await,
        }
        self.got.lock().unwrap().push(format!("{cols}x{rows}"));
    }
}

/// The terminal's queue: hands over each of `pieces` when the last one was taken, then ends.
/// Returns how many were taken.
async fn queue(tx: mpsc::UnboundedSender<ShellCmd>, pieces: &[&str]) -> usize {
    for (index, piece) in pieces.iter().enumerate() {
        let (sent, taken) = oneshot::channel();
        let _ = tx.send(ShellCmd::Input(piece.as_bytes().to_vec(), sent));
        if taken.await.is_err() {
            return index;
        }
    }
    let _ = tx.send(ShellCmd::InputEnd);
    pieces.len()
}

/// The writer task: what is left when it ends is dropped, which ends the queue too.
async fn run(program: &Program, commands: &mut mpsc::UnboundedReceiver<ShellCmd>) -> bool {
    let ended = write_until_closed(program, commands).await;
    commands.close();
    while commands.try_recv().is_ok() {}
    ended
}

/// A remote program that doesn't read must not keep its connection open after the tab closed.
#[tokio::test(start_paused = true)]
async fn a_close_ends_the_wait_for_input_nobody_reads() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let program = Program::new(None);
    let started = Instant::now();
    let close = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let _ = tx.send(ShellCmd::Close);
    };
    let run = run(&program, &mut rx);
    let ended = tokio::time::timeout(Duration::from_secs(60), async {
        tokio::join!(run, queue(tx.clone(), &["one", "two"]), close)
    });
    assert_eq!(ended.await.expect("the close ends it"), (true, 0, ()));
    assert_eq!(started.elapsed(), Duration::from_secs(5) + CLOSE_TIMEOUT);
}

/// What was typed right before a close still goes out to a program that reads, every piece of it.
#[tokio::test(start_paused = true)]
async fn a_close_lets_the_input_before_it_go_out() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let program = Program::new(Some(CLOSE_TIMEOUT / 10));
    let close = async {
        tokio::time::sleep(CLOSE_TIMEOUT / 20).await;
        let _ = tx.send(ShellCmd::Close);
    };
    let started = Instant::now();
    let run = run(&program, &mut rx);
    let ended = tokio::join!(run, queue(tx.clone(), &["one", "two", "three"]), close);
    assert_eq!(ended, (true, 3, ()));
    assert_eq!(program.got(), ["one", "two", "three"]);
    assert!(started.elapsed() < CLOSE_TIMEOUT, "and nothing waits after the last one");
}

/// All of it together gets the time of one close, however many pieces wait.
#[tokio::test(start_paused = true)]
async fn many_slow_pieces_do_not_hold_a_close_up() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let program = Program::new(Some(CLOSE_TIMEOUT * 2 / 3));
    let _ = tx.send(ShellCmd::Close);
    let started = Instant::now();
    let run = run(&program, &mut rx);
    let ended = tokio::join!(run, queue(tx.clone(), &["one", "two", "three"]));
    assert_eq!((ended, program.got()), ((true, 1), vec!["one".to_string()]));
    assert_eq!(started.elapsed(), CLOSE_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn the_last_resize_during_a_send_follows_it_and_a_broken_send_ends_all() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let program = Program::new(Some(Duration::from_secs(1)));
    let resize = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = tx.send(ShellCmd::Resize(80, 24));
        let _ = tx.send(ShellCmd::Resize(100, 30));
    };
    let run = run(&program, &mut rx);
    let ended = tokio::join!(run, queue(tx.clone(), &["one", "broken", "two"]), resize);
    assert_eq!(ended, (false, 1, ()), "the connection broke");
    assert_eq!(program.got(), ["one", "100x30"]);
}

/// A resize gets no more time than the input: one that is stuck when the close comes, one that
/// comes after it, and one that waited for a send.
#[tokio::test(start_paused = true)]
async fn a_stuck_resize_does_not_hold_a_close_up() {
    let second = Duration::from_secs(1);
    for (resize_at, close_at, pieces) in
        [(0, 5, vec![]), (5, 5, vec![]), (1, 5, vec!["one"]), (0, 5, vec!["one"])]
    {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let program = Program { slow_resize: None, ..Program::new(Some(second * 2)) };
        let started = Instant::now();
        let resize = async {
            tokio::time::sleep(second * resize_at).await;
            let _ = tx.send(ShellCmd::Resize(80, 24));
        };
        let close = async {
            tokio::time::sleep(second * close_at).await;
            let _ = tx.send(ShellCmd::Close);
        };
        let input = async {
            for piece in &pieces {
                let (sent, _taken) = oneshot::channel();
                let _ = tx.send(ShellCmd::Input(piece.as_bytes().to_vec(), sent));
            }
        };
        let run = run(&program, &mut rx);
        let ended = tokio::time::timeout(second * 60, async {
            tokio::join!(run, resize, close, input).0
        });
        let case = (resize_at, close_at, pieces.len());
        assert_eq!(ended.await, Ok(true), "{case:?}: the close ends it");
        assert_eq!(started.elapsed(), second * close_at + CLOSE_TIMEOUT, "{case:?}");
    }
}

/// Input that comes while a resize is on its way follows it, and a close then ends at once.
#[tokio::test(start_paused = true)]
async fn input_during_a_resize_is_not_lost() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let slow = Some(CLOSE_TIMEOUT / 10);
    let program = Program { slow_resize: slow, ..Program::new(slow) };
    let _ = tx.send(ShellCmd::Resize(80, 24));
    let close = async {
        tokio::time::sleep(CLOSE_TIMEOUT / 20).await;
        let _ = tx.send(ShellCmd::Close);
    };
    let started = Instant::now();
    let run = run(&program, &mut rx);
    let ended = tokio::join!(run, queue(tx.clone(), &["one", "two"]), close);
    assert_eq!(ended, (true, 2, ()));
    assert_eq!(program.got(), ["80x24", "one", "two"]);
    assert!(started.elapsed() < CLOSE_TIMEOUT);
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
