//! Replays the `selector` vectors recorded from `selector-model.ts`,
//! `favorite-models.ts`, `provider-setup.ts`, `chat-input-bar-config.ts`,
//! and `SelectorFooter.tsx` against `model::selector`.

use std::collections::{BTreeMap, BTreeSet};

use model::selector::{
    self, AgentRail, AgentStatus, AgentTab, AgentTabSource, CatalogModel, FavoriteKey,
    FavoriteModel, ModelCatalog, PrepareError, SaveState, StoredConfig, SupportedEntry,
};
use serde_json::{Value, json};

use crate::common::{diff, parse, to_value};

fn parse_entry(v: &Value) -> Result<SupportedEntry, String> {
    let id = v["id"].as_str().unwrap_or_default().to_owned();
    let config_id = v["configId"].as_str().unwrap_or_default().to_owned();
    let agent_name = v
        .pointer("/agent/name")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_owned();
    let version = v
        .pointer("/agent/version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let description = v
        .pointer("/agent/description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let config = v
        .get("config")
        .filter(|c| c.is_object())
        .and_then(StoredConfig::from_value);
    let status: AgentStatus = parse(&v["status"])?;
    let installable = v.get("install").is_some_and(|i| !i.is_null());
    let runtime_launcher = v
        .get("runtimeLauncher")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let unavailable_reason = v
        .get("unavailableReason")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let installed_version = v
        .get("installedVersion")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(SupportedEntry {
        id,
        config_id,
        agent_name,
        version,
        description,
        config,
        status,
        installable,
        runtime_launcher,
        unavailable_reason,
        installed_version,
        external_version: None,
    })
}

fn parse_tab(v: &Value) -> Result<AgentTab, String> {
    let config_id = v["configId"].as_str().unwrap_or_default().to_owned();
    let name = v["name"].as_str().unwrap_or_default().to_owned();
    let config = v
        .get("config")
        .filter(|c| c.is_object())
        .and_then(StoredConfig::from_value);
    let entry = match v.get("entry").filter(|e| e.is_object()) {
        Some(e) => Some(parse_entry(e)?),
        None => None,
    };
    Ok(AgentTab {
        config_id,
        name,
        config,
        entry,
    })
}

fn parse_configs(v: &Value) -> Vec<StoredConfig> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(StoredConfig::from_value)
        .collect()
}

fn parse_entries(v: &Value) -> Result<Vec<SupportedEntry>, String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(parse_entry)
        .collect()
}

