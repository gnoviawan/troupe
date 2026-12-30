//! Checks of the app an event routine watches. A check never starts a run
//! while one of the routine is active, outside its hours or over its hourly
//! limit; what is new then waits on the app's list. Logs carry ids, counts
//! and reasons, never what the app answered.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::look::LookGate;
use super::{mcp, new_run, nodes, Engine};
use crate::automation::events::{self, AppItems, EventTrigger, Found};
use crate::automation::mcp::{is_literal, literal_argument, Literal, McpFailure, McpServerEntry};
use crate::automation::model::{Automation, Purpose, RunTrigger};
use crate::automation::scope::{Scope, MISSED_AFTER_MS};
use crate::automation::store::{PollOutcome, StoreResult};
use crate::automation::template::RenderContext;

const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const HOUR_MS: i64 = 60 * 60 * 1000;
/// A burst of items, however large, starts at most this many runs an hour.
pub(super) const MAX_RUNS_PER_HOUR: u32 = 6;

pub(in crate::automation) const APP_NOT_CONNECTED: &str = "app_not_connected";
pub(in crate::automation) const APP_SIGN_IN_NEEDED: &str = "app_sign_in_needed";
pub(in crate::automation) const APP_TOOL_MISSING: &str = "app_tool_missing";
pub(in crate::automation) const APP_TOOL_NOT_READ_ONLY: &str = "app_tool_not_read_only";
pub(in crate::automation) const APP_UNAVAILABLE: &str = "app_unavailable";
pub(in crate::automation) const APP_CHECK_FAILED: &str = "app_check_failed";

impl Engine {
    /// Looks in the background when `automation` waits for something to happen.
    /// `false` when it runs at a time, and so runs now. A new kind of event does
    /// not build until it is named here: taken for a time, it would start the
    /// agent at every look.
    pub(super) fn only_looks(
        self: &Arc<Self>,
        automation: &Automation,
        scheduled_for: i64,
    ) -> bool {
        match automation.event() {
            None => return false,
            Some(EventTrigger::AppItems(_)) => self.start_poll(automation.clone(), scheduled_for),
            Some(EventTrigger::Page(_)) => {
                self.start_page_look(automation.clone(), scheduled_for);
            }
        }
        true
    }

    /// Checks `automation`'s app in the background; `scheduled_for` is the
    /// slot that was claimed.
    pub(super) fn start_poll(self: &Arc<Self>, automation: Automation, scheduled_for: i64) {
        let engine = Arc::clone(self);
        self.tasks.spawn(async move {
            if let Err(error) = engine.poll(&automation, scheduled_for).await {
                log::error!("[Automation] check of {} failed: {error}", automation.id);
            }
            // The next check moved, whatever this one found.
            engine.notify(&automation.project_id, Some(&automation.id));
        });
    }

    async fn poll(
        self: &Arc<Self>,
        automation: &Automation,
        scheduled_for: i64,
    ) -> StoreResult<()> {
        let id = &automation.id;
        let Some(EventTrigger::AppItems(source)) = automation.event() else {
            return Ok(());
        };
        let now = self.now_ms();
        let paused = Scope::member(&automation.project_id).is_some_and(|member| {
            self.member_chats
                .as_ref()
                .is_some_and(|chats| chats.paused(&member))
        });
        if paused || now - scheduled_for > MISSED_AFTER_MS {
            self.store.mark_events_missed(id)?;
        }
        if paused {
            log::debug!("[Automation] check of {id} left out: paused");
            return Ok(());
        }
        let state = self.store.event_state(id)?;
        // The first check starts nothing, so it does not wait for the hours:
        // what arrives until they begin is then new.
        let first = state.baselined_at.is_none();
        let may_check = if automation.purpose == Purpose::Look {
            self.may_look(automation, first).await?
        } else {
            first || self.may_fire(automation, source, now)?
        };
        if !may_check {
            return Ok(());
        }
        let looked = tokio::select! {
            looked = self.look(automation, source, scheduled_for) => looked,
            () = self.shutdown.cancelled() => return Ok(()),
        };
        match looked {
            Ok(found) => self.take(automation, state.generation, &found, scheduled_for),
            Err(reason) => {
                let now = self.now_ms();
                let run = new_run(automation, RunTrigger::Event, scheduled_for, now);
                let recorded =
                    self.store
                        .fail_poll(automation, state.generation, &run, &reason, now)?;
                log::warn!(
                    "[Automation] check of {id} failed ({}; recorded: {recorded})",
                    code(&reason)
                );
                Ok(())
            }
        }
    }

    fn may_fire(&self, automation: &Automation, source: &AppItems, now: i64) -> StoreResult<bool> {
        let id = &automation.id;
        let waits = if !source.active_at(now) {
            "outside its hours"
        } else if self.active.lock().contains_key(id) || self.store.has_active_run(id)? {
            "a run is active"
        } else if self.store.event_runs_since(id, now - HOUR_MS)? >= MAX_RUNS_PER_HOUR {
            "it ran too often this hour"
        } else {
            return Ok(true);
        };
        log::debug!("[Automation] check of {id} left out: {waits}");
        Ok(false)
    }

    /// The app's list now, or why there is none: a stop reason.
    async fn look(
        &self,
        automation: &Automation,
        source: &AppItems,
        scheduled_for: i64,
    ) -> Result<Vec<Found>, String> {
        let project_id = &automation.project_id;
        let root = self.root_of(project_id)?;
        let server = self
            .mcp
            .server(project_id, &source.server_id)
            .ok_or_else(|| APP_NOT_CONNECTED.to_string())?;
        let started = Instant::now();
        let looked = self
            .call_app(project_id, &server, &root, source, scheduled_for)
            .await;
        log::info!(
            "[Automation] checked MCP {} tool {} for {}: {} in {} ms",
            server.server_id,
            source.tool,
            automation.id,
            match &looked {
                Ok(found) => format!("{} item(s)", found.len()),
                Err(code) => (*code).to_string(),
            },
            started.elapsed().as_millis()
        );
        looked.map_err(|code| format!("{code}: {}", server.name))
    }

