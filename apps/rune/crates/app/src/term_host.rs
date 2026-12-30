//! The app's `/terminal/ws` link and the terminals' cells. The machine is `client::terminal`;
//! each attached terminal's output feeds a `troupe_term::Term` here, which the view locks to
//! draw.
//!
//! Native: the link and the parser run on one thread, so a flood of output never blocks the
//! window; the view only reads the cells. Web: the page has one thread, so `drain` parses a
//! bounded slice of the queued output per frame and wakes the page for the rest.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use client::terminal::{self, Command, Output};
use client::{CallId, Config};
use rune::Waker;
use serde_json::json;
use troupe_protocol::terminal::{TerminalStateSnapshot, WebTerminalRequestType};
use troupe_term::Term;

pub type Cells = Arc<Mutex<Term>>;
type Shared = Arc<Mutex<BTreeMap<String, Slot>>>;

/// One open terminal: its cells, and the text it starts with (a restored tab's history), which
/// a replay from the start keeps.
struct Slot {
    cells: Cells,
    history: Vec<String>,
}

/// What the link reports to the app.
#[derive(Debug)]
pub enum TermEvent {
    /// A terminal's cells changed.
    Changed(String),
    /// The link attached to a terminal, which is in this state now. Its changes while the link
    /// was away sent no event here.
    Attached(String, TerminalStateSnapshot),
    /// Anything else the machine said (replies, lifecycle events, lost claims, status).
    Link(Output),
}

/// What React writes after a replay that lost output (`web-terminal-api.ts`).
const GAP_MARKER: &str = "\x1b[33m\r\n[output gap \u{2014} some history was evicted]\r\n\x1b[0m";

/// Calls the link makes on its own (writing the terminal's replies to the PTY) count down
/// from here, so their replies never meet an app call.
const OWN_CALLS: CallId = 1 << 62;

/// What the link does with a terminal's bytes and its own calls.
struct Feed {
    shared: Shared,
    next_own: CallId,
}

impl Feed {
    fn new(shared: Shared) -> Feed {
        Feed { shared, next_own: OWN_CALLS }
    }

    fn cells(&self, id: &str) -> Option<Cells> {
        self.shared.lock().ok()?.get(id).map(|slot| slot.cells.clone())
    }

    fn history(&self, id: &str) -> Vec<String> {
        self.shared.lock().ok().and_then(|map| map.get(id).map(|slot| slot.history.clone())).unwrap_or_default()
    }

    /// Parses `bytes` into the terminal's cells in slices, so the view never waits long for the
    /// lock, and returns the write call carrying the terminal's answers, if it answered.
    fn absorb(&mut self, id: &str, reset: bool, bytes: &[u8]) -> Option<Command> {
        let cells = self.cells(id)?;
        let mut replies = Vec::new();
        let history = if reset { self.history(id) } else { Vec::new() };
        if reset && let Ok(mut term) = cells.lock() {
            let (cols, rows, scrollback) = (term.cols() as u16, term.rows() as u16, term.scrollback());
            *term = Term::with_scrollback(cols, rows, scrollback);
            crate::term_history::fill(&mut term, &history);
        }
        for slice in bytes.chunks(16 * 1024) {
            let Ok(mut term) = cells.lock() else { return None };
            term.advance(slice);
            replies.extend(term.take_replies());
        }
        if replies.is_empty() {
            return None;
        }
        self.next_own += 1;
        let data = String::from_utf8_lossy(&replies).into_owned();
        Some(Command::Call {
            call: self.next_own,
            kind: WebTerminalRequestType::Write,
            payload: json!({ "terminalId": id, "data": data }),
            ledgered: true,
        })
    }

