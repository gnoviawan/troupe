//! Engine-agnostic core: tab registry, consent, verb dispatch, reply
//! shaping and boundary logging. Drives engines only through the
//! [`BrowserEngine`] port; never touches platform crates.

mod actionability;
mod actions;
pub mod authz;
pub mod boundary;
mod consent;
mod dialogs;
pub(crate) mod dispatch;
mod downloads;
mod events;
mod frames;
mod input_actions;
mod link_hops;
pub(crate) mod local_files;
mod observe;
mod overlay;
mod page_events;
pub mod ports;
mod profile;
mod reply;
mod sensitive_gate;
pub mod sensitivity;
mod stop;
pub(crate) mod surface;
mod tabs;
mod teardown;
#[cfg(test)]
pub mod test_support;
mod uploads;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Url};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

pub use boundary::BrowserError;
pub use dispatch::{expected_args_text, schema, ToolSchema};
pub(crate) use events::TabProjection;
pub use reply::{
    Success, ERR_CAPABILITY, ERR_CONFIRMATION, ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_STALE_REF,
    ERR_TAB_NOT_FOUND, ERR_TIMEOUT,
};
pub use tabs::TabView;
#[cfg(any(test, feature = "conformance"))]
pub use teardown::session_dir;

use super::budgets::Deadline;
use super::engine::events::{DownloadSize, NavPolicy, NavVerdict, TabEvent, TabEvents, TabRole};
use super::engine::{self, BrowserEngine, EngineFacts};
use super::{BrowserCall, BrowserHost, HostFuture, TabConsolePage, TabCreateError};
use crate::acp::events as acp_events;
use crate::browser_tab_manager::{BrowserBounds, BrowserTabManager};
use crate::web::EventSink;
use authz::{DenyReason, HopVerdict};
use consent::ConsentGate;
use ports::{PermissionRequest, PolicyStore};
use reply::PageData;
use surface::{PaneSurface, TabSurface};
use tabs::{FirstLoad, TabRegistry};

const EVENT_STOP_CHANGED: &str = "acp:browser_stop_changed";
/// The viewport an agent tab the host builds itself starts at, as the
/// pane's `browser_tab_open` default; an attached pane resizes it.
const HOSTED_AGENT_TAB_SIZE: (f64, f64) = (1280.0, 800.0);

/// The session's host-stamped project id.
pub type ProjectResolver = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// The folder a session works in: the only tree its uploads come from.
pub type RootResolver = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// Host services the desktop browser host consumes.
pub struct HostServices {
    pub permissions: Arc<dyn PermissionRequest>,
    /// The project allow-list the gate reads, and where "always allow for
    /// this project" is written.
    pub policy: Arc<dyn PolicyStore>,
    pub project_of: ProjectResolver,
    pub root_of: RootResolver,
}

/// Desktop host: owns the tab registry and drives the pane's webviews
/// through the platform engine adapter and the tab surface.
pub struct DesktopBrowserHost {
    me: Weak<DesktopBrowserHost>,
    surface: Arc<dyn TabSurface>,
    engine: Arc<dyn BrowserEngine>,
    sinks: Vec<Arc<dyn EventSink>>,
    gate: ConsentGate,
    policy: Arc<dyn PolicyStore>,
    project_of: ProjectResolver,
    root_of: RootResolver,
    downloads: downloads::Downloads,
    registry: Arc<Mutex<TabRegistry>>,
    events: UnboundedSender<(String, TabEvent)>,
    nav_policy: Arc<dyn NavPolicy>,
    overlay: Mutex<overlay::OverlayState>,
}

impl DesktopBrowserHost {
    pub fn new(
        app: AppHandle,
        tabs: Arc<BrowserTabManager>,
        sinks: Vec<Arc<dyn EventSink>>,
        services: HostServices,
    ) -> Arc<Self> {
        let engine = engine::desktop_engine(tabs.clone());
        let traits = engine.facts().traits;
        log::info!(
            "[browser-agent] engine registered (isolated_world={}, background_render={})",
            traits.isolated_world,
            traits.background_render
        );
        let surface: Arc<dyn TabSurface> = Arc::new(PaneSurface { app, tabs });
        teardown::spawn_startup_sweep(surface.clone());
        Self::with_parts(surface, engine, sinks, services)
    }

