//! The device's own project preferences: what the host registry does not
//! carry (shell, env vars, worktrees, git state, icon) plus the sidebar
//! layout. Port of `src/renderer/lib/project-prefs.ts`.
//!
//! The app reads the `project-prefs` store key into [`State::load`] once,
//! and writes the [`Record`] a [`State::persist`] returns. The recorded
//! effect still omits env vars, matching the web store this model replays.
//! [`Record::apply_env`] puts them back for the host write: plain values
//! stay, secrets become `[REDACTED]`. The app stores the raw secret in the
//! OS keychain before that write.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::projects::{Group, Project};

/// The placeholder a secret's record value is. The raw value is in the OS keychain.
pub const REDACTED: &str = "[REDACTED]";

/// One secret env var, by project and key. The value is not part of the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretName {
    pub project_id: String,
    pub key: String,
}

/// A secret the app must store before the record is written.
#[derive(Clone)]
pub struct SecretPut {
    pub project_id: String,
    pub key: String,
    pub value: String,
}

impl std::fmt::Debug for SecretPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretPut")
            .field("project_id", &self.project_id)
            .field("key", &self.key)
            .field("value", &"<redacted>")
            .finish()
    }
}

impl PartialEq for SecretPut {
    fn eq(&self, other: &Self) -> bool {
        self.project_id == other.project_id && self.key == other.key && self.value == other.value
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_secret: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub path: String,
    pub created_at: String,
    /// Derived on the web by the worktree reconciler; never persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside_project_root: Option<bool>,
}

/// The fields of a project the host registry does not carry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_shell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_vars: Option<Vec<EnvVar>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktrees: Option<Vec<Worktree>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symlink_dirs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_git_repo: Option<bool>,
    /// The resolved icon (`data:` URI and fetch stamp), opaque here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Value>,
}

impl ClientFields {
    /// Takes from `saved` what this has no value for.
    pub fn fill(&mut self, saved: &Self) {
        fn take<T: Clone>(to: &mut Option<T>, from: &Option<T>) {
            if to.is_none() {
                to.clone_from(from);
            }
        }
        take(&mut self.git_branch, &saved.git_branch);
        take(&mut self.default_shell, &saved.default_shell);
        take(&mut self.env_vars, &saved.env_vars);
        take(&mut self.worktrees, &saved.worktrees);
        take(&mut self.symlink_dirs, &saved.symlink_dirs);
        take(&mut self.is_git_repo, &saved.is_git_repo);
        take(&mut self.icon, &saved.icon);
    }

    #[must_use]
    pub fn of(project: &Project) -> Self {
        project.client.clone()
    }

    /// The recorded effect's form. Env vars stay out so the replay of the web
    /// store still matches. [`Record::apply_env`] puts them on the host write.
    fn persisted(&self) -> Self {
        Self {
            env_vars: None,
            ..self.retained()
        }
    }

    /// What a load keeps: env vars included, the derived worktree flag dropped.
    fn retained(&self) -> Self {
        Self {
            worktrees: self.worktrees.as_ref().map(|worktrees| {
                worktrees
                    .iter()
                    .map(|worktree| Worktree {
                        outside_project_root: None,
                        ..worktree.clone()
                    })
                    .collect()
            }),
            ..self.clone()
        }
    }
}

/// What [`State::persist`] asks the app to write.
pub struct Written {
    pub record: Record,
    /// Claimed by this write. A matching later persist writes nothing.
    pub signature: String,
    /// Secret keys this write removed. The app deletes them from the keychain.
    pub drop_secrets: Vec<SecretName>,
}

/// The sidebar layout: groups and the order projects are listed in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub groups: Vec<Group>,
    pub order: Vec<String>,
}

/// The `project-prefs` store record, without `updatedAt`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub projects: std::collections::BTreeMap<String, ClientFields>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub order: Vec<String>,
}

impl Record {
    /// Put env vars from `known` onto this record. A secret's value becomes
    /// [`REDACTED`]. Returns the secrets whose raw value must be in the
    /// keychain before the record is written. A value that is already
    /// [`REDACTED`] is left for the keychain to keep.
    pub fn apply_env(&mut self, known: &[(String, ClientFields)]) -> Vec<SecretPut> {
        let mut puts = Vec::new();
        for (id, fields) in known {
            let Some(vars) = fields.env_vars.as_ref().filter(|vars| !vars.is_empty()) else {
                continue;
            };
            let Some(slot) = self.projects.get_mut(id) else {
                continue;
            };
            let mut stored = Vec::with_capacity(vars.len());
            for var in vars {
                if var.is_secret == Some(true) {
                    if var.value != REDACTED {
                        puts.push(SecretPut {
                            project_id: id.clone(),
                            key: var.key.clone(),
                            value: var.value.clone(),
                        });
                    }
                    stored.push(EnvVar {
                        key: var.key.clone(),
                        value: REDACTED.to_owned(),
                        is_secret: Some(true),
                    });
                } else {
                    stored.push(var.clone());
                }
            }
            slot.env_vars = Some(stored);
        }
        puts
    }
}

