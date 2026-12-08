//! Project environment secrets. Plain values stay in the `project-prefs`
//! record. A secret is stored through `PUT /host/project-secrets` first, and
//! the record keeps `[REDACTED]`. A failed store does not write the record.
//!
//! The model effect still omits env vars, so the web-store replay is unchanged.
//! This module puts them on the host write.

use client::http::{HttpError, HttpRequest, Method};
use model::prefs::{ClientFields, REDACTED, Record, SecretName, SecretPut};
use model::projects::Event as ProjectEvent;
use model::settings::project::Draft;
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;
use crate::sync::PREFS_KEY;

/// One keychain call. The secret value stays in the request body, not here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretCall {
    Put {
        generation: u64,
        project_id: String,
        key: String,
    },
    Drop {
        project_id: String,
        key: String,
    },
    Load {
        project_id: String,
        key: String,
    },
}

struct Batch {
    generation: u64,
    signature: String,
    record: Record,
    puts: Vec<SecretPut>,
    drops: Vec<SecretName>,
    left: usize,
    failed: bool,
}

/// A secret value already in the keychain. A later prefs write does not store it again.
struct Held {
    project_id: String,
    key: String,
    value: String,
}

struct FormHold {
    draft: Draft,
}

#[derive(Default)]
pub(crate) struct Gate {
    generation: u64,
    batch: Option<Batch>,
    form: Option<FormHold>,
    /// The latest commit refused to write. The settings form stays dirty.
    refused: bool,
    /// Secrets whose current value is already in the keychain.
    held: Vec<Held>,
    /// Project count for the prefs write in flight. Kept off the batch so a log
    /// never reads a value that sits next to a secret.
    pending_projects: usize,
    /// Tests keep a batch without a connected host and finish it themselves.
    #[cfg(test)]
    pub(crate) hold: bool,
    #[cfg(test)]
    pub(crate) sent: Vec<(SecretCall, HttpRequest)>,
}

impl State {
    /// Store secrets, then write `record` with env vars filled in.
    pub(crate) fn commit_project_prefs(
        &mut self,
        mut record: Record,
        signature: String,
        drops: Vec<SecretName>,
    ) {
        self.secrets.generation = self.secrets.generation.wrapping_add(1);
        self.secrets.batch = None;
        self.secrets.refused = false;
        let generation = self.secrets.generation;
        let puts = unchanged_secrets(
            dedupe(record.apply_env(&self.projects.prefs.known)),
            &self.secrets.held,
        );
        let connected = self.host.is_some();
        #[cfg(test)]
        let hold = self.secrets.hold;
        #[cfg(not(test))]
        let hold = false;
        if puts.is_empty() {
            let n = record.projects.len();
            log::info!("[project-prefs] writing {n} project(s)");
            self.write_prefs_record(record, signature);
            self.send_drops(drops);
            return;
        }
        if !connected && !hold {
            log::warn!("[project-secrets] not connected; the project prefs were not written");
            self.secrets.refused = true;
            self.projects_step(ProjectEvent::PrefsWriteFailed(signature));
            self.toast_error(
                "Could not save project settings",
                "A secret could not be stored, so nothing was written.",
            );
            return;
        }
        let left = puts.len();
        log::info!("[project-secrets] storing {left} secret(s) before the project prefs write");
        self.secrets.pending_projects = record.projects.len();
        self.secrets.batch = Some(Batch {
            generation,
            signature,
            record,
            puts: puts.clone(),
            drops,
            left,
            failed: false,
        });
        for put in &puts {
            self.secret_http(
                put_request(put),
                SecretCall::Put {
                    generation,
                    project_id: put.project_id.clone(),
                    key: put.key.clone(),
                },
            );
        }
    }

    /// The settings Save just ran. A secret store still in flight leaves the
    /// form dirty until it lands.
    pub(crate) fn note_settings_save(&mut self, draft: Draft) {
        if self.secrets.batch.is_some() {
            self.secrets.form = Some(FormHold { draft });
        } else if self.secrets.refused {
            self.secrets.refused = false;
        } else {
            self.project_ui.base = draft;
        }
    }

