//! Model catalogs for the composer selector (`selector-model.ts`,
//! `model-catalog.ts`, `use-model-catalog.ts`): extracting a uniform
//! [`ModelCatalog`] from either a `model`-category config option or the native
//! ACP `models` state, plus in-memory and persisted catalog lookups.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::options::flatten_config_option_values;

/// One model option in a [`ModelCatalog`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub value: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// Whether the model list came from a `category: "model"` config option or the
/// legacy native ACP `models` state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogSource {
    Config,
    Models,
}

/// One agent's model list, from whichever surface the agent advertises.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    pub id: String,
    pub source: CatalogSource,
    pub options: Vec<CatalogModel>,
    pub current_value: Option<String>,
}

/// Persistence key (`PersistenceKeys.agentModelCatalog`).
#[must_use]
pub fn model_catalog_key(config_id: &str) -> String {
    format!("agents/model-catalog/{config_id}")
}

/// `catalogModels`: flatten a `SessionConfigOption` into [`CatalogModel`] rows.
#[must_use]
pub fn catalog_models(option: &Value) -> Vec<CatalogModel> {
    flatten_config_option_values(option)
        .into_iter()
        .map(|entry| CatalogModel {
            value: entry.value,
            name: entry.name,
            description: entry.description,
        })
        .collect()
}

/// `catalogFromSessionState`: prefer a `category: "model"` config option with a
/// string `currentValue` and at least one option; fall back to `models.availableModels`.
#[must_use]
pub fn catalog_from_session_state(
    models: Option<&Value>,
    config_options: Option<&[Value]>,
) -> Option<ModelCatalog> {
    if let Some(options) = config_options {
        let found = options.iter().find(|o| {
            o.get("category").and_then(Value::as_str) == Some("model")
                && o.get("currentValue").is_some_and(Value::is_string)
                && o.get("options")
                    .and_then(Value::as_array)
                    .is_some_and(|list| !list.is_empty())
        });
        if let Some(option) = found {
            return Some(ModelCatalog {
                id: option
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                source: CatalogSource::Config,
                options: catalog_models(option),
                current_value: option
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
    }
    if let Some(models) = models.filter(|m| !m.is_null())
        && let Some(available) = models.get("availableModels").and_then(Value::as_array)
        && !available.is_empty()
    {
        let opts = available
            .iter()
            .filter_map(|m| {
                Some(CatalogModel {
                    value: m.get("modelId")?.as_str()?.to_owned(),
                    name: m
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    description: m
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                })
            })
            .collect::<Vec<_>>();
        if !opts.is_empty() {
            return Some(ModelCatalog {
                id: "model".to_owned(),
                source: CatalogSource::Models,
                options: opts,
                current_value: models
                    .get("currentModelId")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
    }
    None
}

/// `optionsFromPersisted`: project a `PersistedModelCatalog` JSON record into
/// `(models, configOptions)`.
#[must_use]
pub fn options_from_persisted(saved: &Value) -> (Option<Value>, Vec<Value>) {
    let models = saved.get("models").filter(|m| !m.is_null()).cloned();
    let config_options = match saved.get("modelOption").and_then(Value::as_object) {
        Some(opt) => {
            let mut full = opt.clone();
            full.insert("category".into(), json!("model"));
            full.insert("type".into(), json!("select"));
            vec![Value::Object(full)]
        }
        None => Vec::new(),
    };
    (models, config_options)
}

/// `catalogFromPersisted`: parse a `PersistedModelCatalog` JSON value into a [`ModelCatalog`].
#[must_use]
pub fn catalog_from_persisted(saved: Option<&Value>) -> Option<ModelCatalog> {
    let saved = saved.filter(|v| !v.is_null())?;
    let (models, config_options) = options_from_persisted(saved);
    catalog_from_session_state(models.as_ref(), Some(&config_options))
}

/// In-memory store of persisted model catalogs read on demand (`usePersistedCatalogs`
/// in `use-model-catalog.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistedCatalogs {
    /// `None` entry means "read completed, nothing saved".
    pub by_config: BTreeMap<String, Option<Value>>,
    /// Configs with an in-flight read.
    pub reading: BTreeSet<String>,
}

impl PersistedCatalogs {
    /// Returns true when the caller should issue a store read for `config_id`.
    pub fn request_read(&mut self, config_id: &str) -> bool {
        if config_id.is_empty()
            || self.by_config.contains_key(config_id)
            || self.reading.contains(config_id)
        {
            return false;
        }
        self.reading.insert(config_id.to_owned());
        true
    }

    /// Records a completed read: the saved record, or `None` when nothing is saved.
    /// A reply that a live persist overtook (the read is no longer in flight and the entry
    /// is set) is older than the entry and is ignored.
    pub fn on_read(&mut self, config_id: &str, saved: Option<Value>) {
        if !self.reading.remove(config_id) && self.by_config.contains_key(config_id) {
            return;
        }
        self.by_config
            .insert(config_id.to_owned(), saved.filter(|v| !v.is_null()));
    }

    /// A read that failed leaves the entry unset (`usePersistedCatalogs` only records a
    /// resolved read), so the next [`Self::request_read`] asks again.
    pub fn on_read_failed(&mut self, config_id: &str) {
        self.reading.remove(config_id);
    }

    /// Updates the in-memory copy when a live session persists a new catalog.
    pub fn on_persisted(&mut self, config_id: &str, catalog: Value) {
        self.reading.remove(config_id);
        self.by_config.insert(config_id.to_owned(), Some(catalog));
    }

    /// True once a persisted read has completed (whether found or empty).
    #[must_use]
    pub fn is_read(&self, config_id: &str) -> bool {
        self.by_config.contains_key(config_id)
    }

    /// Parsed [`ModelCatalog`] from the persisted store, if present.
    #[must_use]
    pub fn catalog(&self, config_id: &str) -> Option<ModelCatalog> {
        catalog_from_persisted(self.by_config.get(config_id)?.as_ref())
    }
}

/// Look up a config's known catalog from warm prepared session -> options cache ->
/// persisted catalog (`useKnownCatalogs`).
#[must_use]
pub fn known_catalog(
    acp: &crate::acp::State,
    persisted: &PersistedCatalogs,
    cwd: &str,
    config_id: &str,
) -> Option<ModelCatalog> {
    let prepared = (!cwd.is_empty()).then(|| {
        let key = format!("{config_id}\0{}\0", crate::js_trim(cwd));
        acp.prepared_sessions
            .get(&key)
            .and_then(|sid| acp.sessions.get(sid))
    });
    let prepared = prepared.flatten();
    let cache = acp.agent_options_cache.get(config_id);
    let models = prepared
        .and_then(|s| s.rest.get("models").filter(|v| !v.is_null()))
        .or_else(|| cache.and_then(|c| c.get("models").filter(|v| !v.is_null())));
    let config_options = prepared
        .and_then(|s| s.rest.get("configOptions").and_then(Value::as_array))
        .or_else(|| {
            cache
                .and_then(|c| c.get("configOptions"))
                .and_then(Value::as_array)
        })
        .map(Vec::as_slice);
    catalog_from_session_state(models, config_options).or_else(|| persisted.catalog(config_id))
}
