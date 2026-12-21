//! Runtime state shared by the browser host's view, controls and socket replies.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::browser::{ControlState, LocalDevServer, SessionState};
use rune::{Pixels, PointerPress, TextEdit};
use serde_json::Value;
use ui::browser::DragBox;

use super::annotate_drag::AnnotateDrag;
use super::console_gate::ReloadGate;
/// One CSS-pixel rectangle selected in the page overlay, with the viewport data needed to scale it into screenshot pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub viewport_width: Option<f64>,
    pub dpr: Option<f64>,
}

/// Why a viewport screenshot was requested.
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenshotPurpose {
    Visible,
    Area { rect: CaptureRect, token: u64 },
}

use super::controls::{FilePick, FindBar};

/// Why a loopback port probe was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeKind {
    /// Open or navigate once the port accepts a connection.
    Gate,
    /// Clear the offline page and load the page once the port accepts one.
    Recover,
}

/// One `browser_check_local_port` call. `seq` drops a reply after a newer probe.
#[derive(Clone, Debug, PartialEq)]
pub struct PortProbe {
    pub tab_id: String,
    pub url: String,
    pub host: String,
    pub port: u16,
    pub seq: u64,
    pub notify: bool,
    pub kind: ProbeKind,
}

/// Pending `/ws` calls made by the browser pane host.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserWsPending {
    Open { tab_id: String },
    Attach { tab_id: String, host_tab_id: String },
    /// `generation` is the pane's console generation when the navigate was sent.
    Navigate { tab_id: String, generation: u64 },
    History { tab_id: String },
    Clipboard { tab_id: String, action: String },
    Close { host_tab_id: String },
    Resize { tab_id: String },
    /// `tracked_move` is this call's id when it holds the pane's move slot.
    Input { tab_id: String, tracked_move: Option<u64> },
    Console { tab_id: String, generation: u64 },
    Zoom { tab_id: String },
    Find { tab_id: String, query: String },
    Dialog { tab_id: String },
    FileChooser { tab_id: String },
    LocalServers,
    /// `browser_check_local_port` before a loopback navigation, or while the
    /// offline page waits for that port.
    CheckPort(PortProbe),
    DebugEval {
        tab_id: String,
        expression: String,
    },
    AnnotationInject {
        tab_id: String,
        tool: String,
        epoch: Option<u64>,
    },
    AnnotationCmd {
        tab_id: String,
    },
    AnnotationOutbox {
        tab_id: String,
        /// The document epoch the poll was sent on; a reply for another
        /// document is dropped.
        epoch: Option<u64>,
        /// [`PaneRuntime::annotation_outbox_poll`] of this request; only the
        /// latest poll's reply frees the in-flight slot.
        poll: u64,
        /// [`PaneRuntime::page_focus_seq`] when the poll was sent; a focus
        /// report older than the latest focus-moving input is not trusted.
        focus_seq: u64,
    },
    Screenshot {
        tab_id: String,
        purpose: ScreenshotPurpose,
        restore_overlay: bool,
    },
}

/// One console message observed in a host browser tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserConsoleEntry {
    pub seq: u64,
    /// The host document epoch this message came from.
    pub epoch: Option<u64>,
    pub level: String,
    pub text: String,
    pub source: Option<String>,
}

