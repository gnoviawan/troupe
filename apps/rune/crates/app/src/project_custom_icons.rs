//! Custom project icons (Project settings → Icon), shared by every device of the host, as
//! `lib/project-custom-icons.ts` keeps them: each project's icon is its own shared key
//! (`shared/lww/project-icons/<id>`, so a 128 px PNG per project stays under the host's value
//! cap) holding `{dataUri, mime, source: "custom"}`; no key means no custom icon.
//!
//! - Each listed project's key is watched and read once per link (the read gives the revision
//!   a write needs). A watched change from another device lands at once.
//! - What a key holds is mirrored into the project's `icon` (persisted with this device's
//!   project prefs, so it shows at once on the next start), as `useProjectIcon` does. A key that
//!   went away clears a custom icon and forgets the resolve clock, so the default icon is
//!   resolved again at once ("Reset to default", here or on another device).
//! - The host resolver never runs over a custom icon (`project_icons::due`).

use std::collections::{HashMap, HashSet};

use client::ws::Command;
use model::persistence;
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, Project, ProjectUpdates};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::sync::Pending;

/// The host key prefix of the family (`KEY_SCOPES.sharedLww` `project-icons/*`).
pub(crate) const PREFIX: &str = "shared/lww/project-icons/";

/// The host key of a project's custom icon.
pub(crate) fn key(project_id: &str) -> String {
    format!("{PREFIX}{project_id}")
}

/// What a custom-icon call's reply is for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    Read(String),
    /// A save (`true`) or a removal (`false`).
    Write(String, bool),
}

/// The custom-icon keys of this link.
#[derive(Default)]
pub struct CustomIcons {
    /// Per project id: absent while unread (or after a failed read), `None` when the key holds
    /// no custom icon, else the icon.
    icons: HashMap<String, Option<Value>>,
    /// The revision each key was last read or written at.
    revisions: HashMap<String, u64>,
    /// The keys watched on this link.
    watched: HashSet<String>,
}

impl CustomIcons {
    /// What the project's key holds: `None` unread, `Some(None)` none, else the icon.
    pub fn of(&self, project_id: &str) -> Option<Option<&Value>> {
        self.icons.get(project_id).map(Option::as_ref)
    }

    /// Whether the key holds a custom icon.
    pub fn has(&self, project_id: &str) -> bool {
        matches!(self.of(project_id), Some(Some(_)))
    }
}

/// A stored value that is a usable custom icon (`asCustomIcon`), else `None`.
pub fn as_custom_icon(value: &Value) -> Option<Value> {
    let uri = value.get("dataUri")?.as_str().filter(|u| u.starts_with("data:image/"))?;
    let mime = value.get("mime").and_then(Value::as_str).unwrap_or("image/png");
    Some(json!({ "dataUri": uri, "mime": mime, "source": "custom" }))
}

/// Whether the project's stored icon is a custom one.
pub fn is_custom(project: &Project) -> bool {
    project.client.icon.as_ref().and_then(|i| i.get("source")).and_then(Value::as_str) == Some("custom")
}

/// `customIconUpdate`: the `icon` field the key asks of the project — the custom icon to store,
/// `Value::Null` to clear a custom icon whose key went away — or `None` when nothing changes.
pub fn update_for(project: &Project, custom: Option<Option<&Value>>) -> Option<Value> {
    let stored_uri = project.client.icon.as_ref().and_then(|i| i.get("dataUri")).and_then(Value::as_str);
    match custom? {
        Some(icon) => {
            let same = is_custom(project) && stored_uri == icon.get("dataUri").and_then(Value::as_str);
            (!same).then(|| icon.clone())
        }
        None => is_custom(project).then_some(Value::Null),
    }
}

impl State {
    /// A fresh link: every key is read and watched again.
    pub(crate) fn custom_icons_link_reset(&mut self) {
        self.rail.custom_icons.watched.clear();
    }

    /// Reads and watches the key of every listed project not watched on this link yet, and lets
    /// go of the keys of projects no longer listed. Runs every poll.
    pub(crate) fn custom_icons_tick(&mut self) {
        let no_host = self.session.host.is_none() && !cfg!(test);
        if no_host || !self.session.projects.store.is_loaded || crate::connection::link_is_down(&self.session.status) {
            return;
        }
        let listed: HashSet<String> = self.session.projects.store.projects.iter().map(|p| p.id.clone()).collect();
        let gone: Vec<String> = self.rail.custom_icons.watched.iter().filter(|id| !listed.contains(*id)).cloned().collect();
        for id in gone {
            self.rail.custom_icons.watched.remove(&id);
            self.rail.custom_icons.icons.remove(&id);
            self.rail.custom_icons.revisions.remove(&id);
            self.send(Command::Unwatch { watch: WsWatchName::Store, scope: key(&id) });
        }
        let new: Vec<String> = listed.into_iter().filter(|id| !self.rail.custom_icons.watched.contains(id)).collect();
        for id in new {
            self.rail.custom_icons.watched.insert(id.clone());
            self.send(Command::Watch { watch: WsWatchName::Store, scope: key(&id) });
            self.call(WsRequestType::StoreRead, json!({ "key": key(&id) }), Pending::CustomIcon(Call::Read(id)));
        }
    }

