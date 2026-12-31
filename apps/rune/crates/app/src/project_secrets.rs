//! Project environment secrets. Plain values stay in the `project-prefs`
//! record. A secret is stored through `PUT /host/project-secrets` first, and
//! the record keeps `[REDACTED]`. A failed store does not write the record.
//!
//! The model effect still omits env vars, so the web-store replay is unchanged.
//! This module puts them on the host write.

use client::http::{HttpError, HttpRequest, Method};
use model::prefs::{ClientFields, Record, SecretName, SecretPut, REDACTED};
use model::projects::Event as ProjectEvent;
use model::settings::project::Draft;
use serde_json::{json, Value};

use crate::host::Fetch;
use crate::sync::PREFS_KEY;
use crate::State;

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
    project_id: String,
    draft: Draft,
    /// The save that held this draft. An older prefs reply does not apply it.
    generation: u64,
}

/// A prefs record already sent, until its reply. A delete must not remove a
/// secret that one of these records still names.
struct SentPrefs {
    generation: u64,
    record: Record,
}

/// A save that waits until the secret calls already on the wire have finished.
struct Queued {
    generation: u64,
    signature: String,
    record: Record,
    puts: Vec<SecretPut>,
    drops: Vec<SecretName>,
}

#[derive(Default)]
pub(crate) struct Gate {
    generation: u64,
    batch: Option<Batch>,
    /// The newest save, when an older secret call is still on the wire.
    queued: Option<Queued>,
    form: Option<FormHold>,
    /// The latest commit refused to write. The settings form stays dirty.
    pub(crate) refused: bool,
    /// Secrets whose current value is already in the keychain.
    held: Vec<Held>,
    /// Removals that wait for the prefs record write to succeed.
    pub(crate) pending_drops: Vec<SecretName>,
    /// Removals for a deleted project. They retry on a later save.
    eager_drops: Vec<SecretName>,
    /// Send [`Self::eager_drops`] once the wire is idle.
    retry_eager: bool,
    /// Placeholders whose keychain read failed. The next save asks again.
    retry_loads: Vec<SecretName>,
    /// Prefs records sent and not yet acknowledged.
    unacked: Vec<SentPrefs>,
    /// A prefs write is on the wire. The form stays dirty until it succeeds.
    awaiting_ack: bool,
    /// The generation of the prefs write that set [`Self::awaiting_ack`].
    ack_generation: u64,
    /// Secret calls sent and not yet answered.
    inflight: usize,
    told_drop: bool,
    /// Tests keep a batch without a connected host and finish it themselves.
    #[cfg(test)]
    pub(crate) hold: bool,
    #[cfg(test)]
    pub(crate) sent: Vec<(SecretCall, HttpRequest)>,
}

impl Gate {
    /// A prefs save waits for its secrets, or for the secrets of the save before it.
    pub(crate) fn committing(&self) -> bool {
        self.batch.is_some() || self.queued.is_some()
    }
}

impl State {
    /// Store secrets, then write `record` with env vars filled in.
    /// A second save waits until the secret calls already on the wire finish,
    /// so an older PUT cannot land after a newer one.
    pub(crate) fn commit_project_prefs(
        &mut self,
        mut record: Record,
        signature: String,
        drops: Vec<SecretName>,
    ) {
        self.session.secrets.generation = self.session.secrets.generation.wrapping_add(1);
        self.session.secrets.refused = false;
        self.session.secrets.retry_eager = true;
        self.retry_unloaded_secrets();
        let generation = self.session.secrets.generation;
        let mut puts = dedupe(record.apply_env(&self.session.projects.prefs.known));
        puts.extend(redacted_edits(
            &self.session.projects.prefs.known,
            &self.session.secrets.held,
        ));
        // Filter against `held` when the save starts, after older calls settle.
        let puts = dedupe(puts);
        let kept: Vec<SecretName> = self
            .session.secrets
            .pending_drops
            .iter()
            .filter(|name| !self.known_has_secret(name))
            .cloned()
            .collect();
        self.session.secrets.pending_drops = kept;
        remember(&mut self.session.secrets.pending_drops, drops);
        let queued = Queued {
            generation,
            signature,
            drops: self.session.secrets.pending_drops.clone(),
            record,
            puts,
        };
        if self.session.secrets.inflight > 0 {
            self.session.secrets.queued = Some(queued);
            return;
        }
        self.begin_secret_commit(queued);
    }

