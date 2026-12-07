//! Starred models (`src/renderer/components/chat/agent-model-selector/favorite-models.ts`
//! and the favorite helpers in `selector-model.ts`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog::{CatalogModel, ModelCatalog};
use super::options::{
    THOUGHT_LEVEL_CATEGORY, flatten_config_option_values, is_binary_on_off_option,
    is_fast_mode_enabled,
};

pub const FAVORITES_STORAGE_KEY: &str = "termul.favoriteModels.v1";

/// Identity of a starred model: config id, model id, and optional option snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteKey {
    pub config_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<BTreeMap<String, String>>,
}

/// A stored starred model with its `addedAt` timestamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteModel {
    pub config_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<BTreeMap<String, String>>,
    pub added_at: String,
}

impl FavoriteModel {
    #[must_use]
    pub fn key(&self) -> FavoriteKey {
        FavoriteKey {
            config_id: self.config_id.clone(),
            model_id: self.model_id.clone(),
            options: self.options.clone(),
        }
    }
}

/// `optionsSignature`: stable JSON array of sorted `[optionId, value]` pairs,
/// or empty string when there are no options.
#[must_use]
pub fn options_signature(options: Option<&BTreeMap<String, String>>) -> String {
    let Some(options) = options else {
        return String::new();
    };
    if options.is_empty() {
        return String::new();
    }
    let entries: Vec<[&str; 2]> = options
        .iter()
        .map(|(k, v)| [k.as_str(), v.as_str()])
        .collect();
    serde_json::to_string(&entries).unwrap_or_default()
}

/// `favoriteKey`: builds a [`FavoriteKey`], dropping an empty option map.
#[must_use]
pub fn favorite_key(
    config_id: impl Into<String>,
    model_id: impl Into<String>,
    options: Option<BTreeMap<String, String>>,
) -> FavoriteKey {
    let options = options.filter(|m| !m.is_empty());
    FavoriteKey {
        config_id: config_id.into(),
        model_id: model_id.into(),
        options,
    }
}

/// JavaScript `encodeURIComponent` percent-encoding.
fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unescaped {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `favoritePath`: backend resource path for one favorite.
#[must_use]
pub fn favorite_path(key: &FavoriteKey) -> String {
    let path = format!(
        "/me/favorite-models/{}/{}",
        encode_uri_component(&key.config_id),
        encode_uri_component(&key.model_id)
    );
    let sig = options_signature(key.options.as_ref());
    if sig.is_empty() {
        path
    } else {
        format!("{path}?options={}", encode_uri_component(&sig))
    }
}

/// `favoriteId`: unique key string (`configId\0modelId[\0signature]`).
#[must_use]
pub fn favorite_id(key: &FavoriteKey) -> String {
    let sig = options_signature(key.options.as_ref());
    if sig.is_empty() {
        format!("{}\0{}", key.config_id, key.model_id)
    } else {
        format!("{}\0{}\0{sig}", key.config_id, key.model_id)
    }
}

#[must_use]
pub fn favorite_model_id(item: &FavoriteModel) -> String {
    favorite_id(&item.key())
}

/// `sameFavorite`.
#[must_use]
pub fn same_favorite(a: &FavoriteKey, b: &FavoriteKey) -> bool {
    favorite_id(a) == favorite_id(b)
}

/// `byAddedAt`: oldest first; ties keep their stored order.
#[must_use]
pub fn by_added_at(favorites: &[FavoriteModel]) -> Vec<FavoriteModel> {
    let mut indexed: Vec<(usize, FavoriteModel)> =
        favorites.iter().cloned().enumerate().collect();
    indexed.sort_by(|(ai, a), (bi, b)| a.added_at.cmp(&b.added_at).then(ai.cmp(bi)));
    indexed.into_iter().map(|(_, f)| f).collect()
}

/// `parseFavorites`: reads a JSON array of favorites; anything unreadable is empty.
#[must_use]
pub fn parse_favorites(raw: Option<&str>) -> Vec<FavoriteModel> {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(config_id), Some(model_id), Some(added_at)) = (
            obj.get("configId").and_then(Value::as_str).filter(|s| !s.is_empty()),
            obj.get("modelId").and_then(Value::as_str).filter(|s| !s.is_empty()),
            obj.get("addedAt").and_then(Value::as_str),
        ) else {
            continue;
        };
        let options = match obj.get("options") {
            None => None,
            Some(Value::Object(map)) => {
                let mut opts = BTreeMap::new();
                let mut valid = true;
                for (k, v) in map {
                    if let Some(s) = v.as_str() {
                        opts.insert(k.clone(), s.to_owned());
                    } else {
                        valid = false;
                        break;
                    }
                }
                if !valid {
                    continue;
                }
                Some(opts)
            }
            Some(_) => continue,
        };
        let model = FavoriteModel {
            config_id: config_id.to_owned(),
            model_id: model_id.to_owned(),
            options,
            added_at: added_at.to_owned(),
        };
        let id = favorite_model_id(&model);
        if seen.insert(id) {
            out.push(model);
        }
    }
    out
}