    /// A host over a windowless tab surface and its engine: the server's
    /// Chromium (`browser_automation::hosted`).
    pub(crate) fn hosted(
        surface: Arc<dyn TabSurface>,
        engine: Arc<dyn BrowserEngine>,
        sinks: Vec<Arc<dyn EventSink>>,
        services: HostServices,
    ) -> Arc<Self> {
        teardown::spawn_startup_sweep(surface.clone());
        Self::with_parts(surface, engine, sinks, services)
    }

    fn with_parts(
        surface: Arc<dyn TabSurface>,
        engine: Arc<dyn BrowserEngine>,
        sinks: Vec<Arc<dyn EventSink>>,
        services: HostServices,
    ) -> Arc<Self> {
        let registry = Arc::new(Mutex::new(TabRegistry::default()));
        let (tx, rx) = unbounded_channel();
        let consumer = (registry.clone(), surface.clone(), sinks.clone());
        let host = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            nav_policy: Arc::new(HopPolicy {
                surface: surface.clone(),
                host: me.clone(),
            }),
            surface,
            engine,
            sinks,
            gate: ConsentGate::new(services.permissions, services.policy.clone()),
            policy: services.policy,
            project_of: services.project_of,
            root_of: services.root_of,
            downloads: downloads::Downloads::default(),
            registry,
            events: tx,
            overlay: Mutex::new(overlay::OverlayState::default()),
        });
        let (registry, surface, sinks) = consumer;
        spawn(events::consume(
            rx,
            registry,
            surface,
            sinks,
            Arc::downgrade(&host),
        ));
        host
    }

    fn emit<T: Serialize>(&self, session_id: Option<&str>, name: &'static str, payload: &T) {
        acp_events::fan_out(&self.sinks, session_id, name, payload);
    }

    fn tab_events(&self, label: &str) -> TabEvents {
        let role = match tabs::parse_label(label) {
            Some(tabs::LabelKind::Agent) => TabRole::Agent,
            _ => TabRole::User,
        };
        TabEvents::new(label, self.events.clone(), self.nav_policy.clone()).with_role(role)
    }

    /// Build the webview for a renderer-requested tab and admit it to the
    /// registry once the engine confirmed it.
    async fn create_tab_inner(
        &self,
        label: &str,
        url: &str,
        bounds: BrowserBounds,
    ) -> Result<TabView, TabCreateError> {
        let first = self
            .registry
            .lock()
            .begin_create(label, url)
            .map_err(|refusal| TabCreateError {
                code: refusal.code(),
                message: refusal.message().to_string(),
            })?;
        let built = match self.data_store(label) {
            Ok(store) => {
                self.surface
                    .create(
                        label,
                        first.build_url(),
                        bounds,
                        self.tab_events(label),
                        store,
                    )
                    .await
            }
            Err(message) => Err(message),
        };
        if let Err(message) = built {
            self.registry
                .lock()
                .fail_create(label, "the browser engine did not create the tab");
            return Err(TabCreateError {
                code: "BROWSER_TAB_CREATE_FAILED",
                message,
            });
        }
        if let FirstLoad::ViaBlank(url) = first {
            if let Err(message) = self.load_page(label, url).await {
                self.registry
                    .lock()
                    .fail_create(label, "the tab could not load its page");
                self.surface.close(label).await;
                return Err(TabCreateError {
                    code: "BROWSER_TAB_CREATE_FAILED",
                    message,
                });
            }
        }
        let live = self.registry.lock().finish_create(label);
        if !live {
            // Closed while it was being built.
            self.surface.close(label).await;
            return Err(TabCreateError {
                code: "BROWSER_TAB_CLOSED",
                message: "the tab was closed while it was being created".to_string(),
            });
        }
        let (view, session) = {
            let registry = self.registry.lock();
            let session = registry
                .get(label)
                .and_then(|record| record.session_id().map(str::to_string));
            let view = registry.view(label).ok_or_else(|| TabCreateError {
                code: "BROWSER_TAB_CLOSED",
                message: "the tab closed during creation".to_string(),
            })?;
            (view, session)
        };
        let projection = TabProjection::Updated(view.clone());
        events::publish(
            self.surface.as_ref(),
            &self.sinks,
            session.as_deref(),
            &projection,
        );
        log::info!("[browser-tab] tab {} live", events::label_prefix(label));
        Ok(view)
    }

    /// Tell the clients that agent tab `label` of `session_id` opens at
    /// `url`. On the desktop pane the renderer builds the tab when it hears
    /// this. A windowless surface has no renderer: the host builds the tab
    /// itself and announces it once it is live, so a pane's attach finds it.
    /// The open's waiter (`expect_agent_tab`) hears the outcome either way.
    fn announce_agent_tab(&self, session_id: &str, label: &str, url: &str) {
        let event = tabs::BrowserAgentTabEvent {
            action: "open",
            tab_id: label.to_string(),
            url: Some(url.to_string()),
            session_id: session_id.to_string(),
        };
        if !self.surface.builds_agent_tabs() {
            self.emit(Some(session_id), tabs::EVENT_AGENT_TAB, &event);
            return;
        }
        let Some(host) = self.me.upgrade() else {
            return;
        };
        spawn(async move {
            let bounds = BrowserBounds {
                x: 0.0,
                y: 0.0,
                width: HOSTED_AGENT_TAB_SIZE.0,
                height: HOSTED_AGENT_TAB_SIZE.1,
            };
            let url = event.url.clone().unwrap_or_default();
            match host.create_tab_inner(&event.tab_id, &url, bounds).await {
                // A Stop that landed after the build went live closed it.
                Ok(_) if !host.registry.lock().get(&event.tab_id).is_some_and(|r| r.is_live()) => {}
                Ok(_) => host.emit(Some(&event.session_id), tabs::EVENT_AGENT_TAB, &event),
                Err(e) => log::warn!(
                    "[browser-agent] hosted agent tab {} not built: {}",
                    events::label_prefix(&event.tab_id),
                    e.code
                ),
            }
        });
    }

    /// Give up on agent tab `label` after its open timed out. The build
    /// may already be past `begin_create`, where dropping the pending
    /// request no longer stops it: closing the record makes a late
    /// `finish_create` refuse it, so it neither goes live nor is announced.
    async fn abandon_agent_tab(&self, label: &str) {
        if self.mark_agent_tab_abandoned(label) {
            self.surface.close(label).await;
        }
    }

    /// The registry half of [`Self::abandon_agent_tab`], for a caller that
    /// cannot await. Returns whether the webview still needs closing.
    fn mark_agent_tab_abandoned(&self, label: &str) -> bool {
        let mut registry = self.registry.lock();
        registry.forget_pending(label);
        registry.begin_close(label)
    }

    async fn destroy_tab_inner(&self, label: &str) {
        let closing = self.registry.lock().begin_close(label);
        if closing {
            self.surface.close(label).await;
        }
    }
}

