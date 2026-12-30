//! Saving the visible project's terminal layout (`terminals/<projectId>`,
//! `useTerminalAutoSave`): the terminals its tabs show, under their names, so a restart
//! brings each one back as it was named.
//!
//! A change (a terminal opened, closed or renamed, another one made active) is saved
//! [`DEBOUNCE_SECS`] after the last one, as `writeDebounced` does. Rune web shares its device
//! id with React web, so the key is read again first and Rune's changes are merged into what
//! it holds then (`terminal_layout::merge`), trimmed under the host's cap, and written. A
//! write that failed for a transient reason is tried again, at most [`MAX_RETRIES`] times.

use std::collections::BTreeSet;

use model::persistence::terminal_layout::{self, STORE_VALUE_MAX_BYTES, Shown};
use model::workspace::Tab;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

/// `DEBOUNCE_MS`: how long a change waits for more before it is saved.
const DEBOUNCE_SECS: f64 = 0.5;
/// The first pause before a failed save is tried again; it doubles each time.
const RETRY_SECS: f64 = 2.0;
/// How many times a transiently failed save is tried again.
const MAX_RETRIES: u32 = 3;

/// What a save compares: the terminals shown with what Rune knows of each, the active one,
/// and the terminals Rune closed.
type Snapshot = (Vec<Shown>, Option<String>, BTreeSet<String>);

/// Where saving one project's terminal layout stands.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutSync {
    /// The terminals the user closed here, until a write without them lands.
    pub removed: BTreeSet<String>,
    /// What the key held at the last read or successful write.
    saved: Option<Snapshot>,
    /// What the visible project showed last frame, and when it last changed.
    seen: Option<(Snapshot, f64)>,
    /// The save in flight (its re-read, then its write), with what it saves.
    in_flight: Option<Snapshot>,
    /// A failed save's next try, and how many tries were made.
    retry: Option<(f64, u32)>,
    /// The list the write in flight sends: what the key holds once it is acknowledged.
    attempt: Option<Vec<Value>>,
    /// The layout could not be read: when to read it again, and how many reads failed.
    unread: Option<(f64, u32)>,
    /// Save although only output is new: the project is being left, or the app quits.
    output: bool,
}

impl LayoutSync {
    /// What the project showed last.
    fn last_seen(&self) -> Option<Snapshot> {
        self.seen.as_ref().map(|(seen, _)| seen.clone()).or_else(|| self.saved.clone())
    }
}

/// How many times a layout whose read failed is read again.
const MAX_REREADS: u32 = 5;

impl State {
    /// The layout read with the project's workspace record: what the key holds, which is the
    /// saved state from now on.
    pub(crate) fn terminal_layout_read(&mut self, project_id: &str, list: Option<&Value>) {
        let list = list.and_then(Value::as_array).cloned().unwrap_or_default();
        self.session.terms.layouts.insert(project_id.to_owned(), list);
        let sync = self.session.terms.layout_sync.entry(project_id.to_owned()).or_default();
        sync.saved = None;
        sync.seen = None;
        sync.retry = None;
        sync.unread = None;
    }

    /// The layout's read failed: it is read again after a pause that doubles, at most
    /// [`MAX_REREADS`] times. Until a read lands nothing is saved, so storage that was not
    /// read is never overwritten.
    pub(crate) fn terminal_layout_unread(&mut self, project_id: &str) {
        let now = self.now;
        let sync = self.session.terms.layout_sync.entry(project_id.to_owned()).or_default();
        let failed = sync.unread.map_or(0, |(_, n)| n);
        sync.unread = (failed < MAX_REREADS).then(|| (now + RETRY_SECS * f64::from(1 << failed), failed + 1));
    }