    /// After the prefs record is read: ask the keychain for each placeholder.
    pub(crate) fn hydrate_project_secrets(&mut self) {
        let loads: Vec<(String, String)> = self
            .projects
            .prefs
            .known
            .iter()
            .flat_map(|(id, fields)| {
                let id = id.clone();
                fields
                    .env_vars
                    .iter()
                    .flatten()
                    .filter(|var| var.is_secret == Some(true) && var.value == REDACTED)
                    .map(move |var| (id.clone(), var.key.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        if loads.is_empty() {
            return;
        }
        if self.host.is_none() {
            log::info!(
                "[project-secrets] not connected; {} secret placeholder(s) stay unloaded",
                loads.len()
            );
        }
        for (project_id, key) in loads {
            let path = format!(
                "/host/project-secrets?projectId={}&key={}",
                query_component(&project_id),
                query_component(&key)
            );
            self.secret_http(
                HttpRequest::get(&path),
                SecretCall::Load { project_id, key },
            );
        }
    }

    /// A deleted project loses its keychain entries too.
    pub(crate) fn forget_project_secrets(&mut self, project_id: &str) {
        let keys = self
            .projects
            .prefs
            .get(project_id)
            .and_then(|fields| fields.env_vars.as_ref())
            .map(|vars| {
                vars.iter()
                    .filter(|var| var.is_secret == Some(true))
                    .map(|var| var.key.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.projects_step(ProjectEvent::ForgetProjectPrefs(project_id.to_owned()));
        if !keys.is_empty() {
            log::info!("[project-secrets] deleting secrets for a deleted project");
        }
        for key in keys {
            self.secret_http(
                delete_request(project_id, &key),
                SecretCall::Drop {
                    project_id: project_id.to_owned(),
                    key,
                },
            );
        }
    }

    pub(crate) fn project_secret_replied(
        &mut self,
        call: SecretCall,
        result: Result<Value, HttpError>,
    ) {
        match call {
            SecretCall::Load { project_id, key } => self.loaded_secret(&project_id, &key, result),
            SecretCall::Put {
                generation,
                project_id,
                key,
            } => self.put_finished(generation, &project_id, &key, result),
            SecretCall::Drop { .. } => {
                if let Err(error) = result {
                    log::warn!(
                        "[project-secrets] could not delete a secret: {}",
                        code_of(&error)
                    );
                }
            }
        }
    }

    fn loaded_secret(&mut self, project_id: &str, key: &str, result: Result<Value, HttpError>) {
        let Ok(value) = result else {
            log::warn!("[project-secrets] could not load a secret");
            return;
        };
        let Some(value) = value.as_str() else {
            log::warn!("[project-secrets] a secret was not text");
            return;
        };
        let value = value.to_owned();
        let mut filled = false;
        if let Some((_, fields)) = self
            .projects
            .prefs
            .known
            .iter_mut()
            .find(|(id, _)| id == project_id)
        {
            filled |= fill_secret(fields, key, &value);
        }
        for project in self
            .projects
            .store
            .projects
            .iter_mut()
            .filter(|project| project.id == project_id)
        {
            filled |= fill_secret(&mut project.client, key, &value);
        }
        if filled {
            note_held(&mut self.secrets, project_id, key, &value);
        }
        self.reload_clean_form(project_id);
    }

    fn put_finished(
        &mut self,
        generation: u64,
        project_id: &str,
        key: &str,
        result: Result<Value, HttpError>,
    ) {
        let remembered = {
            let Some(batch) = &mut self.secrets.batch else {
                return;
            };
            if batch.generation != generation {
                return;
            }
            let remembered = if let Err(error) = &result {
                log::warn!(
                    "[project-secrets] could not store a secret: {}",
                    code_of(error)
                );
                batch.failed = true;
                None
            } else {
                batch
                    .puts
                    .iter()
                    .find(|put| put.project_id == project_id && put.key == key)
                    .map(|put| put.value.clone())
            };
            batch.left = batch.left.saturating_sub(1);
            let done = batch.left == 0;
            (remembered, done)
        };
        if let Some(value) = remembered.0 {
            note_held(&mut self.secrets, project_id, key, &value);
        }
        if !remembered.1 {
            return;
        }
        // Copied before `take`. The batch holds secret values, so a count read
        // from it would be logged cleartext.
        let n = self.secrets.pending_projects;
        let batch = self.secrets.batch.take().expect("batch");
        if batch.failed {
            self.secrets.form = None;
            self.secrets.refused = true;
            self.projects_step(ProjectEvent::PrefsWriteFailed(batch.signature));
            self.toast_error(
                "Could not save project settings",
                "A secret could not be stored, so nothing was written.",
            );
            return;
        }
        if let Some(hold) = self.secrets.form.take() {
            self.project_ui.base = hold.draft;
        }
        log::info!("[project-prefs] writing {n} project(s) after secrets were stored");
        self.write_prefs_record(batch.record, batch.signature);
        self.send_drops(batch.drops);
    }

    fn write_prefs_record(&mut self, record: Record, signature: String) {
        let value = serde_json::to_value(record).unwrap_or(Value::Null);
        self.write(
            PREFS_KEY,
            value,
            crate::sync::Pending::WritePrefs(signature),
        );
    }

    fn send_drops(&mut self, drops: Vec<SecretName>) {
        if !drops.is_empty() {
            log::info!("[project-secrets] deleting removed secrets");
        }
        for drop in drops {
            forget_held(&mut self.secrets, &drop.project_id, &drop.key);
            self.secret_http(
                delete_request(&drop.project_id, &drop.key),
                SecretCall::Drop {
                    project_id: drop.project_id.clone(),
                    key: drop.key.clone(),
                },
            );
        }
    }

    fn secret_http(&mut self, request: HttpRequest, call: SecretCall) {
        #[cfg(test)]
        self.secrets.sent.push((call.clone(), request.clone()));
        let Some(host) = &mut self.host else {
            return;
        };
        host.request(request, Fetch::ProjectSecret(call));
    }
}

fn fill_secret(fields: &mut ClientFields, key: &str, value: &str) -> bool {
    let Some(vars) = fields.env_vars.as_mut() else {
        return false;
    };
    let mut filled = false;
    for var in vars {
        if var.key == key && var.is_secret == Some(true) && var.value == REDACTED {
            var.value = value.to_owned();
            filled = true;
        }
    }
    filled
}

fn unchanged_secrets(puts: Vec<SecretPut>, held: &[Held]) -> Vec<SecretPut> {
    puts.into_iter()
        .filter(|put| {
            !held.iter().any(|known| {
                known.project_id == put.project_id
                    && known.key == put.key
                    && known.value == put.value
            })
        })
        .collect()
}

fn note_held(gate: &mut Gate, project_id: &str, key: &str, value: &str) {
    if let Some(slot) = gate
        .held
        .iter_mut()
        .find(|known| known.project_id == project_id && known.key == key)
    {
        slot.value = value.to_owned();
    } else {
        gate.held.push(Held {
            project_id: project_id.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
}

fn forget_held(gate: &mut Gate, project_id: &str, key: &str) {
    gate.held
        .retain(|known| known.project_id != project_id || known.key != key);
}

fn dedupe(puts: Vec<SecretPut>) -> Vec<SecretPut> {
    let mut out: Vec<SecretPut> = Vec::new();
    for put in puts {
        if let Some(slot) = out
            .iter_mut()
            .find(|kept| kept.project_id == put.project_id && kept.key == put.key)
        {
            *slot = put;
        } else {
            out.push(put);
        }
    }
    out
}

fn put_request(put: &SecretPut) -> HttpRequest {
    HttpRequest {
        method: Method::Put,
        path: "/host/project-secrets".into(),
        body: Some(json!({ "projectId": put.project_id, "key": put.key, "value": put.value })),
        command_id: None,
    }
}

fn delete_request(project_id: &str, key: &str) -> HttpRequest {
    // Both HTTP transports drop a DELETE body, so the names travel in the query.
    let path = format!(
        "/host/project-secrets?projectId={}&key={}",
        query_component(project_id),
        query_component(key)
    );
    HttpRequest {
        method: Method::Delete,
        path,
        body: None,
        command_id: None,
    }
}

fn query_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn code_of(error: &HttpError) -> String {
    match error {
        HttpError::Refused { code, .. } => code.clone(),
        HttpError::Network(_) => "NETWORK".to_owned(),
        HttpError::InProgress => "IN_PROGRESS".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use model::prefs::EnvVar;
    use model::projects::{Event as ProjectEvent, Project};

    use super::*;

    fn project_with(value: &str) -> Project {
        Project {
            id: "p-1".into(),
            name: "One".into(),
            color: "blue".into(),
            path: None,
            is_active: None,
            is_default: None,
            is_archived: None,
            client: ClientFields {
                env_vars: Some(vec![EnvVar {
                    key: "TOKEN".into(),
                    value: value.into(),
                    is_secret: Some(true),
                }]),
                ..ClientFields::default()
            },
        }
    }

    #[test]
    fn a_prefs_write_does_not_store_a_secret_that_was_just_loaded() {
        let mut s = crate::State::default();
        s.secrets.hold = true;
        s.projects.store.projects = vec![project_with(REDACTED)];
        s.project_secret_replied(
            SecretCall::Load {
                project_id: "p-1".into(),
                key: "TOKEN".into(),
            },
            Ok(json!("raw-secret")),
        );
        s.secrets.sent.clear();
        s.projects_step(ProjectEvent::PersistProjectPrefs);
        assert!(
            s.secrets
                .sent
                .iter()
                .all(|(call, _)| !matches!(call, SecretCall::Put { .. })),
            "a layout write does not re-store a loaded secret"
        );
        s.projects.store.projects[0]
            .client
            .env_vars
            .as_mut()
            .unwrap()[0]
            .value = "next".into();
        s.secrets.sent.clear();
        s.projects_step(ProjectEvent::PersistProjectPrefs);
        assert!(
            s.secrets
                .sent
                .iter()
                .any(|(call, _)| matches!(call, SecretCall::Put { .. })),
            "an edited secret is stored"
        );
    }

    #[test]
    fn a_delete_names_the_secret_in_the_query() {
        let request = delete_request("p-1", "TOKEN");
        assert_eq!(request.method, Method::Delete);
        assert!(request.body.is_none(), "a DELETE body is never sent");
        assert_eq!(
            request.path,
            "/host/project-secrets?projectId=p-1&key=TOKEN"
        );
    }
}