/// Decides every navigation hop of every tab webview, once, on the UI
/// thread: the host perimeter for any tab, then the session's Stop latch
/// and origin authorization for an agent tab. The verdict is the one the
/// tab's `NavStarting` event reports.
struct HopPolicy {
    surface: Arc<dyn TabSurface>,
    host: Weak<DesktopBrowserHost>,
}

impl NavPolicy for HopPolicy {
    fn decide(&self, tab: &str, url: &Url) -> NavVerdict {
        if page_events::launches_external_app(url) {
            page_events::log_external_launch(tab);
            return NavVerdict::Deny;
        }
        let allowed = self.surface.allows_navigation(tab, url)
            && self
                .host
                .upgrade()
                .is_some_and(|host| host.agent_hop_allowed(tab, url, false));
        if allowed {
            NavVerdict::Allow
        } else {
            NavVerdict::Deny
        }
    }

    fn decide_frame(&self, tab: &str, url: &Url) -> NavVerdict {
        let allowed = url.scheme() != "file"
            || self
                .host
                .upgrade()
                .is_some_and(|host| host.agent_hop_allowed(tab, url, true));
        if allowed {
            NavVerdict::Allow
        } else {
            log::info!(
                "[browser-agent] frame blocked tab={}",
                events::label_prefix(tab)
            );
            NavVerdict::Deny
        }
    }

    fn holds_downloads(&self, tab: &str) -> bool {
        self.host.upgrade().is_some_and(|host| {
            host.registry
                .lock()
                .get(tab)
                .is_some_and(|record| record.session_id().is_some())
        })
    }

    fn download_starting(&self, tab: &str, url: &Url, suggested: &Path) -> Option<PathBuf> {
        self.host.upgrade()?.download_starting(tab, url, suggested)
    }

    fn download_progress(&self, tab: &str, path: &Path, size: DownloadSize) -> bool {
        self.host
            .upgrade()
            .is_some_and(|host| host.download_progress(tab, path, size))
    }

    fn download_finished(&self, tab: &str, path: &Path, success: bool) {
        if let Some(host) = self.host.upgrade() {
            host.download_finished(tab, path, success);
        }
    }
}