    /// A watched custom-icon key changed (`StoreWatchState`).
    pub(crate) fn custom_icon_watched(&mut self, scope: &str, state: &Value) {
        let Some(id) = scope.strip_prefix(PREFIX) else { return };
        if !self.rail.custom_icons.watched.contains(id) {
            return;
        }
        let icon = if state.get("exists").and_then(Value::as_bool) == Some(true) {
            state.get("value").cloned().map(persistence::unwrap_stored).as_ref().and_then(as_custom_icon)
        } else {
            None
        };
        self.custom_icon_known(id.to_owned(), icon);
    }

    pub(crate) fn custom_icon_answered(&mut self, call: Call, result: Result<Option<Value>, WsError>) {
        match call {
            Call::Read(id) => match result {
                Ok(reply) => {
                    let revision = reply.as_ref().and_then(|r| r.get("revision")).and_then(Value::as_u64).unwrap_or(0);
                    self.rail.custom_icons.revisions.insert(id.clone(), revision);
                    let icon = crate::sync::stored_value(reply).as_ref().and_then(as_custom_icon);
                    self.custom_icon_known(id, icon);
                }
                // Unknown: whatever icon the device shows stays; a failed read never clears it.
                Err(e) => log::warn!("[project-icons] reading the custom icon of {id} failed: {}", e.code),
            },
            Call::Write(id, saving) => match result {
                Ok(reply) => {
                    if let Some(revision) = reply.as_ref().and_then(|r| r.get("revision")).and_then(Value::as_u64) {
                        self.rail.custom_icons.revisions.insert(id.clone(), revision);
                    }
                    log::info!("[project-icons] {} the custom icon of {id}", if saving { "saved" } else { "removed" });
                }
                Err(e) => {
                    log::warn!("[project-icons] {} the custom icon of {id} failed: {}: {}", if saving { "saving" } else { "removing" }, e.code, e.message);
                    self.session.project_ui.icon_error =
                        Some(if saving { "Could not save the icon. Try again." } else { "Could not reset the icon. Try again." }.to_owned());
                    // What the host holds is unknown now: read it again.
                    self.call(WsRequestType::StoreRead, json!({ "key": key(&id) }), Pending::CustomIcon(Call::Read(id)));
                }
            },
        }
    }

    /// Saves (`Some`) or removes (`None`) a project's custom icon on the host, shown at once.
    /// A key not read yet on this link cannot be written: the field shows why.
    pub(crate) fn set_project_custom_icon(&mut self, project_id: &str, icon: Option<Value>) {
        let Some(&base) = self.rail.custom_icons.revisions.get(project_id) else {
            log::warn!("[project-icons] not writing the custom icon of {project_id}: its key was never read");
            self.session.project_ui.icon_error = Some("Icons have not loaded yet. Try again in a moment.".to_owned());
            return;
        };
        let call = Pending::CustomIcon(Call::Write(project_id.to_owned(), icon.is_some()));
        match &icon {
            Some(icon) => self.call(
                WsRequestType::StoreWrite,
                json!({ "key": key(project_id), "value": persistence::stored(icon.clone()), "baseRevision": base }),
                call,
            ),
            None => self.call(WsRequestType::StoreDelete, json!({ "key": key(project_id), "baseRevision": base }), call),
        }
        self.custom_icon_known(project_id.to_owned(), icon);
    }

    /// What a key holds is known: keep it and mirror it into the project's `icon`.
    fn custom_icon_known(&mut self, id: String, icon: Option<Value>) {
        self.rail.custom_icons.icons.insert(id.clone(), icon);
        let Some(project) = self.session.projects.store.projects.iter().find(|p| p.id == id) else { return };
        let Some(update) = update_for(project, self.rail.custom_icons.of(&id)) else { return };
        if update.is_null() {
            // Reset to default: resolve the project's own icon again at once.
            self.rail.icon_attempts.forget(&id);
        }
        let client = ClientFields { icon: Some(update), ..ClientFields::default() };
        self.projects_step(ProjectEvent::UpdateProject(id, ProjectUpdates { client, ..ProjectUpdates::default() }));
        // `updateProject` persists the device's prefs, so the icon shows at once on the next start.
        self.projects_step(ProjectEvent::PersistProjectPrefs);
    }

    #[cfg(test)]
    pub(crate) fn custom_icons(&self) -> &CustomIcons {
        &self.rail.custom_icons
    }
}

#[cfg(test)]
#[path = "project_custom_icons_tests.rs"]
mod tests;