    /// The prefs record write finished. The form stays dirty until this succeeds.
    /// Secret deletes run only after that, and only when no newer save can still
    /// publish the same key.
    pub(crate) fn prefs_write_settled(&mut self, drops: Vec<SecretName>, ok: bool, generation: u64) {
        self.session.secrets.unacked.retain(|sent| sent.generation != generation);
        let current = generation == self.session.secrets.ack_generation;
        if !ok {
            if current {
                self.session.secrets.awaiting_ack = false;
            }
            return;
        }
        self.apply_saved_form(generation);
        if current {
            self.session.secrets.awaiting_ack = false;
        }
        let still: Vec<SecretName> = drops
            .into_iter()
            .filter(|name| !self.secret_may_remain(name))
            .collect();
        for name in &still {
            self.session.secrets
                .pending_drops
                .retain(|kept| !same_name(kept, name));
        }
        self.queue_drops(still);
    }

    /// The settings Save just ran. A secret store still in flight leaves the
    /// form dirty until it lands. The draft is applied only while this project
    /// is still the open form.
    pub(crate) fn note_settings_save(&mut self, project_id: &str, draft: Draft) {
        if self.session.secrets.batch.is_some()
            || self.session.secrets.queued.is_some()
            || self.session.secrets.awaiting_ack
        {
            self.session.secrets.form = Some(FormHold {
                project_id: project_id.to_owned(),
                draft,
                generation: self.session.secrets.generation,
            });
        } else if self.session.secrets.refused {
            self.session.secrets.refused = false;
        } else {
            self.session.project_ui.base = draft;
        }
    }

    /// After the prefs record is read: ask the keychain for each placeholder.
    pub(crate) fn hydrate_project_secrets(&mut self) {
        let loads: Vec<(String, String)> = self
            .session.projects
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
        if self.session.host.is_none() {
            log::info!("[project-secrets] not connected; secret placeholders stay unloaded");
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
        let mut keys = self
            .session.projects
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
        for name in &self.session.secrets.pending_drops {
            if name.project_id == project_id && !keys.iter().any(|key| key == &name.key) {
                keys.push(name.key.clone());
            }
        }
        self.projects_step(ProjectEvent::ForgetProjectPrefs(project_id.to_owned()));
        self.omit_project_from_secret_saves(project_id);
        if keys.is_empty() {
            return;
        }
        log::info!("[project-secrets] deleting secrets for a deleted project");
        let names = keys
            .into_iter()
            .map(|key| SecretName {
                project_id: project_id.to_owned(),
                key,
            })
            .collect::<Vec<_>>();
        remember(&mut self.session.secrets.eager_drops, names);
        self.session.secrets.retry_eager = true;
        self.flush_secret_queue();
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
            SecretCall::Drop { project_id, key } => {
                if let Err(error) = result {
                    log::warn!(
                        "[project-secrets] could not delete a secret: {}",
                        code_of(&error)
                    );
                    remember(
                        &mut self.session.secrets.eager_drops,
                        vec![SecretName { project_id, key }],
                    );
                    self.session.secrets.retry_eager = false;
                    if !self.session.secrets.told_drop {
                        self.session.secrets.told_drop = true;
                        self.toast_error(
                            "Could not delete a project secret",
                            "It stays in the keychain. Save again to retry.",
                        );
                    }
                }
            }
        }
        self.session.secrets.inflight = self.session.secrets.inflight.saturating_sub(1);
        self.flush_secret_queue();
    }