/// Optimistic per-key LWW store (`createFavoritesStore` in `favorite-models.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoritesStore {
    items: Vec<FavoriteModel>,
    confirmed: BTreeMap<String, Option<FavoriteModel>>,
    latest: BTreeMap<String, u64>,
    seq: u64,
}

/// A write the host adapter must carry out for a [`FavoritesStore::begin_set`] call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavoriteWrite {
    pub seq: u64,
    pub key: FavoriteKey,
    pub next: Option<FavoriteModel>,
}

impl FavoritesStore {
    #[must_use]
    pub fn new(initial: Vec<FavoriteModel>) -> Self {
        Self {
            items: by_added_at(&initial),
            confirmed: BTreeMap::new(),
            latest: BTreeMap::new(),
            seq: 0,
        }
    }

    #[must_use]
    pub fn list(&self) -> &[FavoriteModel] {
        &self.items
    }

    #[must_use]
    pub fn contains(&self, key: &FavoriteKey) -> bool {
        self.items.iter().any(|item| same_favorite(&item.key(), key))
    }

    /// Optimistic toggle: returns a [`FavoriteWrite`] if the list changed, or
    /// `None` if idempotent no-op.
    pub fn begin_set(
        &mut self,
        key: FavoriteKey,
        on: bool,
        added_at: impl Into<String>,
    ) -> Option<FavoriteWrite> {
        let id = favorite_id(&key);
        let current = self
            .items
            .iter()
            .find(|item| same_favorite(&item.key(), &key))
            .cloned();
        if on == current.is_some() {
            return None;
        }
        self.confirmed.entry(id.clone()).or_insert(current);
        let next = if on {
            let clean = favorite_key(key.config_id.clone(), key.model_id.clone(), key.options.clone());
            Some(FavoriteModel {
                config_id: clean.config_id,
                model_id: clean.model_id,
                options: clean.options,
                added_at: added_at.into(),
            })
        } else {
            None
        };
        self.seq += 1;
        let mine = self.seq;
        self.latest.insert(id, mine);
        self.replace(&key, next.clone());
        Some(FavoriteWrite {
            seq: mine,
            key,
            next,
        })
    }

    /// Adapter write succeeded.
    pub fn confirm(&mut self, write: &FavoriteWrite) {
        let id = favorite_id(&write.key);
        if self.latest.contains_key(&id) {
            self.confirmed.insert(id.clone(), write.next.clone());
        }
        if self.latest.get(&id) == Some(&write.seq) {
            self.latest.remove(&id);
            self.confirmed.remove(&id);
        }
    }

    /// Adapter write failed: rolls back if no newer write superseded it.
    pub fn rollback(&mut self, write: &FavoriteWrite) {
        let id = favorite_id(&write.key);
        if self.latest.get(&id) == Some(&write.seq) {
            let prev = self.confirmed.remove(&id).flatten();
            self.latest.remove(&id);
            self.replace(&write.key, prev);
        }
    }

    /// Adopt an external reload (e.g. another window/device) while preserving
    /// keys with an in-flight write.
    pub fn reload(&mut self, loaded: Vec<FavoriteModel>) {
        let loaded = by_added_at(&loaded);
        for id in self.latest.keys() {
            let external = loaded
                .iter()
                .find(|item| favorite_model_id(item) == *id)
                .cloned();
            self.confirmed.insert(id.clone(), external);
        }
        let mut combined: Vec<FavoriteModel> = loaded
            .into_iter()
            .filter(|item| !self.latest.contains_key(&favorite_model_id(item)))
            .collect();
        combined.extend(
            self.items
                .iter()
                .filter(|item| self.latest.contains_key(&favorite_model_id(item)))
                .cloned(),
        );
        self.items = by_added_at(&combined);
    }

    fn replace(&mut self, key: &FavoriteKey, next: Option<FavoriteModel>) {
        let mut rest: Vec<FavoriteModel> = self
            .items
            .iter()
            .filter(|item| !same_favorite(&item.key(), key))
            .cloned()
            .collect();
        if let Some(item) = next {
            rest.push(item);
        }
        self.items = by_added_at(&rest);
    }
}

fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn is_effort_option_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.contains("effort")
        || lower.contains("thought")
        || lower.contains("thinking")
        || lower.contains("reasoning")
}

fn is_on_off_value(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "false" | "on" | "off" | "enabled" | "disabled"
    )
}

fn is_on_value(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "true" | "on" | "enabled")
}

fn value_name(option: Option<&Value>, value: &str) -> String {
    if let Some(option) = option
        && let Some(found) = flatten_config_option_values(option)
            .into_iter()
            .find(|entry| entry.value == value)
    {
        let trimmed = crate::js_trim(&found.name);
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    title_case(value)
}

/// `snapshotEffortLabel`: the effort a favorite's snapshot holds ("High"), or `None`.
#[must_use]
pub fn snapshot_effort_label(
    options: Option<&BTreeMap<String, String>>,
    agent_options: &[Value],
) -> Option<String> {
    let options = options?;
    let effort_option = agent_options
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some(THOUGHT_LEVEL_CATEGORY));
    let option_id = match effort_option {
        Some(o) => o.get("id").and_then(Value::as_str),
        None => options
            .iter()
            .find(|(id, val)| is_effort_option_id(id) && !is_on_off_value(val))
            .map(|(id, _)| id.as_str()),
    };
    let value = option_id.and_then(|id| options.get(id))?;
    Some(value_name(effort_option, value))
}