impl DesktopBrowserHost {
    /// Agent authorization for one hop. A user tab has none to pass; a
    /// label the registry no longer knows passes nothing. `frame` says the
    /// engine knows the hop is a child frame's; WebKit hooks see frames
    /// as hops too, without saying so.
    fn agent_hop_allowed(&self, tab_id: &str, url: &Url, frame: bool) -> bool {
        let owner = self
            .registry
            .lock()
            .get(tab_id)
            .map(|record| record.session_id().map(str::to_string));
        let session_id = match owner {
            Some(Some(session_id)) => session_id,
            Some(None) => return true,
            None => {
                log::info!(
                    "[browser-agent] navigation hop cancelled tab={} reason=unknown_tab",
                    events::label_prefix(tab_id)
                );
                return false;
            }
        };
        let tab = events::label_prefix(tab_id);
        if self.gate.is_stopped(&session_id) {
            log::info!("[browser-agent] navigation hop cancelled tab={tab} reason=stopped_by_user");
            return false;
        }
        match self.gate.check_hop(&session_id, url) {
            HopVerdict::Allow => {
                if self.gate.opened_unasked(&session_id, url) {
                    log::debug!(
                        "[browser-agent] navigation hop allowed without a prompt tab={tab}"
                    );
                }
                true
            }
            HopVerdict::Deny(reason) => {
                log::info!(
                    "[browser-agent] navigation hop cancelled tab={tab} reason={}",
                    reason.as_str()
                );
                if reason == DenyReason::FileNotGranted && !frame {
                    self.file_link_cancelled(tab_id, &session_id, url);
                }
                false
            }
            HopVerdict::Ungranted(..) => {
                log::info!(
                    "[browser-agent] navigation hop cancelled tab={tab} reason=ungranted_origin"
                );
                false
            }
        }
    }
}

impl DesktopBrowserHost {
    /// One admitted browser call: authorization, consent and the verb.
    async fn execute_admitted(
        &self,
        token: stop::StopToken,
        session_id: &str,
        call: BrowserCall,
        deadline: Deadline,
    ) -> Result<Success, BrowserError> {
        let mut call = call;
        let spec = dispatch::admit(&call.action, &mut call.args, self.engine.facts())?;
        if self.registry.lock().is_closing(session_id) {
            return Err(
                BrowserError::new(ERR_TAB_NOT_FOUND, "this session has ended")
                    .with_reason("session_ended"),
            );
        }
        self.refuse_if_blocked(session_id, spec.verb, &call.args)?;
        token
            .guard(async {
                self.authorize_call(&token, session_id, spec.verb, &call, deadline)
                    .await?;
                self.confirm_sensitive_call(&token, session_id, spec.verb, &call, deadline)
                    .await?;
                // After a consent wait the call may no longer have time to
                // run the verb: refuse it now rather than act after the
                // agent gave up.
                if !deadline.admits(spec.budget) {
                    return Err(BrowserError::new(
                        ERR_TIMEOUT,
                        format!(
                            "not enough time left in this call to run {}; call it again",
                            spec.name
                        ),
                    )
                    .with_reason("deadline"));
                }
                let done = self.act_watched(session_id, spec, call, deadline).await;
                let reads_page = |success: &Success| {
                    spec.verb == dispatch::Verb::Screenshot
                        || success
                            .page
                            .as_ref()
                            .is_some_and(PageData::carries_page_text)
                };
                if done.as_ref().is_ok_and(reads_page) {
                    self.gate.taint(session_id);
                }
                done
            })
            .await
    }
}

/// Run `fut` on the current tokio runtime when there is one (tests), else
/// on tauri's.
fn spawn<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(fut);
        }
        Err(_) => {
            tauri::async_runtime::spawn(fut);
        }
    }
}

