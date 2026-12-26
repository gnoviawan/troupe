//! What this client tells its host about itself: a crash (`POST /log/frontend-error`, as React's
//! `log-api.ts` reports an error) and how long opened chats took to show (React's
//! `chat-open-timing.ts`). The host decides whether any of it leaves the computer. On the web the
//! page reports the crash itself (`errorReporter` in `index.html`), because the app is gone.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use client::http::{HttpError, HttpRequest, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::bug_report::CRASH_KEY;
use crate::host::Fetch;
use crate::ids::now_ms;
use crate::push_storage::KeyValueStore;

const CLIENT: &str = if cfg!(target_arch = "wasm32") { "rune-web" } else { "rune-desktop" };

/// Quick opens in a row travel in one request (`REPORT_AFTER_MS`).
pub(crate) const REPORT_AFTER_SECS: f64 = 30.0;
/// Longer than any open that worked: the chat failed first, or the computer slept
/// (`MAX_LATENCY_MS`).
const MAX_LATENCY_MS: f64 = 60_000.0;

pub(crate) const UNSENT_CRASHES_KEY: &str = "troupe.unsentCrashes";
pub(crate) const RETRY_SECS: f64 = 60.0;
const MAX_UNSENT: usize = 5;
/// The host drops an older one.
const MAX_CRASH_AGE_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;
/// A clock set back by more says nothing about when the crash happened.
const MAX_CLOCK_STEP_MS: f64 = 1_000.0;
/// Room for far more frames than the host keeps.
const MAX_STACK_BYTES: usize = 24 * 1024;
const MAX_MESSAGE_BYTES: usize = 2 * 1024;

/// What a report was, for its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientReport {
    ChatsOpened,
    /// By its report id.
    Crash(String),
}

/// The opens of one computer's chats.
#[derive(Debug, Default)]
pub struct ChatOpens {
    /// The chat the user asked for last, and when.
    asked: RefCell<Option<(String, f64)>>,
    latencies: RefCell<Vec<f64>>,
    report_at: Cell<Option<f64>>,
}

impl ChatOpens {
    fn ask(&self, session_id: &str, now_ms: f64) {
        *self.asked.borrow_mut() = Some((session_id.to_owned(), now_ms));
    }

    /// The chat asked for gives way to something else before it was drawn.
    pub(crate) fn forget(&self) {
        self.asked.borrow_mut().take();
    }

    #[cfg(test)]
    pub(crate) fn is_waiting_for(&self, session_id: &str) -> bool {
        self.asked.borrow().as_ref().is_some_and(|(asked, _)| asked == session_id)
    }

    /// The view build drew the chat's messages. Called for every build, so the usual case is one
    /// comparison.
    pub(crate) fn shown(&self, session_id: &str) {
        let asked = self.asked.borrow_mut().take_if(|asked| asked.0 == session_id);
        if let Some((_, at)) = asked {
            let latency = now_ms() - at;
            if latency <= MAX_LATENCY_MS {
                self.latencies.borrow_mut().push(latency.max(0.0).round());
            }
        }
    }
}

/// A crash waiting for its host to take it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Crash {
    id: String,
    /// The computer the app showed when the crash was read: the choice to send is that host's.
    host: String,
    at_ms: f64,
    recovered: bool,
    message: String,
    location: Option<String>,
    stack: String,
    /// The build that crashed, which an update may have replaced since. Absent for a crash that
    /// an older app stored.
    version: Option<String>,
    os: Option<String>,
}

impl Crash {
    /// Reads the desktop's crash file (`logs::crash_text`).
    fn parse(text: &str, host: &str, recovered: bool) -> Option<Self> {
        let (head, rest) = text.split_once("\n\nMessage:\n")?;
        let line = |name: &str| head.lines().find_map(|line| line.strip_prefix(name));
        let at_ms = crate::git_history::parse_iso(line("Time: ")?)?;
        // `OS: linux x86_64`
        let os = line("OS: ").and_then(|os| os.split_whitespace().next());
        let (message, stack) = rest.split_once("\n\nBacktrace:\n").unwrap_or((rest, ""));
        let panicked = message.strip_prefix("panicked at ").and_then(|at| at.split_once(":\n"));
        let (location, message) = panicked.map_or((None, message), |(location, message)| (Some(location.to_owned()), message));
        Some(Self {
            id: crate::ids::uuid(),
            host: host.to_owned(),
            at_ms,
            recovered,
            message: head_of(message, MAX_MESSAGE_BYTES).to_owned(),
            location,
            stack: head_of(stack, MAX_STACK_BYTES).to_owned(),
            version: line("Version: ").map(str::to_owned),
            os: os.map(str::to_owned),
        })
    }