fn snapshot_value_label(option: Option<&Value>, option_id: &str, value: &str) -> Option<String> {
    let on_off = match option {
        Some(opt) => is_binary_on_off_option(opt),
        None => is_on_off_value(value),
    };
    if !on_off {
        return Some(value_name(option, value));
    }
    let on = match option {
        Some(opt) => is_fast_mode_enabled(opt, Some(value)),
        None => is_on_value(value),
    };
    if !on {
        return None;
    }
    let name = option
        .and_then(|o| o.get("name").and_then(Value::as_str))
        .map(crate::js_trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| title_case(option_id));
    if name.to_ascii_lowercase().contains("fast") {
        Some("Fast".to_owned())
    } else {
        Some(name)
    }
}

/// One resolved favorite ready to render (`resolveFavorites`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedFavorite {
    pub config_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<BTreeMap<String, String>>,
    pub added_at: String,
    pub model: CatalogModel,
    pub label: Option<String>,
}

/// `resolveFavorites`: visible favorites in starred order, with disambiguated labels
/// when twins share a `(configId, modelId, effort)`.
pub fn resolve_favorites<FCat, FInst, FOpts>(
    favorites: &[FavoriteModel],
    mut catalog_of: FCat,
    mut installed: FInst,
    mut options_of: FOpts,
) -> Vec<ResolvedFavorite>
where
    FCat: FnMut(&str) -> Option<ModelCatalog>,
    FInst: FnMut(&str) -> bool,
    FOpts: FnMut(&str) -> Vec<Value>,
{
    let mut shown: Vec<ResolvedFavorite> = Vec::new();
    for fav in favorites {
        if !installed(&fav.config_id) {
            continue;
        }
        let Some(model) = catalog_of(&fav.config_id)
            .and_then(|cat| cat.options.into_iter().find(|m| m.value == fav.model_id))
        else {
            continue;
        };
        let agent_opts = options_of(&fav.config_id);
        let label = snapshot_effort_label(fav.options.as_ref(), &agent_opts);
        shown.push(ResolvedFavorite {
            config_id: fav.config_id.clone(),
            model_id: fav.model_id.clone(),
            options: fav.options.clone(),
            added_at: fav.added_at.clone(),
            model,
            label,
        });
    }
    let snapshot = shown.clone();
    shown
        .into_iter()
        .enumerate()
        .map(|(idx, mut entry)| {
            let twins: Vec<&ResolvedFavorite> = snapshot
                .iter()
                .enumerate()
                .filter(|(j, other)| {
                    *j != idx
                        && other.config_id == entry.config_id
                        && other.model_id == entry.model_id
                        && other.label == entry.label
                })
                .map(|(_, other)| other)
                .collect();
            if twins.is_empty() {
                return entry;
            }
            let mut differing = BTreeSet::new();
            for twin in twins {
                let mut keys = BTreeSet::new();
                if let Some(opts) = &twin.options {
                    keys.extend(opts.keys().cloned());
                }
                if let Some(opts) = &entry.options {
                    keys.extend(opts.keys().cloned());
                }
                for id in keys {
                    let tv = twin.options.as_ref().and_then(|m| m.get(&id));
                    let ev = entry.options.as_ref().and_then(|m| m.get(&id));
                    if tv != ev {
                        differing.insert(id);
                    }
                }
            }
            let agent_opts = options_of(&entry.config_id);
            let mut parts: Vec<String> = Vec::new();
            if let Some(base) = &entry.label
                && !base.is_empty()
            {
                parts.push(base.clone());
            }
            for id in differing {
                let Some(val) = entry.options.as_ref().and_then(|m| m.get(&id)) else {
                    continue;
                };
                let opt = agent_opts
                    .iter()
                    .find(|o| o.get("id").and_then(Value::as_str) == Some(id.as_str()));
                if let Some(extra) = snapshot_value_label(opt, &id, val) {
                    parts.push(extra);
                }
            }
            entry.label = if parts.is_empty() {
                None
            } else {
                Some(parts.join(" · "))
            };
            entry
        })
        .collect()
}

/// `favoriteRowName`: `"<model> · <label>"` or trimmed model name.
#[must_use]
pub fn favorite_row_name(name: &str, label: Option<&str>) -> String {
    let trimmed = crate::js_trim(name);
    match label.filter(|l| !l.is_empty()) {
        Some(label) => format!("{trimmed} · {label}"),
        None => trimmed.to_owned(),
    }
}

/// `snapshotMatches`: true when every snapshot value matches the live values.
#[must_use]
pub fn snapshot_matches(
    options: Option<&BTreeMap<String, String>>,
    live: &BTreeMap<String, String>,
) -> bool {
    if live.is_empty() {
        return true;
    }
    let Some(options) = options else {
        return true;
    };
    options
        .iter()
        .all(|(option_id, value)| live.get(option_id) == Some(value))
}
