//! The flusher thread: it publishes what the reader buffers, ends when the
//! reader ends, and costs nothing while the terminal is quiet.

use super::*;

struct Flusher {
    pending: Arc<Mutex<Vec<u8>>>,
    ready: Arc<Condvar>,
    done: Arc<AtomicBool>,
    output: tokio::sync::broadcast::Receiver<TerminalOutputChunk>,
    thread: std::thread::JoinHandle<()>,
    #[cfg(target_os = "linux")]
    tid: libc::pid_t,
}

impl Flusher {
    fn start() -> Self {
        let pending = Arc::new(Mutex::new(Vec::new()));
        let ready = Arc::new(Condvar::new());
        let done = Arc::new(AtomicBool::new(false));
        let (tx, output) = tokio::sync::broadcast::channel(1024);
        let (tid_tx, tid_rx) = std::sync::mpsc::channel();
        let (p, r, d) = (pending.clone(), ready.clone(), done.clone());
        let thread = std::thread::spawn(move || {
            #[cfg(target_os = "linux")]
            let tid = unsafe { libc::syscall(libc::SYS_gettid) } as libc::pid_t;
            #[cfg(not(target_os = "linux"))]
            let tid = ();
            tid_tx.send(tid).expect("test waits for the tid");
            PtyManager::flusher_loop(
                p,
                r,
                d,
                Arc::new(tx),
                Arc::new(RwLock::new(std::collections::VecDeque::new())),
                Arc::new(AtomicUsize::new(0)),
                Arc::new(AtomicU64::new(0)),
                None,
                "flusher-test".to_string(),
            );
        });
        #[cfg_attr(
            not(target_os = "linux"),
            allow(clippy::let_unit_value, unused_variables)
        )]
        let tid = tid_rx.recv().expect("flusher thread started");
        Self {
            pending,
            ready,
            done,
            output,
            thread,
            #[cfg(target_os = "linux")]
            tid,
        }
    }

    fn write(&self, bytes: &[u8]) {
        self.pending.lock().unwrap().extend_from_slice(bytes);
        self.ready.notify_one();
    }

    /// Ends the reader side, joins the thread and returns everything published.
    fn finish(mut self) -> Vec<u8> {
        {
            let _pending = self.pending.lock().unwrap();
            self.done.store(true, Ordering::Release);
        }
        self.ready.notify_one();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.thread.is_finished() {
            assert!(Instant::now() < deadline, "the flusher never ended");
            std::thread::sleep(Duration::from_millis(1));
        }
        self.thread.join().expect("flusher thread");
        let mut all = Vec::new();
        while let Ok(chunk) = self.output.try_recv() {
            all.extend(chunk.data);
        }
        all
    }

    /// How often the thread has gone to sleep since it started.
    #[cfg(target_os = "linux")]
    fn sleeps(&self) -> u64 {
        let status = std::fs::read_to_string(format!("/proc/self/task/{}/status", self.tid))
            .expect("flusher thread status");
        status
            .lines()
            .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))
            .and_then(|count| count.trim().parse().ok())
            .expect("voluntary_ctxt_switches")
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_quiet_terminal_never_wakes_its_flusher() {
    let flusher = Flusher::start();
    std::thread::sleep(Duration::from_millis(100));
    let before = flusher.sleeps();
    std::thread::sleep(Duration::from_millis(500));
    let woke = flusher.sleeps() - before;
    // Waking every FLUSH_INTERVAL would be about 125 times.
    assert!(woke <= 2, "the idle flusher woke {woke} times in 500 ms");
    assert!(flusher.finish().is_empty());
}

#[test]
fn every_byte_is_published_in_order_and_the_last_write_is_not_lost() {
    let flusher = Flusher::start();
    let mut expected = Vec::new();
    for n in 0..500u32 {
        let line = format!("{n}\n").into_bytes();
        flusher.write(&line);
        expected.extend(line);
        if n % 50 == 0 {
            std::thread::sleep(Duration::from_millis(6));
        }
    }
    assert_eq!(flusher.finish(), expected);
}

#[test]
fn it_ends_when_the_reader_ends_without_output() {
    // Repeated, so the end also lands between the flusher's check and its wait.
    for _ in 0..200 {
        assert!(Flusher::start().finish().is_empty());
    }
}

#[test]
fn a_burst_is_sent_in_batches_not_per_write() {
    let mut flusher = Flusher::start();
    let start = Instant::now();
    for _ in 0..1000 {
        flusher.write(b"x");
        std::thread::sleep(Duration::from_micros(20));
    }
    let intervals = start.elapsed().as_millis() / FLUSH_INTERVAL.as_millis();
    let mut chunks = 0;
    while flusher.output.try_recv().is_ok() {
        chunks += 1;
    }
    assert!(
        chunks <= intervals + 2,
        "{chunks} chunks in {intervals} intervals"
    );
    flusher.finish();
}
