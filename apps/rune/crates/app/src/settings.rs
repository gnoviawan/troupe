//! The app settings driver: `model::settings` fed by the shared `settings/app` read, its
//! effects carried to the host (the shared write, the idle-window and time-limit routes, the
//! shell panels),
//! and the window's look (theme, appearance, zoom) read back from the record after each step.
//! The Settings window itself is `settings_view`.

use client::http::{HttpError, HttpRequest, Method};
use model::settings::routes::Request;
use model::settings::time_limits::TimeLimits;
use model::settings::{self, Effect, Event, IdleWindow, Panel, Read, Timeout};
use model::shell_layout::Event as Layout;
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;
use crate::sync::Shared;

/// A settings request in flight: an idle-window read or push (a push carries its epoch), or a
/// time-limit read or push (`/host/acp-time-limits`).
#[derive(Clone, Debug, PartialEq)]
pub enum IdleFetch {
    Read,
    Push(u64),
    LimitsRead,
    LimitPush(Timeout),
}

impl State {
    pub(crate) fn settings_step(&mut self, event: Event) {
        let effects = settings::step(&mut self.settings, event);
        self.settings_run(effects);
        self.read_settings_look();
    }

    /// One setting, written as `useUpdateAppSetting` does, or kept on this device when it is part
    /// of the look (`look`). Only the key reaches the log: a value
    /// can hold secrets, such as a terminal profile's environment.
    pub(crate) fn set_setting(&mut self, key: &str, value: Value) {
        if crate::look::is_field(key) {
            return self.set_look(serde_json::Map::from_iter([(key.to_owned(), value)]));
        }
        log::info!("[settings] {key} changed");
        self.settings_step(Event::UpdateSetting(key.to_owned(), value));
    }

    /// The boot read of `settings/app` answered: `None` is a failed read with its code.
    pub(crate) fn settings_loaded(&mut self, read: Result<Option<Value>, String>) {
        let read = match read {
            Ok(Some(value)) => Read::Found(value),
            Ok(None) => Read::Missing,
            Err(code) => Read::Failed(code),
        };
        self.settings_step(Event::Loaded {
            read,
            system_dark: system_dark(),
        });
        self.look_adopt();
    }

    fn settings_run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                // The web client's debounce coalesces a burst of edits; a write per edit is
                // the same last-writer-wins result.
                Effect::Write { record, .. } => self.write_shared(Shared::AppSettings, Value::Object(record)),
                Effect::PushTimeout { timeout, secs } => {
                    log::debug!("[settings] {} sent to the host", timeout.op());
                    self.idle_request(Request::PushTimeout { timeout, secs }, IdleFetch::LimitPush(timeout));
                }
                Effect::ReadIdleWindow => self.idle_request(Request::ReadIdleWindow, IdleFetch::Read),
                Effect::PushIdleWindow { secs, epoch } => {
                    if self.settings.idle_push_is_current(epoch) {
                        self.idle_request(Request::PushIdleWindow { secs }, IdleFetch::Push(epoch));
                    }
                }
                Effect::ShowPanel { panel, visible } => {
                    let event = match panel {
                        Panel::Rail => Layout::SetRailExpanded(json!(visible)),
                        Panel::SidePanel => Layout::SetSidePanelVisible(json!(visible)),
                        Panel::SshSection => Layout::SetSshSectionVisible(json!(visible)),
                    };
                    self.layout_step(event);
                }
                Effect::Log { level, source, message } => match level {
                    model::Level::Error => log::error!("[{source}] {message}"),
                    model::Level::Warn => log::warn!("[{source}] {message}"),
                    model::Level::Info => log::info!("[{source}] {message}"),
                },
            }
        }
    }

    fn idle_request(&mut self, request: Request, tag: IdleFetch) {
        let http = http_request(&request);
        match &mut self.session.host {
            Some(host) => host.request(http, Fetch::Settings(tag)),
            None => log::debug!("[settings] no host for {}", http.path),
        }
    }

    pub(crate) fn idle_replied(&mut self, tag: IdleFetch, result: Result<Value, HttpError>) {
        match (tag, result) {
            (IdleFetch::Read, Ok(reply)) => {
                let live = serde_json::from_value::<IdleWindow>(reply).map_err(|e| format!("agent idle window response had no data: {e}"));
                self.settings_step(Event::IdleWindowRead(live));
            }
            (IdleFetch::Read, Err(e)) => self.settings_step(Event::IdleWindowRead(Err(message(&e)))),
            (IdleFetch::Push(_), Ok(_)) => {}
            (IdleFetch::Push(_), Err(e)) => self.settings_step(Event::IdleWindowPushFailed(message(&e))),
            (IdleFetch::LimitsRead, result) => {
                self.settings_ui.time_limits_reading = false;
                self.time_limits_read(result);
            }
            // Every answer to a push carries the limits now in force.
            (IdleFetch::LimitPush(_), Ok(reply)) => self.time_limits_read(Ok(reply)),
            (IdleFetch::LimitPush(timeout), Err(e)) => {
                match &e {
                    // A view-only connection cannot change host settings, and the boot push
                    // sends the saved choice again: not an error.
                    HttpError::Refused { code, .. } if code == "FORBIDDEN" => {
                        log::debug!("[settings] {} refused: this connection is view-only", timeout.op());
                    }
                    _ => log::warn!("[settings] {} failed: {}", timeout.op(), message(&e)),
                }
                // Read what the host uses instead, once for however many pushes failed.
                if !self.settings_ui.time_limits_reading {
                    self.settings_ui.time_limits_reading = true;
                    self.idle_request(Request::ReadTimeLimits, IdleFetch::LimitsRead);
                }
            }
        }
    }

    /// The host's answer for the limits in force; a failed read leaves the rows without notes.
    fn time_limits_read(&mut self, result: Result<Value, HttpError>) {
        match result.map_err(|e| message(&e)).and_then(|reply| TimeLimits::parse(&reply)) {
            Ok(limits) => self.settings_ui.time_limits = Some(limits),
            Err(why) => {
                log::warn!("[settings] could not read the ACP time limits: {why}");
                self.settings_ui.time_limits = None;
            }
        }
    }

    /// The look, and the zoom the record holds now.
    fn read_settings_look(&mut self) {
        self.read_look();
        if let Some(k) = self.settings.get("uiZoomLevel").as_f64() {
            self.zoom = ui::Zoom::new(k as f32);
        }
    }
}

/// The HTTP request a settings route stands for.
fn http_request(request: &Request) -> HttpRequest {
    let route = request.route();
    HttpRequest {
        method: if route.post { Method::Post } else { Method::Get },
        path: route.path.to_owned(),
        body: route.body,
        command_id: None,
    }
}

/// The text an `AcpTransportError` carries for a failed request.
fn message(error: &HttpError) -> String {
    match error {
        HttpError::Refused { message, .. } => message.clone(),
        HttpError::Network(detail) => detail.clone(),
        HttpError::InProgress => error.to_string(),
    }
}

/// The OS appearance a stored `system` resolves to (`getSystemAppearance`).
#[cfg(target_arch = "wasm32")]
pub(crate) fn system_dark() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .is_none_or(|m| m.matches())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn system_dark() -> bool {
    true
}