/// Live runtime state of one browser pane tab.
pub struct PaneRuntime {
    pub pixels: Pixels,
    pub has_frame: bool,
    pub project_id: String,
    pub session_id: Option<String>,
    pub host_tab_id: Option<String>,
    pub watching: bool,
    pub opening: bool,
    pub last_size: Option<(u32, u32, bool)>,
    pub measured: (f32, f32),
    pub status_note: Option<String>,
    pub url_edit: TextEdit,
    pub url_dirty: bool,
    /// The in-page find bar, while open.
    pub find: Option<FindBar>,
    /// The prompt dialog's answer field.
    pub prompt_edit: TextEdit,
    /// Whether `prompt_edit` was primed for the dialog now shown.
    pub dialog_seen: bool,
    /// The file chooser the context menu opened, while open.
    pub file_pick: Option<FilePick>,
    /// The zoom factor last sent to the page, re-sent after a load since
    /// the host applies it to the document.
    pub applied_zoom: f64,
    /// A pane another view draws (an HTML file's preview), not a workspace tab: the
    /// workspace's tab reconciling leaves it alone and its owner closes it.
    pub embedded: bool,
    /// The latest navigation asked for while `browser_tab_open` was on its way (the
    /// `browser_tab_navigate` fields, `url` or `preview`); sent once the host tab exists.
    pub queued_nav: Option<Value>,
    /// The empty-tab start page URL field.
    pub start_edit: TextEdit,
    /// Whether the page debug console drawer is open.
    pub debug_open: bool,
    /// The debug console expression field.
    pub debug_edit: TextEdit,
    /// `(input, ok, text)` rows shown in the debug console.
    pub debug_entries: Vec<(bool, bool, String)>,
    /// Console messages the host observed in the page, oldest first.
    pub console: Vec<BrowserConsoleEntry>,
    /// The host log cursor already read.
    pub console_cursor: u64,
    /// The next time (State::now, seconds) the owning view may poll the console.
    pub console_next_poll: f64,
    /// The page generation the console shows, bumped by every reload and host
    /// tab so a reply of an earlier page is dropped.
    pub console_generation: u64,
    /// The newest host document epoch a tab view or console entry has reported.
    /// Host `seq` survives navigation, so this is the local lower bound even
    /// when a commit projection and a console reply arrive out of order.
    pub console_epoch: Option<u64>,
    /// Which entries the latest preview reload keeps out (those of the document
    /// it replaced).
    pub console_reload: ReloadGate,
    /// Entries a pending reload keeps out until it settles, oldest first.
    pub console_held: Vec<BrowserConsoleEntry>,
    /// The `reload` value of the latest preview shown in this host tab.
    pub console_last_reload: Option<u64>,
    /// Whether the annotation bundle was injected for the current document.
    pub annotation_injected: bool,
    /// A `browser_tab_annotation_outbox` request is in flight.
    pub annotation_outbox_inflight: bool,
    /// Counts outbox polls sent, so a late reply to an older poll cannot
    /// free the slot of the one now in flight.
    pub annotation_outbox_poll: u64,
    /// Whether the page's focused element takes typed text (an input,
    /// textarea, editable region, frame, or the overlay's comment field), as
    /// the overlay outbox last reported. `None` until a report arrives for
    /// the current focus; annotate letter shortcuts only fire on `Some(false)`.
    pub page_takes_text: Option<bool>,
    /// Bumped by each forwarded input that can move page focus (pointer or
    /// touch press, a non-text key), which also clears `page_takes_text`.
    pub page_focus_seq: u64,
    /// Next `now_u64()` millisecond at which the overlay outbox may be polled.
    pub annotation_next_poll_ms: u64,
    /// Latest applied ruler-guide stream snapshot `(stream, revision)`.
    pub guide_revision: Option<(String, f64)>,
    /// Bumped by each loopback port probe so an older reply cannot win.
    pub probe_seq: u64,
    /// A `browser_check_local_port` call is in flight.
    pub probe_inflight: bool,
    /// `State::now` (seconds) when the offline page may probe again.
    pub next_probe_at: f64,
    /// The address the host was already showing when the offline page opened.
    /// A later view of that same address is stale. Any other address is a
    /// real navigation (Back, a redirect, an agent) and replaces the page.
    pub stale_host_url: Option<String>,
    /// The call id of the pointer or touch move to this tab that awaits its
    /// reply. Moves go one at a time so a press never queues behind a backlog
    /// of hover moves, and only this call's reply frees the slot.
    pub in_flight_move: Option<u64>,
    /// The newest move made while one was in flight, sent when it settles.
    /// Any other input sends it first, untracked, so the page sees the final position.
    pub queued_move: Option<Value>,
    /// The newest screencast frame of this pump, still encoded: a newer frame
    /// replaces it, so only the one that gets shown is decoded.
    pub pending_frame: Option<String>,
    /// The drag of a box-drawing annotation tool, while one is held.
    pub annotate_drag: Option<AnnotateDrag>,
    /// Where the pane draws `annotate_drag`'s box.
    pub drag_box: DragBox,
}

impl PaneRuntime {
    pub(super) fn new(project_id: String, url: &str) -> Self {
        Self {
            pixels: Pixels::new(),
            has_frame: false,
            project_id,
            session_id: None,
            host_tab_id: None,
            watching: false,
            opening: false,
            last_size: None,
            measured: (0.0, 0.0),
            status_note: None,
            url_edit: TextEdit::new(url),
            url_dirty: false,
            find: None,
            prompt_edit: TextEdit::new(""),
            dialog_seen: false,
            file_pick: None,
            applied_zoom: 1.0,
            embedded: false,
            queued_nav: None,
            start_edit: TextEdit::new(""),
            debug_open: false,
            debug_edit: TextEdit::new(""),
            debug_entries: Vec::new(),
            console: Vec::new(),
            console_cursor: 0,
            console_next_poll: 0.0,
            console_generation: 0,
            console_epoch: None,
            console_reload: ReloadGate::Open,
            console_held: Vec::new(),
            console_last_reload: None,
            annotation_injected: false,
            annotation_outbox_inflight: false,
            annotation_outbox_poll: 0,
            page_takes_text: None,
            page_focus_seq: 0,
            annotation_next_poll_ms: 0,
            guide_revision: None,
            probe_seq: 0,
            probe_inflight: false,
            next_probe_at: 0.0,
            stale_host_url: None,
            in_flight_move: None,
            queued_move: None,
            pending_frame: None,
            annotate_drag: None,
            drag_box: DragBox::default(),
        }
    }