fn secret_keys(fields: &ClientFields) -> Vec<String> {
    fields
        .env_vars
        .as_ref()
        .map(|vars| {
            vars.iter()
                .filter(|var| var.is_secret == Some(true))
                .map(|var| var.key.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn removed_secrets(
    before: &[(String, Vec<String>)],
    known: &[(String, ClientFields)],
) -> Vec<SecretName> {
    let mut dropped = Vec::new();
    for (id, keys) in before {
        let now = known
            .iter()
            .find(|(known_id, _)| known_id == id)
            .map(|(_, fields)| secret_keys(fields))
            .unwrap_or_default();
        for key in keys {
            if !now.iter().any(|kept| kept == key) {
                dropped.push(SecretName {
                    project_id: id.clone(),
                    key: key.clone(),
                });
            }
        }
    }
    dropped
}

/// What the device remembers, and what it last wrote.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub layout: Layout,
    /// Client fields by project id, in the order they were first seen.
    #[serde(skip)]
    pub known: Vec<(String, ClientFields)>,
    /// What the last write covered; a persist that matches it writes nothing.
    #[serde(skip)]
    last_signature: Option<String>,
}

impl State {
    /// Replace memory with a read record (`None`: no record yet).
    pub fn load(&mut self, record: Option<Record>) {
        *self = Self::default();
        let Some(record) = record else {
            return;
        };
        self.known = record
            .projects
            .into_iter()
            .map(|(id, fields)| (id, fields.retained()))
            .collect();
        self.layout = Layout {
            groups: record.groups,
            order: record.order,
        };
    }

    #[must_use]
    pub fn get(&self, project_id: &str) -> Option<&ClientFields> {
        self.known
            .iter()
            .find(|(id, _)| id == project_id)
            .map(|(_, fields)| fields)
    }

    /// Remember a project's fields, keeping its place when already known.
    pub fn remember(&mut self, project_id: &str, fields: ClientFields) {
        match self.known.iter_mut().find(|(id, _)| id == project_id) {
            Some((_, known)) => *known = fields,
            None => self.known.push((project_id.to_owned(), fields)),
        }
    }

    /// The record for the store's projects and groups and the signature it
    /// claims, or `None` when nothing it covers changed since the last write.
    /// The record omits env vars; the app adds them with [`Record::apply_env`].
    pub fn persist(&mut self, projects: &[Project], groups: &[Group]) -> Option<Written> {
        let before = self
            .known
            .iter()
            .map(|(id, fields)| (id.clone(), secret_keys(fields)))
            .collect::<Vec<_>>();
        for project in projects {
            self.remember(&project.id, ClientFields::of(project));
        }
        let drop_secrets = removed_secrets(&before, &self.known);
        let listed: Vec<&str> = projects.iter().map(|project| project.id.as_str()).collect();
        let order: Vec<String> = listed
            .iter()
            .map(|id| (*id).to_owned())
            .chain(
                self.layout
                    .order
                    .iter()
                    .filter(|id| !listed.contains(&id.as_str()))
                    .cloned(),
            )
            .collect();
        let signature =
            serde_json::to_string(&(&self.known, groups, &order, &listed)).unwrap_or_default();
        if self.last_signature.as_ref() == Some(&signature) {
            return None;
        }
        self.last_signature = Some(signature.clone());
        self.layout = Layout {
            groups: groups.to_vec(),
            order: order.clone(),
        };
        let record = Record {
            projects: self
                .known
                .iter()
                .map(|(id, fields)| (id.clone(), fields.persisted()))
                .collect(),
            groups: groups.to_vec(),
            order,
        };
        Some(Written {
            record,
            signature,
            drop_secrets,
        })
    }

    /// The write that claimed `signature` failed: release the claim so the
    /// next persist writes again, unless a newer persist claimed since.
    pub fn write_failed(&mut self, signature: &str) {
        if self.last_signature.as_deref() == Some(signature) {
            self.last_signature = None;
        }
    }

    /// Drop everything kept for a project this device deleted.
    pub fn forget(&mut self, project_id: &str) {
        self.known.retain(|(id, _)| id != project_id);
        for group in &mut self.layout.groups {
            group.project_ids.retain(|id| id != project_id);
        }
        self.layout.order.retain(|id| id != project_id);
        self.last_signature = None;
    }
}

#[cfg(test)]
#[path = "prefs_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "prefs_props_tests.rs"]
mod props_tests;