    fn loaded_secret(&mut self, project_id: &str, key: &str, result: Result<Value, HttpError>) {
        let Ok(value) = result else {
            log::warn!("[project-secrets] could not load a secret");
            remember(
                &mut self.session.secrets.retry_loads,
                vec![SecretName {
                    project_id: project_id.to_owned(),
                    key: key.to_owned(),
                }],
            );
            return;
        };
        let Some(value) = value.as_str() else {
            log::warn!("[project-secrets] a secret was not text");
            return;
        };
        let value = value.to_owned();
        let mut filled = false;
        if let Some((_, fields)) = self
            .session.projects
            .prefs
            .known
            .iter_mut()
            .find(|(id, _)| id == project_id)
        {
            filled |= fill_secret(fields, key, &value);
        }
        for project in self
            .session.projects
            .store
            .projects
            .iter_mut()
            .filter(|project| project.id == project_id)
        {
            filled |= fill_secret(&mut project.client, key, &value);
        }
        if filled {
            note_held(&mut self.session.secrets, project_id, key, &value);
            self.session.secrets
                .retry_loads
                .retain(|name| name.project_id != project_id || name.key != key);
        }
        self.merge_loaded_secret(project_id, key, &value);
        self.patch_held_draft(project_id, key, &value);
    }

    fn retry_unloaded_secrets(&mut self) {
        let loads = std::mem::take(&mut self.session.secrets.retry_loads);
        for name in loads {
            let still = self
                .session.projects
                .prefs
                .get(&name.project_id)
                .and_then(|fields| fields.env_vars.as_ref())
                .is_some_and(|vars| {
                    vars.iter().any(|var| {
                        var.key == name.key && var.is_secret == Some(true) && var.value == REDACTED
                    })
                });
            if !still {
                continue;
            }
            let path = format!(
                "/host/project-secrets?projectId={}&key={}",
                query_component(&name.project_id),
                query_component(&name.key)
            );
            self.secret_http(
                HttpRequest::get(&path),
                SecretCall::Load {
                    project_id: name.project_id,
                    key: name.key,
                },
            );
        }
    }

    fn patch_held_draft(&mut self, project_id: &str, key: &str, value: &str) {
        let Some(hold) = &mut self.session.secrets.form else {
            return;
        };
        if hold.project_id != project_id {
            return;
        }
        for var in &mut hold.draft.env_vars {
            if var.key == key && var.is_secret == Some(true) && var.value == REDACTED {
                var.value = value.to_owned();
            }
        }
    }