fn eval(action: &str, args: &[Value]) -> Result<Value, String> {
    Ok(match action {
        "rowAccessibleName" => {
            let name = args[0]["name"].as_str().unwrap_or_default();
            let agent = args[0].get("agentName").and_then(Value::as_str);
            json!(selector::row_accessible_name(name, agent))
        }
        "rowTooltip" => {
            let name = args[0]["name"].as_str().unwrap_or_default();
            let agent = args[0].get("agentName").and_then(Value::as_str);
            let details = args[0].get("details").and_then(Value::as_str);
            json!(selector::row_tooltip(name, agent, details))
        }
        "rowTooltipDescription" => {
            let agent = args[0].get("agentName").and_then(Value::as_str);
            let in_name = args[0]["agentInName"].as_bool().unwrap_or(false);
            let details = args[0].get("details").and_then(Value::as_str);
            json!(selector::row_tooltip_description(agent, in_name, details))
        }
        "rowHasDescription" => {
            json!(selector::row_has_description(args[0].as_str().unwrap_or_default()))
        }
        "editButtonAccessibleName" => {
            let name = args[0]["name"].as_str().unwrap_or_default();
            let thinking = args[0].get("thinking").and_then(Value::as_str);
            let sections = args[0]["sections"].as_str().unwrap_or_default();
            let in_fav = args[0]
                .get("inFavorites")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            json!(selector::edit_button_accessible_name(
                name, thinking, sections, in_fav
            ))
        }
        "capabilitySummary" => json!(selector::capability_summary(args.first())),
        "catalogFromSessionState" => {
            let models = args.first().filter(|v| !v.is_null());
            let options = args.get(1).and_then(Value::as_array).map(Vec::as_slice);
            to_value(&selector::catalog_from_session_state(models, options))
        }
        "catalogFromPersisted" => {
            to_value(&selector::catalog_from_persisted(args.first()))
        }
        "armableConfigId" => {
            let entry = parse_entry(&args[0])?;
            let configs = parse_configs(&args[1]);
            json!(selector::armable_config_id(&entry, &configs))
        }
        "entryDisableReason" => {
            let entry = parse_entry(&args[0])?;
            json!(selector::entry_disable_reason(&entry))
        }
        "agentTabSelected" => {
            let tab = parse_tab(&args[0])?;
            let cid = args.get(1).and_then(Value::as_str);
            json!(selector::agent_tab_selected(&tab, cid))
        }
        "agentTabViewId" => {
            let tab = parse_tab(&args[0])?;
            let cid = args.get(1).and_then(Value::as_str);
            json!(selector::agent_tab_view_id(&tab, cid))
        }
        "isInstalledTab" => {
            let tab = parse_tab(&args[0])?;
            json!(selector::is_installed_tab(&tab))
        }
        "agentGroup" => {
            let tab = parse_tab(&args[0])?;
            let configs = parse_configs(&args[1]);
            let cid = args.get(2).and_then(Value::as_str);
            to_value(&selector::agent_group(&tab, &configs, cid))
        }
        "stableAgentTabs" => {
            let entries = parse_entries(&args[0]["entries"])?;
            let configs = parse_configs(&args[0]["agentConfigs"]);
            let src = AgentTabSource {
                current_config_id: args[0].get("currentConfigId").and_then(Value::as_str),
                armed_config_id: args[0].get("armedConfigId").and_then(Value::as_str),
                view_config_id: args[0].get("viewConfigId").and_then(Value::as_str),
                entries: &entries,
                agent_configs: &configs,
            };
            let cap = args[0]["capacity"].as_u64().unwrap_or(1) as usize;
            let split = selector::stable_agent_tabs(&src, cap);
            json!({
                "visible": split.visible.iter().map(|t| json!({ "configId": t.config_id, "name": t.name })).collect::<Vec<_>>(),
                "overflow": split.overflow.iter().map(|t| json!({ "configId": t.config_id, "name": t.name })).collect::<Vec<_>>(),
            })
        }
        "buildAgentTabs" => {
            let entries = parse_entries(&args[0]["entries"])?;
            let configs = parse_configs(&args[0]["agentConfigs"]);
            let src = AgentTabSource {
                current_config_id: args[0].get("currentConfigId").and_then(Value::as_str),
                armed_config_id: args[0].get("armedConfigId").and_then(Value::as_str),
                view_config_id: args[0].get("viewConfigId").and_then(Value::as_str),
                entries: &entries,
                agent_configs: &configs,
            };
            let max = args[0]
                .get("max")
                .and_then(Value::as_u64)
                .map_or(selector::MAX_VISIBLE_AGENT_TABS, |n| n as usize);
            let split = selector::build_agent_tabs(&src, max);
            json!({
                "visible": split.visible.iter().map(|t| json!({ "configId": t.config_id, "name": t.name })).collect::<Vec<_>>(),
                "overflow": split.overflow.iter().map(|t| json!({ "configId": t.config_id, "name": t.name })).collect::<Vec<_>>(),
            })
        }
        "orderAndSplit" => {
            let tabs: Vec<AgentTab> = args[0]["tabs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(parse_tab)
                .collect::<Result<_, _>>()?;
            let configs = parse_configs(&args[0]["configs"]);
            let cid = args[0].get("currentConfigId").and_then(Value::as_str);
            let cap = args[0]["capacity"].as_u64().unwrap_or(1) as usize;
            let group_of = |t: &AgentTab| selector::agent_group(t, &configs, cid);
            let ordered = selector::order_agent_tabs(&tabs, group_of);
            let split = selector::split_agent_tabs(&ordered, cap, group_of);
            let grouped = selector::group_agent_tabs(&split.overflow, group_of);
            json!({
                "ordered": ordered.iter().map(|t| &t.config_id).collect::<Vec<_>>(),
                "visible": split.visible.iter().map(|t| &t.config_id).collect::<Vec<_>>(),
                "groups": grouped.iter().map(|g| json!({
                    "group": g.group,
                    "label": g.label,
                    "ids": g.tabs.iter().map(|t| &t.config_id).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        }
        "tabTrackCapacity" => {
            let len = args[0].as_u64().unwrap_or(0) as usize;
            let pitch = args[1].as_u64().unwrap_or(1) as usize;
            let pad = args.get(2).and_then(Value::as_u64).unwrap_or(0) as usize;
            json!(selector::tab_track_capacity(len, pitch, pad))
        }
        "agentTrackCapacity" => {
            let rail: AgentRail = parse(&args[0]["rail"])?;
            let touch = args[0]["touch"].as_bool().unwrap_or(false);
            let width = args[0]
                .get("width")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            json!(selector::agent_track_capacity(rail, touch, width))
        }
        "modelMatches" => {
            let model: CatalogModel = parse(&args[0])?;
            let query = args[1].as_str().unwrap_or_default();
            json!(selector::model_matches(&model, query))
        }
        "isContextOption" => json!(selector::is_context_option(&args[0])),
        "splitContextOption" => {
            let list = args[0].as_array().cloned().unwrap_or_default();
            let (ctx, rest) = selector::split_context_option(&list);
            json!({
                "context": ctx.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str),
                "rest": rest.iter().filter_map(|o| o.get("id").and_then(Value::as_str)).collect::<Vec<_>>(),
            })
        }
        "optionsSignature" => {
            let opts: Option<BTreeMap<String, String>> = args
                .first()
                .filter(|v| v.is_object())
                .map(parse)
                .transpose()?;
            json!(selector::options_signature(opts.as_ref()))
        }
        "favoriteKey" => {
            let cid = args[0].as_str().unwrap_or_default();
            let mid = args[1].as_str().unwrap_or_default();
            let opts: Option<BTreeMap<String, String>> = args
                .get(2)
                .filter(|v| v.is_object())
                .map(parse)
                .transpose()?;
            to_value(&selector::favorite_key(cid, mid, opts))
        }
        "favoritePath" => {
            let key: FavoriteKey = parse(&args[0])?;
            json!(selector::favorite_path(&key))
        }
        "favoriteId" => {
            let key: FavoriteKey = parse(&args[0])?;
            json!(selector::favorite_id(&key))
        }
        "sameFavorite" => {
            let a: FavoriteKey = parse(&args[0])?;
            let b: FavoriteKey = parse(&args[1])?;
            json!(selector::same_favorite(&a, &b))
        }
        "parseFavorites" => {
            let raw = args.first().and_then(Value::as_str);
            to_value(&selector::parse_favorites(raw))
        }
        "snapshotEffortLabel" => {
            let opts: Option<BTreeMap<String, String>> = args
                .first()
                .filter(|v| v.is_object())
                .map(parse)
                .transpose()?;
            let agent_opts = args
                .get(1)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            json!(selector::snapshot_effort_label(opts.as_ref(), &agent_opts))
        }
        "resolveFavorites" => {
            let favorites: Vec<FavoriteModel> = parse(&args[0]["favorites"])?;
            let catalogs: BTreeMap<String, Option<ModelCatalog>> = parse(&args[0]["catalogs"])?;
            let installed: BTreeSet<String> = parse(&args[0]["installedIds"])?;
            let options_by_config: BTreeMap<String, Vec<Value>> =
                parse(&args[0]["optionsByConfig"])?;
            let resolved = selector::resolve_favorites(
                &favorites,
                |id| catalogs.get(id).cloned().flatten(),
                |id| installed.contains(id),
                |id| options_by_config.get(id).cloned().unwrap_or_default(),
            );
            json!(
                resolved
                    .into_iter()
                    .map(|item| {
                        let row_name =
                            selector::favorite_row_name(&item.model.name, item.label.as_deref());
                        json!({
                            "configId": item.config_id,
                            "modelId": item.model_id,
                            "label": item.label,
                            "rowName": row_name,
                        })
                    })
                    .collect::<Vec<_>>()
            )
        }
        "snapshotMatches" => {
            let opts: Option<BTreeMap<String, String>> = args
                .first()
                .filter(|v| v.is_object())
                .map(parse)
                .transpose()?;
            let live: BTreeMap<String, String> = parse(&args[1])?;
            json!(selector::snapshot_matches(opts.as_ref(), &live))
        }
        "setupPhase" => {
            let stored = args[0]["stored"].as_bool().unwrap_or(false);
            let save: SaveState = parse(&args[0]["save"])?;
            let models_known = args[0]["modelsKnown"].as_bool().unwrap_or(false);
            let err = args[0]
                .get("prepareError")
                .filter(|v| v.is_object())
                .and_then(PrepareError::from_value);
            let phase = selector::setup_phase(stored, &save, models_known, err.as_ref());
            // For SignIn, TS returns the full prepareError (including `definite`).
            match phase {
                selector::SetupPhase::SignIn { .. } => {
                    json!({ "kind": "sign-in", "error": args[0]["prepareError"] })
                }
                other => to_value(&other),
            }
        }
        "composerOptionControls" => {
            let models = args[0].get("models").filter(|v| !v.is_null());
            let modes = args[0].get("modes").filter(|v| !v.is_null());
            let config_options = args[0]["configOptions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let res = selector::composer_option_controls(models, modes, &config_options);
            let fast_enabled = res
                .fast_mode
                .as_ref()
                .map(|fm| selector::is_fast_mode_enabled(fm, None));
            let fast_opposite = res
                .fast_mode
                .as_ref()
                .and_then(|fm| selector::opposite_fast_mode_value(fm, None));
            json!({
                "modelId": res.model_option.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str),
                "modelSource": res.model_source,
                "thoughtId": res.thought_level.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str),
                "fastId": res.fast_mode.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str),
                "fastEnabled": fast_enabled,
                "fastOpposite": fast_opposite,
                "modelConfigIds": res.model_config.iter().filter_map(|o| o.get("id").and_then(Value::as_str)).collect::<Vec<_>>(),
                "genericIds": res.generic_options.iter().filter_map(|o| o.get("id").and_then(Value::as_str)).collect::<Vec<_>>(),
            })
        }
        "effortGrid" => {
            let count = args[0].as_u64().unwrap_or(0) as usize;
            to_value(&selector::effort_grid(count))
        }
        other => return Err(format!("selector has no replay for {other}")),
    })
}

pub fn replay(vector: &Value) -> Result<usize, String> {
    let steps = vector["steps"].as_array().ok_or("no steps")?;
    for (index, recorded) in steps.iter().enumerate() {
        let action = recorded["event"]["action"].as_str().unwrap_or_default();
        let args = recorded["event"]["args"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let got = eval(action, args).map_err(|e| format!("step {index} ({action}): {e}"))?;
        let want = recorded.get("result").unwrap_or(&Value::Null);
        if let Some(problem) = diff("result", want, &got) {
            return Err(format!("step {index} ({action}) {problem}"));
        }
    }
    Ok(steps.len())
}