    /// Forgets the moves sent to a host tab that is gone or unreachable: their
    /// replies may never come, and a queued one must not reach the next page.
    pub fn forget_moves(&mut self) {
        self.in_flight_move = None;
        self.queued_move = None;
    }
}

#[derive(Default)]
pub struct BrowserUi {
    pub session: SessionState,
    pub control: ControlState,
    pub panes: BTreeMap<String, PaneRuntime>,
    /// Currently focused browser tab id (for IME, keyboard shortcuts, and clipboard).
    pub focused: Option<String>,
    /// Loopback development servers the host detected for browser start pages.
    pub local_servers: Vec<LocalDevServer>,
    /// Open right-click context menu `(tab_id, pointer_press)`.
    pub menu: Option<(String, PointerPress)>,
    /// Where in the viewport (its own points) the latest context menu opened.
    pub menu_point: Option<(f32, f32)>,
    /// Visible browser tab ids captured during the latest `view` pass.
    pub(crate) visible_now: RefCell<BTreeSet<String>>,
    /// Visible browser tab ids as of the last `pump_browsers` sync.
    pub(crate) reported_visible: BTreeSet<String>,
    /// Whether the app was rendered in phone layout on the latest `view` pass.
    pub(crate) phone_now: RefCell<bool>,
    /// Strings queued to write to the system clipboard on the next `pump_browsers(tx)`.
    pub(crate) pending_copy: Vec<String>,
    /// Rich clipboard writes (screenshot PNGs) queued for the next `pump_browsers(tx)`.
    pub(crate) pending_copy_rich: Vec<rune::ClipboardContent>,
    /// External URLs queued to open in the system browser on the next `pump_browsers(tx)`.
    pub(crate) pending_open_url: Vec<String>,
    /// Embedded panes drawn in the latest `view` pass; `sync_browser_panes` adds them to
    /// the visible set.
    pub(crate) embedded_now: RefCell<BTreeSet<String>>,
    /// Panes closed while their `browser_tab_open` was on its way, with the owner
    /// `(projectId, sessionId)` the host needs to close the tab its reply names.
    pub(crate) closed_opening: BTreeMap<String, (String, Option<String>)>,
    /// The page each restored browser tab was saved at, by browser label, until its pane
    /// exists and the tab is shown, when it opens the page (`createTab(id, tab.url)`).
    pub(crate) restored: BTreeMap<String, String>,
}

impl BrowserUi {
    /// Finds the local tab id backing a server `host_tab_id`.
    #[must_use]
    pub fn tab_for_host(&self, host_tab_id: &str) -> Option<String> {
        if self.panes.contains_key(host_tab_id) {
            return Some(host_tab_id.to_owned());
        }
        self.panes
            .iter()
            .find(|(_, rt)| rt.host_tab_id.as_deref() == Some(host_tab_id))
            .map(|(id, _)| id.clone())
    }
}

/// Whether `event` is a pointer or touch move, which a newer move supersedes.
pub(super) fn is_move(event: &Value) -> bool {
    matches!(event.get("kind").and_then(Value::as_str), Some("pointer" | "touch"))
        && event.get("action").and_then(Value::as_str) == Some("move")
}

/// Whether forwarding `event` to the page can move its focus: a pointer or
/// touch press, or a key that types no visible character (Tab, Enter, Space,
/// arrows), since those can activate controls. Typed letters keep focus where
/// it is, so they leave the last focus report valid.
pub(super) fn moves_page_focus(event: &Value) -> bool {
    let field = |name: &str| event.get(name).and_then(Value::as_str).unwrap_or("");
    match field("kind") {
        "pointer" => field("action") == "down",
        "touch" => field("action") == "start",
        "key" => {
            field("action") == "down"
                && !event
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|t| !t.is_empty() && !t.chars().any(char::is_whitespace))
        }
        _ => false,
    }
}