    async fn call_app(
        &self,
        project_id: &str,
        server: &McpServerEntry,
        root: &Path,
        source: &AppItems,
        scheduled_for: i64,
    ) -> Result<Vec<Found>, &'static str> {
        let output = self
            .read_app(project_id, server, root, source, scheduled_for)
            .await?;
        events::read_found(source, &output)
    }

    /// What `source`'s tool answers now, for a person who is choosing what
    /// to watch. It is held to the limits of a check and records nothing.
    pub(in crate::automation) async fn sample_app(
        &self,
        project_id: &str,
        source: &AppItems,
    ) -> Result<Value, &'static str> {
        let server = self
            .mcp
            .server(project_id, &source.server_id)
            .ok_or(APP_NOT_CONNECTED)?;
        let root = self.root_of(project_id).map_err(|_| APP_UNAVAILABLE)?;
        self.read_app(project_id, &server, &root, source, self.now_ms())
            .await
    }

    /// Calls `source`'s tool, which must say that it only reads.
    async fn read_app(
        &self,
        project_id: &str,
        server: &McpServerEntry,
        root: &Path,
        source: &AppItems,
        scheduled_for: i64,
    ) -> Result<Value, &'static str> {
        let arguments = self
            .app_arguments(project_id, server, source, scheduled_for)
            .await
            .ok_or(APP_CHECK_FAILED)?;
        let call =
            self.mcp
                .client()
                .call_read_tool(&server.config, Some(root), &source.tool, arguments);
        let outcome = match tokio::time::timeout(CHECK_TIMEOUT, call).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(McpFailure::AuthRequired)) => return Err(APP_SIGN_IN_NEEDED),
            Ok(Err(McpFailure::UnknownTool)) => return Err(APP_TOOL_MISSING),
            Ok(Err(McpFailure::NotReadOnly)) => return Err(APP_TOOL_NOT_READ_ONLY),
            Ok(Err(McpFailure::Unavailable(_))) | Err(_) => return Err(APP_UNAVAILABLE),
        };
        self.mcp.record(project_id, server, outcome.tools.clone());
        let output = mcp::output(outcome, self.http.body_cap()).map_err(|_| APP_CHECK_FAILED)?;
        Ok(events::unwrap_text(output))
    }

    /// `None` when an argument does not fit what the tool declares.
    async fn app_arguments(
        &self,
        project_id: &str,
        server: &McpServerEntry,
        source: &AppItems,
        scheduled_for: i64,
    ) -> Option<Map<String, Value>> {
        let schema = if source.arguments.iter().any(is_literal) {
            self.mcp
                .input_schema(project_id, server, &source.tool)
                .await
        } else {
            None
        };
        let outputs = HashMap::new();
        let ctx = RenderContext {
            scheduled_for,
            trigger: RunTrigger::Event,
            outputs: &outputs,
            secrets: None,
            frame: None,
        };
        let mut arguments = Map::new();
        for argument in &source.arguments {
            let literal = schema
                .as_ref()
                .map_or(Literal::Render, |schema| literal_argument(schema, argument));
            let value = match literal {
                Literal::Render => nodes::render(&argument.value, &ctx).ok()?,
                Literal::Typed(value) => value,
                Literal::Mismatch(_) => return None,
            };
            arguments.insert(argument.name.clone(), value);
        }
        Some(arguments)
    }

    /// Takes note of `found` and starts a run for what is new.
    fn take(
        self: &Arc<Self>,
        automation: &Automation,
        generation: i64,
        found: &[Found],
        scheduled_for: i64,
    ) -> StoreResult<()> {
        let id = &automation.id;
        // Held until the run is known, so a manual run cannot start between.
        let active = self.active.lock();
        if self.shutdown.is_cancelled() {
            return Ok(());
        }
        let busy = active.contains_key(id) || self.store.has_active_run(id)?;
        let now = self.now_ms();
        // The hours may have ended while the app answered.
        let over = if automation.purpose == Purpose::Look {
            match self.look_gate(automation)? {
                LookGate::Quiet => return Ok(()),
                LookGate::Held => true,
                LookGate::Open => false,
            }
        } else {
            let hours = automation.event().and_then(EventTrigger::active_hours);
            hours.is_some_and(|hours| !hours.contains(now))
        };
        // Read again: another check may have been the first one meanwhile.
        if (busy || over) && self.store.event_state(id)?.baselined_at.is_some() {
            return Ok(());
        }
        let run = new_run(automation, RunTrigger::Event, scheduled_for, now);
        match self
            .store
            .commit_poll(automation, generation, found, run, now)?
        {
            PollOutcome::Fired(run) => {
                let items = run.event.as_ref().map_or(0, |event| event.count);
                log::info!("[Automation] {items} new item(s) for {id}");
                self.begin(active, automation, &run);
            }
            PollOutcome::Baselined(items) => {
                log::info!("[Automation] {id} starts with {items} item(s) already seen");
            }
            PollOutcome::Missed(_) => {
                log::info!("[Automation] skipped what {id} missed");
            }
            PollOutcome::Stale => {
                log::info!("[Automation] {id} changed during its check");
            }
            PollOutcome::Quiet => {}
        }
        Ok(())
    }
}

/// A stop reason without the app's name.
fn code(reason: &str) -> &str {
    reason.split(':').next().unwrap_or_default()
}