impl BrowserHost for DesktopBrowserHost {
    fn execute<'a>(
        &'a self,
        session_id: &'a str,
        _agent_id: &'a str,
        call: BrowserCall,
        deadline: Deadline,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Success, BrowserError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let token = self.gate.begin(session_id)?;
            let released_at = self.overlay_call_started(session_id);
            let done = self.execute_admitted(token, session_id, call, deadline).await;
            self.overlay_call_finished(session_id, released_at, deadline)
                .await;
            done
        })
    }

    fn engine_facts(&self) -> EngineFacts {
        self.engine.facts().clone()
    }

    fn end_session(&self, session_id: &str) {
        if let Some(me) = self.me.upgrade() {
            let session_id = session_id.to_string();
            spawn(async move {
                me.teardown_session(&session_id).await;
            });
        }
    }


    fn create_tab<'a>(
        &'a self,
        label: &'a str,
        url: &'a str,
        bounds: BrowserBounds,
    ) -> HostFuture<'a, Result<TabView, TabCreateError>> {
        Box::pin(self.create_tab_inner(label, url, bounds))
    }

    fn destroy_tab<'a>(&'a self, label: &'a str) -> HostFuture<'a, ()> {
        Box::pin(self.destroy_tab_inner(label))
    }

    fn capture_tab_screenshot<'a>(
        &'a self,
        label: &'a str,
    ) -> HostFuture<'a, Result<Vec<u8>, String>> {
        Box::pin(async move {
            self.engine
                .screenshot(label)
                .await
                .map_err(|err| format!("screenshot failed: {:?}", err.kind))
        })
    }

    fn drain_annotation_outbox<'a>(
        &'a self,
        label: &'a str,
    ) -> HostFuture<'a, Result<Vec<serde_json::Value>, String>> {
        Box::pin(async move {
            let value = self
                .engine
                .evaluate(label, engine::assets::drain_annotation_outbox())
                .await
                .map_err(|err| format!("outbox drain failed: {:?}", err.kind))?;
            Ok(match value {
                serde_json::Value::Array(items) => items,
                _ => Vec::new(),
            })
        })
    }

    fn mount_annotation_overlay<'a>(
        &'a self,
        label: &'a str,
        nonce: &'a str,
        endpoint: Option<&'a str>,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let script = engine::assets::mount_annotation_overlay(label, nonce, endpoint);
            match self.engine.evaluate(label, script).await {
                Ok(serde_json::Value::Bool(true)) => Ok(()),
                Ok(_) => Err("annotation overlay did not mount".to_string()),
                Err(err) => Err(format!("annotation overlay mount failed: {:?}", err.kind)),
            }
        })
    }

    fn annotation_command<'a>(
        &'a self,
        label: &'a str,
        command: serde_json::Value,
    ) -> HostFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            let script = engine::assets::annotation_command(command);
            match self.engine.evaluate(label, script).await {
                Ok(value) => Ok(value == serde_json::Value::Bool(true)),
                Err(err) => Err(format!("annotation command failed: {:?}", err.kind)),
            }
        })
    }

    fn stop(&self, session_id: &str) -> bool {
        let first = self.gate.stop(session_id);
        log::info!(
            "[browser-agent] stopped by user session={}",
            crate::logging::redact_session_id(session_id)
        );
        self.emit(
            Some(session_id),
            EVENT_STOP_CHANGED,
            &json!({ "sessionId": session_id, "stopped": true }),
        );
        if let Some(me) = self.me.upgrade() {
            me.close_popups(session_id);
        }
        self.overlay_release(session_id, "stopped");
        first
    }

    fn turn_ended(&self, session_id: &str) {
        self.overlay_release(session_id, "turn_ended");
    }

    fn user_turn(&self, session_id: &str) {
        if self.gate.resume(session_id) {
            self.emit(
                Some(session_id),
                EVENT_STOP_CHANGED,
                &json!({ "sessionId": session_id, "stopped": false }),
            );
        }
    }

    fn tab_view(&self, label: &str) -> Option<TabView> {
        self.registry.lock().view(label)
    }

    fn tab_console<'a>(
        &'a self,
        label: &'a str,
        cursor: u64,
        limit: usize,
    ) -> HostFuture<'a, Result<TabConsolePage, String>> {
        Box::pin(async move {
            // Page-shim engines buffer the console in the page: pull it first,
            // as the agent's console verb does on every read.
            self.pull_console(label).await;
            self.console_page(label, cursor, limit)
        })
    }

    fn session_stopped(&self, session_id: &str) -> bool {
        self.gate.is_stopped(session_id)
    }

    fn answer_tab_dialog<'a>(
        &'a self,
        label: &'a str,
        dialog_id: u64,
        accept: bool,
        text: Option<String>,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.answer_held_dialog(label, Some(dialog_id), accept, text.as_deref())
                .await
                .map(drop)
                .map_err(|e| e.message)
        })
    }

    fn agent_tab_owner(&self, label: &str) -> Option<(String, String)> {
        if tabs::parse_label(label) != Some(tabs::LabelKind::Agent) {
            return None;
        }
        let session_id = {
            let registry = self.registry.lock();
            let record = registry.get(label)?;
            if !record.is_live() {
                return None;
            }
            record.session_id()?.to_string()
        };
        let project_id = (self.project_of)(&session_id);
        Some((session_id, project_id))
    }
}

#[cfg(test)]
mod tests;