    /// Sorts one machine output: bytes go to the cells (and the answers back to the PTY), the
    /// rest to the app. Replies to the link's own calls are dropped.
    fn output(&mut self, output: Output, events: &mut Vec<TermEvent>, writes: &mut Vec<Command>) {
        let (id, reset, bytes) = match output {
            Output::Data { terminal_id, bytes, .. } => (terminal_id, false, bytes),
            Output::Replay { terminal_id, reset, mut bytes, gap, snapshot } => {
                events.push(TermEvent::Attached(terminal_id.clone(), snapshot));
                if gap {
                    log::info!("[term] {terminal_id} replay lost output; the screen may be incomplete");
                    bytes.extend_from_slice(GAP_MARKER.as_bytes());
                }
                (terminal_id, reset, bytes)
            }
            Output::Reply { call, result } if call > OWN_CALLS => {
                if let Err(e) = result {
                    log::warn!("[term] writing a terminal's answer failed: {}", e.code);
                }
                return;
            }
            other => return events.push(TermEvent::Link(other)),
        };
        if let Some(write) = self.absorb(&id, reset, &bytes) {
            writes.push(write);
        }
        if !events.iter().any(|e| matches!(e, TermEvent::Changed(c) if *c == id)) {
            events.push(TermEvent::Changed(id));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
    use std::thread;
    use std::time::Duration;

    use client::native::Driver;

    use super::*;

    const SLICE: Duration = Duration::from_millis(8);

    pub struct TermHost {
        commands: Sender<Command>,
        events: Receiver<TermEvent>,
        shared: Shared,
    }

    impl TermHost {
        /// `awaits_route`: the link dials nothing before its first [`Command::Route`].
        pub fn connect(config: Config, wake: Waker, awaits_route: bool) -> TermHost {
            let (commands, inbox) = mpsc::channel::<Command>();
            let (outbox, events) = mpsc::channel();
            let shared = Shared::default();
            let mut feed = Feed::new(shared.clone());
            thread::Builder::new()
                .name("troupe-terminal".into())
                .spawn(move || {
                    let mut driver =
                        Driver::new(terminal::TerminalClient::new(config).awaiting_route(awaits_route));
                    driver.start();
                    loop {
                        loop {
                            match inbox.try_recv() {
                                Ok(command) => driver.command(command),
                                Err(TryRecvError::Empty) => break,
                                Err(TryRecvError::Disconnected) => {
                                    driver.stop();
                                    return;
                                }
                            }
                        }
                        let (mut batch, mut writes) = (Vec::new(), Vec::new());
                        let mut wait = SLICE;
                        while let Some(output) = driver.next(wait) {
                            feed.output(output, &mut batch, &mut writes);
                            wait = Duration::ZERO;
                        }
                        for write in writes {
                            driver.command(write);
                        }
                        if batch.is_empty() {
                            continue;
                        }
                        for event in batch {
                            if outbox.send(event).is_err() {
                                return;
                            }
                        }
                        wake();
                    }
                })
                .expect("spawn the /terminal/ws thread");
            TermHost { commands, events, shared }
        }

        pub fn send(&mut self, command: Command) {
            if self.commands.send(command).is_err() {
                log::warn!("[term] the /terminal/ws thread is gone; command dropped");
            }
        }

        pub fn drain(&mut self, _now: f64) -> Vec<TermEvent> {
            self.events.try_iter().collect()
        }

        pub fn open(&mut self, id: &str, cols: u16, rows: u16, scrollback: usize, history: Vec<String>) -> Cells {
            open(&self.shared, id, cols, rows, scrollback, history)
        }

        pub fn forget(&mut self, id: &str) {
            if let Ok(mut map) = self.shared.lock() {
                map.remove(id);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use client::Event;
    use client::web::WebDriver;

    use super::*;

    /// The bytes an output carries for the parser.
    fn output_len(output: &Output) -> usize {
        match output {
            Output::Data { bytes, .. } | Output::Replay { bytes, .. } => bytes.len(),
            _ => 0,
        }
    }

    /// Output bytes parsed per frame on the page's one thread.
    const BUDGET: usize = 256 * 1024;
    /// The most output bytes left waiting for later frames. A frame parses past its budget
    /// rather than let a flood grow the queue without bound.
    const MAX_BACKLOG: usize = 4 * 1024 * 1024;

    /// How long the page was hidden. The browser's event notes it, because a phone can freeze a
    /// hidden page before the app runs again.
    #[derive(Default)]
    struct Away {
        /// When the page was hidden, in milliseconds by the wall clock.
        hidden_at: Cell<Option<f64>>,
        /// The seconds it was away, once it is back and until the link is told.
        returned: Cell<Option<f64>>,
    }

    impl Away {
        fn follow(away: &Rc<Away>, wake: Waker) -> Option<crate::host::VisibilityListener> {
            let away = away.clone();
            let note = move || {
                let now = js_sys::Date::now();
                if crate::host::page_hidden() {
                    if away.hidden_at.get().is_none() {
                        away.hidden_at.set(Some(now));
                    }
                } else if let Some(at) = away.hidden_at.take() {
                    // The longest time counts when the link hasn't heard of the one before.
                    away.returned.set(Some(((now - at) / 1000.0).max(away.returned.get().unwrap_or(0.0))));
                    wake();
                }
            };
            // A page that opened hidden.
            note();
            crate::host::VisibilityListener::install(note)
        }
    }

    pub struct TermHost {
        driver: WebDriver<terminal::TerminalClient>,
        queued: Vec<Command>,
        started: bool,
        wake: Waker,
        shared: Shared,
        feed: Feed,
        /// Output waiting for a frame's parse budget, in arrival order.
        backlog: VecDeque<Output>,
        /// The output bytes in `backlog`.
        backlog_bytes: usize,
        armed: Option<f64>,
        away: Rc<Away>,
        _listener: Option<crate::host::VisibilityListener>,
    }

    impl TermHost {
        /// `awaits_route`: the link dials nothing before its first [`Command::Route`].
        pub fn connect(config: Config, wake: Waker, awaits_route: bool) -> TermHost {
            let notify = wake.clone();
            let shared = Shared::default();
            let client = terminal::TerminalClient::new(config).awaiting_route(awaits_route);
            let (away, wake_on_return) = (Rc::<Away>::default(), wake.clone());
            TermHost {
                driver: WebDriver::new(client, Rc::new(move || notify())),
                queued: Vec::new(),
                started: false,
                wake,
                feed: Feed::new(shared.clone()),
                shared,
                backlog: VecDeque::new(),
                backlog_bytes: 0,
                armed: None,
                _listener: Away::follow(&away, wake_on_return),
                away,
            }
        }

        pub fn send(&mut self, command: Command) {
            self.queued.push(command);
            (self.wake)();
        }

        pub fn drain(&mut self, now: f64) -> Vec<TermEvent> {
            let mut outputs = Vec::new();
            if !self.started {
                self.started = true;
                outputs.extend(self.driver.pump(Some(Event::Start), now));
            }
            if let Some(away_s) = self.away.returned.take() {
                outputs.extend(self.driver.pump(Some(Event::Command(Command::Returned { away_s })), now));
            }
            for command in std::mem::take(&mut self.queued) {
                outputs.extend(self.driver.pump(Some(Event::Command(command)), now));
            }
            outputs.extend(self.driver.pump(None, now));
            self.backlog_bytes += outputs.iter().map(output_len).sum::<usize>();
            self.backlog.extend(outputs);
            let (mut events, mut writes, mut spent) = (Vec::new(), Vec::new(), 0);
            while spent < BUDGET || self.backlog_bytes > MAX_BACKLOG {
                let Some(output) = self.backlog.pop_front() else { break };
                let len = output_len(&output);
                spent += len;
                self.backlog_bytes -= len;
                self.feed.output(output, &mut events, &mut writes);
            }
            if spent > BUDGET {
                log::debug!("[term] parsed {spent} bytes this frame to keep the backlog under {MAX_BACKLOG}");
            }
            for write in writes {
                self.send(write);
            }
            if !self.backlog.is_empty() {
                (self.wake)();
            }
            self.arm(now);
            events
        }

        pub fn open(&mut self, id: &str, cols: u16, rows: u16, scrollback: usize, history: Vec<String>) -> Cells {
            open(&self.shared, id, cols, rows, scrollback, history)
        }

        pub fn forget(&mut self, id: &str) {
            if let Ok(mut map) = self.shared.lock() {
                map.remove(id);
            }
        }

        fn arm(&mut self, now: f64) {
            use wasm_bindgen::JsCast;
            use wasm_bindgen::closure::Closure;
            let Some(due) = self.driver.next_wake() else { return };
            if self.armed.is_some_and(|armed| armed <= due && armed > now) {
                return;
            }
            self.armed = Some(due);
            let wake = self.wake.clone();
            let ms = ((due - now).max(0.0) * 1000.0).ceil() as i32 + 1;
            let fire = Closure::once_into_js(move || wake());
            if let Some(window) = web_sys::window()
                && let Err(e) = window.set_timeout_with_callback_and_timeout_and_arguments_0(fire.unchecked_ref(), ms)
            {
                log::warn!("[term] setTimeout failed: {e:?}");
            }
        }
    }
}

/// The cells of terminal `id`, made at `cols` x `rows` with `scrollback` lines the first time.
/// A later open keeps the buffer the terminal already has.
fn open(shared: &Shared, id: &str, cols: u16, rows: u16, scrollback: usize, history: Vec<String>) -> Cells {
    let mut map = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let slot = map.entry(id.to_owned()).or_insert_with(|| {
        let mut term = Term::with_scrollback(cols, rows, scrollback);
        crate::term_history::fill(&mut term, &history);
        Slot { cells: Arc::new(Mutex::new(term)), history }
    });
    slot.cells.clone()
}

#[cfg(test)]
#[path = "term_host_tests.rs"]
mod tests;

pub use imp::TermHost;