    /// The visible project's terminal tabs, in tab order, with what this client knows of each.
    fn shown_terminals(&self) -> Vec<Shown> {
        let mut seen = BTreeSet::new();
        model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Terminal { terminal_id, .. } if !terminal_id.is_empty() && seen.insert(terminal_id.clone()) => Some(terminal_id),
                _ => None,
            })
            .map(|id| {
                let session = self.session.terms.sessions.sessions.get(id);
                Shown {
                    id: id.clone(),
                    // A terminal this client does not hold (an SSH shell) keeps what was saved.
                    name: session.and_then(|_| self.session.terms.names.get(id).cloned()),
                    shell: session.map(|s| s.shell.clone()),
                    cwd: session.map(|s| s.cwd.clone()),
                }
            })
            .collect()
    }

    /// The visible project's active terminal: the active pane's tab, when it is a terminal.
    fn layout_active_terminal(&self) -> Option<String> {
        model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .find(|leaf| leaf.id == self.session.workspace.tree().active_pane_id)
            .and_then(|leaf| leaf.tabs.iter().find(|t| Some(t.id()) == leaf.active_tab_id.as_deref()))
            .and_then(|tab| match tab {
                Tab::Terminal { terminal_id, .. } => Some(terminal_id.clone()),
                _ => None,
            })
    }

    fn layout_snapshot(&self, project: &str) -> Snapshot {
        let removed = self.session.terms.layout_sync.get(project).map(|s| s.removed.clone()).unwrap_or_default();
        (self.shown_terminals(), self.layout_active_terminal(), removed)
    }

    /// Whether one of `project`'s terminals `tabs` shows other text than its saved entry holds.
    fn unsaved_output(&self, project: &str, tabs: &[Shown]) -> bool {
        let saved = self.session.terms.layouts.get(project).map(Vec::as_slice).unwrap_or_default();
        let texts = self.terminal_texts();
        tabs.iter().any(|tab| {
            let stored = terminal_layout::saved_output(saved, &tab.id);
            texts.get(&tab.id).is_some_and(|lines| stored != Some(terminal_layout::Printed::Lines(lines.clone())))
        })
    }

    /// Saves the visible project's layout, with what its terminals show, now rather than after
    /// its pause (the app is quitting, or the project is being left).
    pub(crate) fn flush_terminal_layout(&mut self) {
        // Sees what changed since the last frame.
        self.terminal_layout_tick();
        let Some(project) = self.session.workspace.project().map(str::to_owned) else { return };
        let output = self.unsaved_output(&project, &self.shown_terminals());
        if let Some(sync) = self.session.terms.layout_sync.get_mut(&project) {
            sync.output |= output;
            if let Some((_, since)) = &mut sync.seen {
                *since = f64::NEG_INFINITY;
            }
            if let Some((at, _)) = &mut sync.retry {
                *at = f64::NEG_INFINITY;
            }
        }
        self.terminal_layout_tick();
    }

    /// The app is quitting: what the terminals of the other projects printed since their project
    /// was left is saved too, as their shells may end with it.
    pub(crate) fn flush_hidden_terminal_layouts(&mut self) {
        for project in self.hidden_layouts() {
            let Some(tabs) = self.session.terms.layout_sync.get(&project).and_then(LayoutSync::last_seen).map(|seen| seen.0) else { continue };
            let output = self.unsaved_output(&project, &tabs);
            if let Some(sync) = self.session.terms.layout_sync.get_mut(&project) {
                sync.output |= output;
                if let Some((at, _)) = &mut sync.retry {
                    *at = f64::NEG_INFINITY;
                }
            }
        }
        self.hidden_layouts_tick();
    }

    /// The projects that were shown here and aren't now.
    fn hidden_layouts(&self) -> Vec<String> {
        let visible = self.session.workspace.project();
        let known = |id: &String| self.session.terms.layouts.contains_key(id) && self.project_by_id(id).is_some();
        self.session.terms.layout_sync.keys().filter(|id| Some(id.as_str()) != visible && known(id)).cloned().collect()
    }

    /// Goes on with the saves of projects that were left before theirs was through. Their tabs
    /// are the ones they had then.
    fn hidden_layouts_tick(&mut self) -> Option<f64> {
        if self.session.status != client::link::Status::Live {
            return None;
        }
        let mut next: Option<f64> = None;
        for project in self.hidden_layouts() {
            let now = self.now;
            let Some(sync) = self.session.terms.layout_sync.get_mut(&project) else { continue };
            let Some(tabs) = sync.last_seen().filter(|_| sync.in_flight.is_none()) else { continue };
            let due = match sync.retry {
                Some((at, _)) => at,
                None if sync.output || sync.saved.as_ref() != Some(&tabs) => now,
                None => continue,
            };
            if now < due {
                next = Some(next.map_or(due, |at| at.min(due)));
                continue;
            }
            sync.in_flight = Some(tabs);
            sync.output = false;
            let key = self.device_key(&terminal_layout::key(&project));
            self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::RefreshTerminalLayout(project));
        }
        next
    }

    /// Each frame: saves what is due. Returns when it wants to run next.
    pub(crate) fn terminal_layout_tick(&mut self) -> Option<f64> {
        let hidden = self.hidden_layouts_tick();
        let shown = self.shown_layout_tick();
        [hidden, shown].into_iter().flatten().reduce(f64::min)
    }

    /// Starts saving the visible project's layout once a change has settled for
    /// [`DEBOUNCE_SECS`], or a failed save's pause is over. Nothing is saved before the layout
    /// was read. Returns when it wants to run next.
    fn shown_layout_tick(&mut self) -> Option<f64> {
        let project = self.session.workspace.project().map(str::to_owned)?;
        if self.session.status != client::link::Status::Live {
            return None;
        }
        if !self.session.terms.layouts.contains_key(&project) {
            let sync = self.session.terms.layout_sync.get_mut(&project)?;
            let (at, tries) = sync.unread?;
            if self.now < at {
                return Some(at);
            }
            // In flight: a failure schedules the next read.
            sync.unread = Some((f64::INFINITY, tries));
            let key = self.device_key(&terminal_layout::key(&project));
            self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::RereadTerminalLayout(project));
            return None;
        }
        let now = self.layout_snapshot(&project);
        let at = self.now;
        let sync = self.session.terms.layout_sync.entry(project.clone()).or_default();
        let Some(saved) = &sync.saved else {
            sync.saved = Some(now.clone());
            sync.seen = Some((now, at));
            return None;
        };
        let changed_at = match &sync.seen {
            Some((seen, since)) if *seen == now => *since,
            _ => {
                sync.seen = Some((now.clone(), at));
                at
            }
        };
        if sync.in_flight.is_some() {
            return None;
        }
        let due = match sync.retry {
            Some((retry_at, _)) => retry_at,
            None if *saved == now && !sync.output => return None,
            None => changed_at + DEBOUNCE_SECS,
        };
        if at < due {
            return Some(due);
        }
        sync.in_flight = Some(now);
        sync.output = false;
        let key = self.device_key(&terminal_layout::key(&project));
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::RefreshTerminalLayout(project));
        None
    }

    /// The key read again: merge Rune's changes into what it holds now, trim, and write.
    pub(crate) fn terminal_layout_refreshed(&mut self, project: &str, result: Result<Option<Value>, WsError>) {
        let fresh = match result {
            Ok(value) => value,
            Err(e) => return self.terminal_layout_failed(project, &e),
        };
        let Some(snapshot) = self.session.terms.layout_sync.get(project).and_then(|s| s.in_flight.clone()) else { return };
        let (shown, active, removed) = &snapshot;
        // Rune's own values at its last acknowledged save: what it changed since.
        let prior = self.session.terms.layout_sync.get(project).and_then(|s| s.saved.as_ref()).map(|s| s.0.clone()).unwrap_or_default();
        let fresh_list = fresh.as_ref().and_then(|v| v["terminals"].as_array()).cloned().unwrap_or_default();
        let fresh_active = fresh.as_ref().and_then(|v| v["activeTerminalId"].as_str()).map(str::to_owned);
        let known = self.session.terms.layouts.get(project).cloned().unwrap_or_default();
        let list = terminal_layout::merge(&fresh_list, &known, &prior, shown, removed);
        let list = terminal_layout::with_output(list, &self.terminal_texts());
        let active = terminal_layout::active(&list, active.as_deref(), fresh_active.as_deref());
        let value = terminal_layout::layout(list, active.as_deref(), model::snapshots::iso(crate::editor_host::epoch_ms()));
        let value = terminal_layout::trim(value, STORE_VALUE_MAX_BYTES);
        if terminal_layout::stored_value_bytes(&value) > STORE_VALUE_MAX_BYTES {
            log::warn!("[term] a terminal layout does not fit the store even without output; not saved");
            return self.terminal_layout_settled(project, false);
        }
        let list = value["terminals"].as_array().cloned().unwrap_or_default();
        log::info!("[term] saving a terminal layout ({} terminals)", list.len());
        // The baseline moves only once the write is acknowledged.
        if let Some(sync) = self.session.terms.layout_sync.get_mut(project) {
            sync.attempt = Some(list);
        }
        self.write(&terminal_layout::key(project), value, Pending::WriteTerminalLayout(project.to_owned()));
    }

    /// A layout write settled.
    pub(crate) fn terminal_layout_written(&mut self, project: &str, result: Result<(), WsError>) {
        match result {
            Ok(()) => self.terminal_layout_settled(project, true),
            Err(e) => self.terminal_layout_failed(project, &e),
        }
    }

    /// A save failed: a transient failure is tried again after a pause that doubles, up to
    /// [`MAX_RETRIES`] times; anything else (a size or key refusal) waits for the next change.
    fn terminal_layout_failed(&mut self, project: &str, e: &WsError) {
        let tries = self.session.terms.layout_sync.get(project).and_then(|s| s.retry).map_or(0, |(_, n)| n);
        if terminal_layout::transient(&e.code) && tries < MAX_RETRIES {
            log::warn!("[term] saving a terminal layout failed ({}); trying again", e.code);
            let at = self.now + RETRY_SECS * f64::from(1 << tries);
            if let Some(sync) = self.session.terms.layout_sync.get_mut(project) {
                sync.in_flight = None;
                sync.attempt = None;
                sync.retry = Some((at, tries + 1));
            }
            return;
        }
        log::warn!("[term] saving a terminal layout failed ({}); left until the next change", e.code);
        self.terminal_layout_settled(project, false);
    }

    /// The save in flight ended. Written or given up, its state counts as saved, so only a
    /// later change saves again; a landed write forgets the closed terminals it dropped.
    fn terminal_layout_settled(&mut self, project: &str, written: bool) {
        let terms = &mut self.session.terms;
        let Some(sync) = terms.layout_sync.get_mut(project) else { return };
        let attempt = sync.attempt.take();
        let Some(mut snapshot) = sync.in_flight.take() else { return };
        if written {
            // The key holds the list now: the next merge compares against it.
            if let Some(list) = attempt {
                terms.layouts.insert(project.to_owned(), list);
            }
            // The closed terminals it dropped are gone from the key: no later save needs them.
            sync.removed.retain(|id| !snapshot.2.contains(id));
            // A project that was left compares what it showed last with this: it is saved now.
            if let Some((seen, _)) = &mut sync.seen {
                seen.2.retain(|id| !snapshot.2.contains(id));
            }
            snapshot.2.clear();
        }
        sync.retry = None;
        sync.saved = Some(snapshot);
    }
}