    fn put_finished(
        &mut self,
        generation: u64,
        project_id: &str,
        key: &str,
        result: Result<Value, HttpError>,
    ) {
        let remembered = {
            let Some(batch) = &mut self.session.secrets.batch else {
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
        if remembered.0.is_none() {
            let keep_held = self.session.secrets.batch.as_ref().is_some_and(|batch| {
                batch.puts.iter().any(|put| {
                    put.project_id == project_id && put.key == key && put.value == REDACTED
                })
            });
            if !keep_held {
                forget_held(&mut self.session.secrets, project_id, key);
            }
        }
        if let Some(value) = remembered.0 {
            note_held(&mut self.session.secrets, project_id, key, &value);
        }
        if !remembered.1 {
            return;
        }
        let batch = self.session.secrets.batch.take().expect("batch");
        if batch.failed {
            if self.session.secrets.queued.is_none() {
                self.session.secrets.form = None;
                self.session.secrets.refused = true;
                self.prefs_save_refused();
                self.projects_step(ProjectEvent::PrefsWriteFailed(batch.signature));
                self.toast_error(
                    "Could not save project settings",
                    "Project preferences were not saved.",
                );
            }
            return;
        }
        log::info!("[project-prefs] writing project prefs after secrets were stored");
        self.write_prefs_record(batch.record, batch.signature, batch.drops, batch.generation);
    }

    fn begin_secret_commit(&mut self, queued: Queued) {
        let Queued {
            generation,
            signature,
            record,
            puts,
            drops,
        } = queued;
        let puts = unchanged_secrets(puts, &self.session.secrets.held);
        if puts.is_empty() {
            log::info!("[project-prefs] writing project prefs");
            self.write_prefs_record(record, signature, drops, generation);
            self.flush_secret_queue();
            return;
        }
        let connected = self.secret_calls_connect();
        if !connected {
            log::warn!("[project-secrets] not connected; the project prefs were not written");
            self.session.secrets.refused = true;
            self.prefs_save_refused();
            self.projects_step(ProjectEvent::PrefsWriteFailed(signature));
            self.toast_error(
                "Could not save project settings",
                "Project preferences were not saved.",
            );
            return;
        }
        log::info!("[project-secrets] storing secrets before the project prefs write");
        let left = puts.len();
        self.session.secrets.batch = Some(Batch {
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

    fn flush_secret_queue(&mut self) {
        if self.session.secrets.inflight > 0 {
            return;
        }
        if let Some(queued) = self.session.secrets.queued.take() {
            self.begin_secret_commit(queued);
            return;
        }
        if !self.session.secrets.retry_eager {
            return;
        }
        self.session.secrets.retry_eager = false;
        if self.session.secrets.eager_drops.is_empty() {
            return;
        }
        let drops = std::mem::take(&mut self.session.secrets.eager_drops);
        let drops: Vec<SecretName> = drops
            .into_iter()
            .filter(|name| !self.secret_may_remain(name))
            .collect();
        self.send_drops(drops);
    }

    fn queue_drops(&mut self, drops: Vec<SecretName>) {
        if drops.is_empty() {
            return;
        }
        remember(&mut self.session.secrets.eager_drops, drops);
        self.session.secrets.retry_eager = true;
        self.flush_secret_queue();
    }

    fn omit_project_from_secret_saves(&mut self, project_id: &str) {
        if let Some(batch) = &mut self.session.secrets.batch {
            batch.record.projects.remove(project_id);
            batch.puts.retain(|put| put.project_id != project_id);
            batch.drops.retain(|name| name.project_id != project_id);
        }
        if let Some(queued) = &mut self.session.secrets.queued {
            queued.record.projects.remove(project_id);
            queued.puts.retain(|put| put.project_id != project_id);
            queued.drops.retain(|name| name.project_id != project_id);
        }
        self.session.secrets
            .pending_drops
            .retain(|name| name.project_id != project_id);
        for sent in &mut self.session.secrets.unacked {
            sent.record.projects.remove(project_id);
        }
    }

    /// A renamed secret still shows the placeholder, so its value is not known yet.
    pub(crate) fn unloaded_secret_was_renamed(
        &self,
        project_id: &str,
        vars: &[model::prefs::EnvVar],
    ) -> bool {
        let previous = self
            .session.projects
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
        vars.iter().any(|var| {
            var.is_secret == Some(true)
                && var.value == REDACTED
                && !previous.iter().any(|key| key == &var.key)
                && !self
                    .session.secrets
                    .held
                    .iter()
                    .any(|slot| slot.project_id == project_id && slot.key == var.key)
        })
    }

    fn secret_may_remain(&self, name: &SecretName) -> bool {
        fn record_has(record: &Record, name: &SecretName) -> bool {
            record
                .projects
                .get(&name.project_id)
                .and_then(|fields| fields.env_vars.as_ref())
                .is_some_and(|vars| {
                    vars.iter()
                        .any(|var| var.key == name.key && var.is_secret == Some(true))
                })
        }
        if self.known_has_secret(name) {
            return true;
        }
        if let Some(batch) = &self.session.secrets.batch {
            if record_has(&batch.record, name)
                || batch
                    .puts
                    .iter()
                    .any(|put| put.project_id == name.project_id && put.key == name.key)
            {
                return true;
            }
        }
        if let Some(queued) = &self.session.secrets.queued {
            if record_has(&queued.record, name)
                || queued
                    .puts
                    .iter()
                    .any(|put| put.project_id == name.project_id && put.key == name.key)
            {
                return true;
            }
        }
        self.session.secrets
            .unacked
            .iter()
            .any(|sent| record_has(&sent.record, name))
    }

    fn apply_saved_form(&mut self, generation: u64) {
        if self.session.secrets.queued.is_some() || self.session.secrets.batch.is_some() {
            return;
        }
        if self.session.secrets.form.as_ref().is_some_and(|hold| hold.generation != generation) {
            return;
        }
        let Some(hold) = self.session.secrets.form.take() else {
            return;
        };
        if self.session.project_ui.inited.as_deref() == Some(hold.project_id.as_str()) {
            self.session.project_ui.base = hold.draft;
        }
    }

    fn write_prefs_record(
        &mut self,
        record: Record,
        signature: String,
        drops: Vec<SecretName>,
        generation: u64,
    ) {
        self.session.secrets.unacked.push(SentPrefs {
            generation,
            record: record.clone(),
        });
        let value = serde_json::to_value(record).unwrap_or(Value::Null);
        self.session.secrets.awaiting_ack = true;
        self.session.secrets.ack_generation = generation;
        self.write(
            PREFS_KEY,
            value,
            crate::sync::Pending::WritePrefs {
                signature,
                drops,
                generation,
            },
        );
    }

    fn send_drops(&mut self, drops: Vec<SecretName>) {
        if !self.secret_calls_connect() {
            remember(&mut self.session.secrets.eager_drops, drops);
            self.session.secrets.retry_eager = true;
            return;
        }
        if !drops.is_empty() {
            log::info!("[project-secrets] deleting removed secrets");
            self.session.secrets.told_drop = false;
        }
        for drop in drops {
            forget_held(&mut self.session.secrets, &drop.project_id, &drop.key);
            self.secret_http(
                delete_request(&drop.project_id, &drop.key),
                SecretCall::Drop {
                    project_id: drop.project_id.clone(),
                    key: drop.key.clone(),
                },
            );
        }
    }

    fn secret_calls_connect(&self) -> bool {
        if self.session.host.is_some() {
            return true;
        }
        #[cfg(test)]
        return self.session.secrets.hold;
        #[cfg(not(test))]
        false
    }

    /// The keychain value already read for this secret, when the project row
    /// still shows the placeholder.
    pub(crate) fn loaded_project_secret(&self, project_id: &str, key: &str) -> Option<&str> {
        self.session.secrets
            .held
            .iter()
            .find(|slot| slot.project_id == project_id && slot.key == key)
            .map(|slot| slot.value.as_str())
    }

    fn known_has_secret(&self, name: &SecretName) -> bool {
        self.session.projects
            .prefs
            .get(&name.project_id)
            .and_then(|fields| fields.env_vars.as_ref())
            .is_some_and(|vars| {
                vars.iter()
                    .any(|var| var.key == name.key && var.is_secret == Some(true))
            })
    }

    fn secret_http(&mut self, request: HttpRequest, call: SecretCall) {
        #[cfg(test)]
        self.session.secrets.sent.push((call.clone(), request.clone()));
        if !self.secret_calls_connect() {
            return;
        }
        self.session.secrets.inflight += 1;
        let Some(host) = &mut self.session.host else {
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

fn redacted_edits(known: &[(String, ClientFields)], held: &[Held]) -> Vec<SecretPut> {
    let mut puts = Vec::new();
    for (id, fields) in known {
        let Some(vars) = fields.env_vars.as_ref() else {
            continue;
        };
        for var in vars {
            let edited = var.is_secret == Some(true)
                && var.value == REDACTED
                && held.iter().any(|slot| {
                    slot.project_id == *id && slot.key == var.key && slot.value != REDACTED
                });
            if edited {
                puts.push(SecretPut {
                    project_id: id.clone(),
                    key: var.key.clone(),
                    value: REDACTED.to_owned(),
                });
            }
        }
    }
    puts
}

fn remember(drops: &mut Vec<SecretName>, names: Vec<SecretName>) {
    for name in names {
        if !drops.iter().any(|kept| same_name(kept, &name)) {
            drops.push(name);
        }
    }
}

fn same_name(left: &SecretName, right: &SecretName) -> bool {
    left.project_id == right.project_id && left.key == right.key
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
#[path = "project_secrets_tests.rs"]
mod tests;