    fn request(&self, now_ms: f64) -> HttpRequest {
        HttpRequest {
            method: Method::Post,
            path: "/log/frontend-error".into(),
            body: Some(json!({
                "level": "error",
                "client": CLIENT,
                "source": if self.recovered { "rune.recovered-panic" } else { "rune.panic" },
                "message": self.message,
                "location": self.location,
                "stack": self.stack,
                "reportId": self.id,
                "ageMs": (now_ms - self.at_ms).max(0.0),
                "version": self.version,
                "os": self.os,
            })),
            command_id: None,
        }
    }
}

fn head_of(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The crashes no host has answered for yet. They outlive the app in the device's store.
#[derive(Debug, Default)]
pub struct ClientReports {
    unsent: Option<Vec<Crash>>,
    /// The store may still hold these, if it refused to drop them.
    answered: HashSet<String>,
    next_try: f64,
    #[cfg(test)]
    pub sent: Vec<HttpRequest>,
}

/// Whether the same request can end differently later. The host's own refusal is final.
fn may_be_taken_later(error: &HttpError) -> bool {
    match error {
        HttpError::Network(_) | HttpError::InProgress => true,
        HttpError::Refused { status, code, .. } => {
            *status == 401 || *status >= 500 || code == "RATE_LIMITED" || code == crate::host_plaintext::E2EE_ONLY_CODE
        }
    }
}

/// The crashes in the store, without an entry that does not read as one.
fn stored_crashes(store: &dyn KeyValueStore) -> Vec<Crash> {
    let kept = store.get_item(UNSENT_CRASHES_KEY).and_then(|kept| serde_json::from_str::<Vec<Value>>(&kept).ok());
    kept.unwrap_or_default().into_iter().filter_map(|crash| serde_json::from_value(crash).ok()).collect()
}

impl State {
    /// The user presses to open a chat: in a list, on a link or on a notification. One that is
    /// on screen has nothing to open.
    pub(crate) fn chat_open_asked(&mut self, session_id: &str) {
        let chat = &self.session.chat;
        if chat.drawn.borrow().iter().any(|drawn| drawn == session_id) {
            return;
        }
        chat.opens.ask(session_id, now_ms());
        if chat.opens.report_at.get().is_none() {
            chat.opens.report_at.set(Some(self.now + REPORT_AFTER_SECS));
        }
    }

    /// [`State::chat_open_asked`] for a crew member. One whose chat was never opened has none to
    /// time yet, and the chat asked for before is not on its way any more.
    pub(crate) fn member_chat_asked(&mut self, member: &str) {
        let chat = self.crew.members.iter().find(|m| m.id == member).and_then(|m| m.chat_id.clone());
        match chat {
            Some(chat) => self.chat_open_asked(&chat),
            None => self.session.chat.opens.forget(),
        }
    }

    fn send_report(&mut self, request: HttpRequest, report: ClientReport) {
        #[cfg(test)]
        self.client_reports.sent.push(request.clone());
        if let Some(host) = &mut self.session.host {
            host.request(request, Fetch::ClientReport(report));
        }
    }

    fn unsent_crashes(&mut self) -> &[Crash] {
        let store = self.push.store.as_ref();
        self.client_reports.unsent.get_or_insert_with(|| stored_crashes(store))
    }

    /// Changes the stored crashes. Every parked computer and every open app shares them, so the
    /// change starts from what the store holds now. The host takes a report ID once, so a crash
    /// that another one sent meanwhile may go again. False when the store refused the change.
    fn change_crashes(&mut self, change: impl FnOnce(&mut Vec<Crash>)) -> bool {
        let mut unsent = stored_crashes(self.push.store.as_ref());
        for crash in self.client_reports.unsent.take().unwrap_or_default() {
            if !unsent.iter().any(|kept| kept.id == crash.id) {
                unsent.push(crash);
            }
        }
        unsent.retain(|crash| !self.client_reports.answered.contains(&crash.id));
        change(&mut unsent);
        let kept = if unsent.is_empty() { None } else { serde_json::to_string(&unsent).ok() };
        self.client_reports.unsent = Some(unsent);
        let written = match kept {
            Some(kept) => self.push.store.set_item(UNSENT_CRASHES_KEY, &kept),
            None => self.push.store.remove_item(UNSENT_CRASHES_KEY),
        };
        if let Err(e) = &written {
            log::warn!("[client-reports] could not keep the unsent crashes on this device: {e}");
        }
        written.is_ok()
    }

    /// Takes the text of a crash file for the host the window shows. `recovered`: the crash
    /// screen caught the panic and the window kept running.
    pub(crate) fn report_crash_file(&mut self, text: &str, recovered: bool) {
        let Some(crash) = Crash::parse(text, &self.host_switcher.active_host_id, recovered) else {
            log::warn!("[client-reports] the crash file is not in the expected form; not reported");
            return;
        };
        self.change_crashes(|unsent| {
            unsent.push(crash);
            let over = unsent.len().saturating_sub(MAX_UNSENT);
            unsent.drain(..over);
        });
        self.client_reports.next_try = 0.0;
    }

    fn send_next_crash(&mut self, now: f64) -> Option<f64> {
        let no_host = self.session.host.is_none() && !cfg!(test);
        // The prompt says what happened before anything goes out.
        if self.unsent_crashes().is_empty() || no_host || self.overlays.is_open(CRASH_KEY) {
            return None;
        }
        if now < self.client_reports.next_try {
            return Some(self.client_reports.next_try);
        }
        let now_ms = now_ms();
        let datable = |crash: &Crash| (-MAX_CLOCK_STEP_MS..=MAX_CRASH_AGE_MS).contains(&(now_ms - crash.at_ms));
        if !self.unsent_crashes().iter().all(datable) {
            self.change_crashes(|unsent| unsent.retain(datable));
        }
        let host = self.host_switcher.active_host_id.clone();
        let crash = self.unsent_crashes().iter().find(|crash| crash.host == host)?;
        let (request, id) = (crash.request(now_ms), crash.id.clone());
        self.client_reports.next_try = now + RETRY_SECS;
        self.send_report(request, ClientReport::Crash(id));
        Some(self.client_reports.next_try)
    }

    /// The chat open times and the build that measured them. The web app has no version of its own:
    /// it has its host's, if that host served the page.
    fn chats_opened(&self, latencies: &[f64]) -> Value {
        #[cfg(target_arch = "wasm32")]
        let mut body = json!({ "page_age_ms": self.session.host.as_ref().and_then(|host| host.served_page_age_ms()) });
        #[cfg(not(target_arch = "wasm32"))]
        let mut body = json!({ "version": crate::settings_about::build_version(), "os": std::env::consts::OS });
        body["client"] = CLIENT.into();
        body["latencies_ms"] = latencies.into();
        body
    }

    fn send_chat_opens(&mut self, now: f64) -> Option<f64> {
        let opens = &self.session.chat.opens;
        let at = opens.report_at.get()?;
        if now < at {
            return Some(at);
        }
        opens.report_at.set(None);
        let latencies = opens.latencies.take();
        if !latencies.is_empty() {
            let request = HttpRequest {
                method: Method::Post,
                path: format!("{}/chats-opened", model::privacy::ROUTE),
                body: Some(self.chats_opened(&latencies)),
                command_id: None,
            };
            self.send_report(request, ClientReport::ChatsOpened);
        }
        None
    }

    pub(crate) fn client_reports_tick(&mut self, now: f64) -> Option<f64> {
        #[cfg(target_arch = "wasm32")]
        if let Some(host) = &self.session.host {
            host.publish_report_target();
        }
        let crash = self.send_next_crash(now);
        let opens = self.send_chat_opens(now);
        [crash, opens].into_iter().flatten().reduce(f64::min)
    }

    pub(crate) fn client_reported(&mut self, report: ClientReport, result: Result<Value, HttpError>) {
        match report {
            ClientReport::ChatsOpened => {
                if let Err(e) = result {
                    log::warn!("[client-reports] chat open times not reported: {}", crate::settings_policy::failure_of(e).code);
                }
            }
            ClientReport::Crash(id) => {
                if let Err(e) = result {
                    let again = may_be_taken_later(&e);
                    log::info!("[client-reports] crash not taken: {}; {}", crate::settings_policy::failure_of(e).code, if again { "it goes again" } else { "dropped" });
                    if again {
                        return;
                    }
                }
                self.client_reports.answered.insert(id);
                if self.change_crashes(|_| {}) {
                    self.client_reports.next_try = 0.0;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "client_reports_tests.rs"]
mod tests;
