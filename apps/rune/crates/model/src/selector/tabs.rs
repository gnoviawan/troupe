//! Agent tabs, groups, stable ordering, track capacity, search matching, and
//! catalog entry projection (`selector-model.ts`, `supported-acp-agents.ts`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::aliases::{
    canonical_agent_display_name, canonical_agent_id, is_legacy_agent_id,
    registry_agent_id_from_configs, same_agent_id,
};
use super::catalog::CatalogModel;

pub const MAX_VISIBLE_AGENT_TABS: usize = 4;
pub const MORE_AGENTS_VIEW: &str = "\0more";

/// V2 track geometry, in px (`AGENT_TRACK` in `selector-model.ts`).
pub const TRACK_LIST_MAX_HEIGHT: usize = 288; // max-h-72 = 72 * 4
pub const TRACK_RAIL_PADDING: usize = 8; // 2 * py-1 = 2 * 4
pub const TRACK_RAIL_PITCH: usize = 28; // size-7 = 7 * 4
pub const TRACK_RAIL_PITCH_TOUCH: usize = 44; // size-11 = 11 * 4
pub const TRACK_STRIP_WIDTH: usize = 300;
pub const TRACK_STRIP_PADDING: usize = 8;
pub const TRACK_STRIP_PADDING_TOUCH: usize = 24;
pub const TRACK_STRIP_PITCH: usize = 36; // w-9 = 9 * 4
pub const TRACK_STRIP_PITCH_TOUCH: usize = 44; // w-11 = 11 * 4
pub const TRACK_STRIP_FALLBACK_SLOTS: usize = 5;

/// `SupportedAcpAgentStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentStatus {
    Ready,
    InstallRequired,
    NeedsRuntime,
    ManualInstall,
    Unavailable,
}

/// Minimal stored config info the selector reads (`StoredAgentConfig`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredConfig {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub allow_terminal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Raw JSON kept so saving/spawning preserves unknown fields.
    #[serde(skip)]
    pub raw: Value,
}

impl StoredConfig {
    /// Parse a stored agent JSON object (`acp/agents`).
    #[must_use]
    pub fn from_value(raw: &Value) -> Option<Self> {
        let id = raw.get("id")?.as_str().filter(|s| !s.is_empty())?.to_owned();
        let name = raw
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        let config_id = raw
            .get("configId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let template_id = raw
            .get("templateId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let command = raw
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let args = raw
            .get("args")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let env = raw
            .get("env")
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let allow_terminal = raw
            .get("allowTerminal")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let icon = raw
            .get("icon")
            .and_then(Value::as_str)
            .map(str::to_owned);
        Some(Self {
            id,
            config_id,
            name,
            template_id,
            command,
            args,
            env,
            allow_terminal,
            icon,
            raw: raw.clone(),
        })
    }

    /// Serialize to a JSON value suitable for saving in `acp/agents`.
    #[must_use]
    pub fn to_save_value(&self) -> Value {
        if self.raw.is_object() {
            return self.raw.clone();
        }
        let mut obj = serde_json::Map::new();
        obj.insert("id".into(), json!(self.id));
        if let Some(cid) = &self.config_id {
            obj.insert("configId".into(), json!(cid));
        }
        obj.insert("name".into(), json!(self.name));
        if let Some(tid) = &self.template_id {
            obj.insert("templateId".into(), json!(tid));
        }
        obj.insert("command".into(), json!(self.command));
        obj.insert("args".into(), json!(self.args));
        obj.insert("env".into(), json!(self.env));
        obj.insert("allowTerminal".into(), json!(self.allow_terminal));
        if let Some(icon) = &self.icon {
            obj.insert("icon".into(), json!(icon));
        }
        Value::Object(obj)
    }
}

/// Minimal `SupportedAcpAgentEntry` fields read by the selector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportedEntry {
    pub id: String,
    pub config_id: String,
    pub agent_name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub config: Option<StoredConfig>,
    pub status: AgentStatus,
    #[serde(default)]
    pub installable: bool,
    #[serde(default)]
    pub runtime_launcher: Option<String>,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
    #[serde(default)]
    pub installed_version: Option<String>,
}

/// `AgentTab` in `selector-model.ts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTab {
    pub config_id: String,
    pub name: String,
    pub config: Option<StoredConfig>,
    pub entry: Option<SupportedEntry>,
}

/// `AgentGroup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentGroup {
    Ready,
    Setup,
    Install,
}

impl AgentGroup {
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Ready => 0,
            Self::Setup => 1,
            Self::Install => 2,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Setup => "Needs setup",
            Self::Install => "Install",
        }
    }
}

pub const AGENT_GROUPS: [AgentGroup; 3] =
    [AgentGroup::Ready, AgentGroup::Setup, AgentGroup::Install];

/// `AgentTabGroup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTabGroup {
    pub group: AgentGroup,
    pub label: String,
    pub tabs: Vec<AgentTab>,
}

/// `armableConfigId`.
#[must_use]
pub fn armable_config_id(
    entry: &SupportedEntry,
    agent_configs: &[StoredConfig],
) -> Option<String> {
    let candidate = entry
        .config
        .as_ref()
        .map_or(entry.config_id.as_str(), |c| c.id.as_str());
    agent_configs
        .iter()
        .any(|c| c.id == candidate)
        .then(|| candidate.to_owned())
}

/// `entryDisableReason`.
#[must_use]
pub fn entry_disable_reason(entry: &SupportedEntry) -> Option<String> {
    match entry.status {
        AgentStatus::ManualInstall => Some(
            entry
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Manual install required".to_owned()),
        ),
        AgentStatus::Unavailable => Some(
            entry
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Not available on this platform".to_owned()),
        ),
        AgentStatus::NeedsRuntime => Some(
            entry
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Runtime missing".to_owned()),
        ),
        AgentStatus::Ready | AgentStatus::InstallRequired => None,
    }
}

/// `agentTabSelected`: true when this tab is the agent named by `config_id`,
/// including a legacy alias.
#[must_use]
pub fn agent_tab_selected(tab: &AgentTab, config_id: Option<&str>) -> bool {
    let Some(config_id) = config_id.filter(|s| !s.is_empty()) else {
        return false;
    };
    if tab.config_id == config_id
        || tab.config.as_ref().is_some_and(|c| c.id == config_id)
    {
        return true;
    }
    if same_agent_id(&tab.config_id, config_id) {
        return true;
    }
    if let Some(cfg) = &tab.config
        && same_agent_id(&cfg.id, config_id)
    {
        return true;
    }
    let registry_id = registry_agent_id_from_configs(&[
        tab.config.as_ref().map(|c| c.id.as_str()),
        Some(tab.config_id.as_str()),
    ]);
    tab.entry.as_ref().is_some_and(|entry| {
        registry_id.is_some()
            && is_legacy_agent_id(config_id)
            && registry_id == Some(canonical_agent_id(config_id))
            && entry.id == canonical_agent_id(config_id)
    })
}

/// `agentTabViewId`: keep the chat's saved id when clicking its own tab.
#[must_use]
pub fn agent_tab_view_id(tab: &AgentTab, current_config_id: Option<&str>) -> String {
    if let Some(current) = current_config_id
        && agent_tab_selected(tab, Some(current))
    {
        return current.to_owned();
    }
    tab.config_id.clone()
}

fn tab_from_entry(entry: &SupportedEntry, agent_configs: &[StoredConfig]) -> AgentTab {
    let config_id =
        armable_config_id(entry, agent_configs).unwrap_or_else(|| entry.config_id.clone());
    let name = entry
        .config
        .as_ref()
        .map_or_else(|| entry.agent_name.clone(), |c| c.name.clone());
    let config = entry
        .config
        .clone()
        .or_else(|| agent_configs.iter().find(|c| c.id == config_id).cloned());
    AgentTab {
        config_id,
        name,
        config,
        entry: Some(entry.clone()),
    }
}

/// Inputs to `build_agent_tabs` and `stable_agent_tabs`.
#[derive(Clone, Debug)]
pub struct AgentTabSource<'a> {
    pub current_config_id: Option<&'a str>,
    pub armed_config_id: Option<&'a str>,
    pub view_config_id: Option<&'a str>,
    pub entries: &'a [SupportedEntry],
    pub agent_configs: &'a [StoredConfig],
}

fn pinned_tab(
    all: &[AgentTab],
    agent_configs: &[StoredConfig],
    config_id: Option<&str>,
) -> Option<AgentTab> {
    let config_id = config_id.filter(|s| !s.is_empty())?;
    if let Some(found) = all.iter().find(|t| agent_tab_selected(t, Some(config_id))) {
        return Some(found.clone());
    }
    let config = agent_configs.iter().find(|c| c.id == config_id)?;
    Some(AgentTab {
        config_id: config_id.to_owned(),
        name: canonical_agent_display_name(&config.id, &config.name),
        config: Some(config.clone()),
        entry: None,
    })
}

/// `allAgentTabs`.
#[must_use]
pub fn all_agent_tabs(source: &AgentTabSource<'_>) -> Vec<AgentTab> {
    let all: Vec<AgentTab> = source
        .entries
        .iter()
        .map(|entry| tab_from_entry(entry, source.agent_configs))
        .collect();
    let by_id: BTreeSet<&str> = all.iter().map(|t| t.config_id.as_str()).collect();
    let mut extra: Vec<AgentTab> = Vec::new();
    for id in [
        source.current_config_id,
        source.armed_config_id,
        source.view_config_id,
    ] {
        let Some(tab) = pinned_tab(&all, source.agent_configs, id) else {
            continue;
        };
        if !by_id.contains(tab.config_id.as_str())
            && !all
                .iter()
                .any(|existing| agent_tab_selected(existing, Some(&tab.config_id)))
            && !extra
                .iter()
                .any(|existing| agent_tab_selected(existing, Some(&tab.config_id)))
        {
            extra.push(tab);
        }
    }
    let mut combined = all;
    combined.extend(extra);
    combined
}

/// Result of splitting tabs into visible track slots and overflow ("More").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabSplit {
    pub visible: Vec<AgentTab>,
    pub overflow: Vec<AgentTab>,
}

/// `buildAgentTabs` (V1 ordering).
#[must_use]
pub fn build_agent_tabs(source: &AgentTabSource<'_>, max: usize) -> TabSplit {
    let all: Vec<AgentTab> = source
        .entries
        .iter()
        .map(|entry| tab_from_entry(entry, source.agent_configs))
        .collect();
    let mut visible: Vec<AgentTab> = Vec::new();
    let push = |vis: &mut Vec<AgentTab>, tab: Option<AgentTab>| {
        if let Some(tab) = tab
            && !vis.iter().any(|t| t.config_id == tab.config_id)
        {
            vis.push(tab);
        }
    };
    push(&mut visible, pinned_tab(&all, source.agent_configs, source.current_config_id));
    push(&mut visible, pinned_tab(&all, source.agent_configs, source.armed_config_id));
    for tab in &all {
        if visible.len() >= max {
            break;
        }
        if tab
            .entry
            .as_ref()
            .is_some_and(|e| e.status == AgentStatus::Ready && armable_config_id(e, source.agent_configs).is_some())
        {
            push(&mut visible, Some(tab.clone()));
        }
    }
    if let Some(view_tab) = pinned_tab(&all, source.agent_configs, source.view_config_id)
        && !visible.iter().any(|t| t.config_id == view_tab.config_id)
    {
        if visible.len() >= max {
            for i in (0..visible.len()).rev() {
                let id = visible[i].config_id.as_str();
                if source.current_config_id == Some(id) || source.armed_config_id == Some(id) {
                    continue;
                }
                visible.remove(i);
                break;
            }
        }
        push(&mut visible, Some(view_tab));
    }
    let shown: BTreeSet<String> = visible.iter().map(|t| t.config_id.clone()).collect();
    let overflow = all
        .into_iter()
        .filter(|t| !shown.contains(&t.config_id))
        .collect();
    TabSplit { visible, overflow }
}

/// `isInstalledTab`.
#[must_use]
pub fn is_installed_tab(tab: &AgentTab) -> bool {
    match &tab.entry {
        Some(entry) => entry.status == AgentStatus::Ready,
        None => tab.config.is_some(),
    }
}

/// `agentGroup`.
#[must_use]
pub fn agent_group(
    tab: &AgentTab,
    agent_configs: &[StoredConfig],
    current_config_id: Option<&str>,
) -> AgentGroup {
    if !is_installed_tab(tab) {
        return AgentGroup::Install;
    }
    if let Some(entry) = &tab.entry
        && armable_config_id(entry, agent_configs).is_none()
        && !agent_tab_selected(tab, current_config_id)
    {
        return AgentGroup::Setup;
    }
    AgentGroup::Ready
}

/// `groupAgentTabs`.
#[must_use]
pub fn group_agent_tabs<F>(tabs: &[AgentTab], mut group_of: F) -> Vec<AgentTabGroup>
where
    F: FnMut(&AgentTab) -> AgentGroup,
{
    let grouped: Vec<(AgentGroup, AgentTab)> =
        tabs.iter().map(|t| (group_of(t), t.clone())).collect();
    AGENT_GROUPS
        .into_iter()
        .filter_map(|group| {
            let in_group: Vec<AgentTab> = grouped
                .iter()
                .filter(|(g, _)| *g == group)
                .map(|(_, t)| t.clone())
                .collect();
            (!in_group.is_empty()).then(|| AgentTabGroup {
                group,
                label: group.label().to_owned(),
                tabs: in_group,
            })
        })
        .collect()
}

/// Base letters of the precomposed Latin-1 Supplement and Latin Extended-A letters, from
/// U+00C0: what canonical decomposition leaves once the combining mark is dropped. `\0`
/// marks a letter the table does not fold; [`expansion`] and [`letter_weight`] handle the
/// ones ICU's root collation still treats specially (`Æ`, `ß`, `ı`, `þ`, …).
const LATIN_BASES: &str = concat!(
    "AAAAAA\0CEEEEIIII\0NOOOOO\0\0UUUUY\0\0", // U+00C0..U+00DF
    "aaaaaa\0ceeeeiiii\0nooooo\0\0uuuuy\0y", // U+00E0..U+00FF
    "AaAaAaCcCcCcCcDd\0\0EeEeEeEeEeGgGgGgGgHh\0\0IiIiIiIiI\0\0\0Jj", // U+0100..U+0135
    "Kk\0LlLlLl\0\0\0\0NnNnNn\0\0\0OoOoOo\0\0RrRrRrSsSsSsSsTtTt\0\0", // U+0136..U+0167
    "UuUuUuUuUuUuWwYyYZzZzZz\0", // U+0168..U+017F
);

/// ASCII punctuation and symbols in ICU root collation order (measured with
/// `localeCompare(…, { sensitivity: 'base' })`); all of them sort before digits and letters.
const ICU_PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Letters ICU folds to one or two other base letters at primary strength.
fn expansion(ch: char) -> Option<&'static str> {
    Some(match ch {
        'Æ' | 'æ' => "ae",
        'Œ' | 'œ' => "oe",
        'Ĳ' | 'ĳ' => "ij",
        'ß' => "ss",
        'Ø' | 'ø' => "o",
        'Ð' | 'ð' | 'Đ' | 'đ' => "d",
        'Ħ' | 'ħ' => "h",
        'Ł' | 'ł' | 'Ŀ' | 'ŀ' => "l",
        'ſ' => "s",
        'ŉ' => "n",
        _ => return None,
    })
}

/// Primary weight of an ASCII letter; ICU's own letters (`ı`, `ĸ`, `ŋ`, `ŧ`, `þ`) sort just
/// after the letter they follow.
fn letter_weight(ch: char) -> Option<u32> {
    let after = |base: char| (u32::from(base) - u32::from('a')) * 2 + 0x1001;
    match ch {
        'a'..='z' => Some((u32::from(ch) - u32::from('a')) * 2 + 0x1000),
        'A'..='Z' => letter_weight(ch.to_ascii_lowercase()),
        'ı' => Some(after('i')),
        'ĸ' => Some(after('q')),
        'Ŋ' | 'ŋ' => Some(after('n')),
        'Ŧ' | 'ŧ' => Some(after('t')),
        'Þ' | 'þ' => Some(after('z')),
        _ => None,
    }
}

/// A combining mark: ignorable at primary strength, so `E` + U+0301 weighs as `É` does
/// (canonically equivalent names compare equal, as `localeCompare` holds them).
fn is_combining_mark(ch: char) -> bool {
    matches!(u32::from(ch), 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Appends one character's primary weights.
fn push_weights(ch: char, out: &mut Vec<u32>) {
    if is_combining_mark(ch) {
        return;
    }
    if let Some(expanded) = expansion(ch) {
        out.extend(expanded.chars().filter_map(letter_weight));
        return;
    }
    let code = u32::from(ch);
    let ch = match LATIN_BASES.as_bytes().get(code.wrapping_sub(0xC0) as usize) {
        Some(&b) if (0xC0..=0x17F).contains(&code) && b != 0 => char::from(b),
        _ => ch,
    };
    let weight = if ch.is_whitespace() {
        1
    } else if let Some(idx) = ICU_PUNCT.find(ch) {
        2 + idx as u32
    } else if let Some(d) = ch.to_digit(10).filter(|_| ch.is_ascii_digit()) {
        0x100 + d
    } else if let Some(w) = letter_weight(ch) {
        w
    } else {
        // Anything else sorts after the Latin letters, case-folded, by code point.
        0x10_0000 + u32::from(ch.to_lowercase().next().unwrap_or(ch))
    };
    out.push(weight);
}

/// Sort key matching `localeCompare(undefined, { sensitivity: 'base' })` (ICU root collation
/// at primary strength) for Latin names: case and accents are ignored, `Æ` sorts as `ae`,
/// spaces and punctuation sort before digits, digits before letters. Equal keys mean
/// `localeCompare` returns 0.
pub(crate) fn base_sort_key(text: &str) -> Vec<u32> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        push_weights(ch, &mut out);
    }
    out
}

/// `orderAgentTabs`: ready, then setup, then install, each A to Z.
#[must_use]
pub fn order_agent_tabs<F>(tabs: &[AgentTab], mut group_of: F) -> Vec<AgentTab>
where
    F: FnMut(&AgentTab) -> AgentGroup,
{
    let mut keyed: Vec<(u8, Vec<u32>, usize, AgentTab)> = tabs
        .iter()
        .enumerate()
        .map(|(idx, tab)| (group_of(tab).rank(), base_sort_key(&tab.name), idx, tab.clone()))
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    keyed.into_iter().map(|(_, _, _, tab)| tab).collect()
}

/// `splitAgentTabs`: fill `capacity` slots with ready tabs; last slot is "More"
/// when anything is not ready or overflows.
#[must_use]
pub fn split_agent_tabs<F>(ordered: &[AgentTab], capacity: usize, mut group_of: F) -> TabSplit
where
    F: FnMut(&AgentTab) -> AgentGroup,
{
    let slots = capacity.max(1);
    let first_not_ready = ordered
        .iter()
        .position(|tab| group_of(tab) != AgentGroup::Ready);
    let ready = first_not_ready.unwrap_or(ordered.len());
    if ready == ordered.len() && ordered.len() <= slots {
        return TabSplit {
            visible: ordered.to_vec(),
            overflow: Vec::new(),
        };
    }
    let shown = ready.min(slots - 1);
    TabSplit {
        visible: ordered[..shown].to_vec(),
        overflow: ordered[shown..].to_vec(),
    }
}

/// `stableAgentTabs` (V2).
#[must_use]
pub fn stable_agent_tabs(source: &AgentTabSource<'_>, capacity: usize) -> TabSplit {
    let all = all_agent_tabs(source);
    let group_of = |tab: &AgentTab| agent_group(tab, source.agent_configs, source.current_config_id);
    let ordered = order_agent_tabs(&all, group_of);
    split_agent_tabs(&ordered, capacity, group_of)
}

/// The desktop panel's tab row: how wide it is, and what each tab takes of it.
#[derive(Clone, Copy)]
pub struct TabRoom<'a> {
    pub width: f32,
    pub gap: f32,
    /// The "More agents" button.
    pub more: f32,
    /// A tab with its whole name.
    pub tab: &'a dyn Fn(&AgentTab) -> f32,
}

/// The composer's own agent and the viewed one, then as many other ready agents as fit with
/// their whole names, all in [`order_agent_tabs`]'s order; the rest wait behind "More agents".
#[must_use]
pub fn fit_agent_tabs(source: &AgentTabSource<'_>, room: TabRoom<'_>) -> TabSplit {
    let group_of = |tab: &AgentTab| agent_group(tab, source.agent_configs, source.current_config_id);
    let ordered = order_agent_tabs(&all_agent_tabs(source), group_of);
    let own = |tab: &AgentTab| {
        [source.current_config_id, source.view_config_id].iter().any(|id| id.is_some() && agent_tab_selected(tab, *id))
    };
    let width = |tab: &AgentTab| (room.tab)(tab) + room.gap;
    let all_ready = ordered.iter().all(|tab| group_of(tab) == AgentGroup::Ready);
    if all_ready && ordered.iter().map(width).sum::<f32>() - room.gap <= room.width {
        return TabSplit { visible: ordered, overflow: Vec::new() };
    }
    let mut left = room.width - room.more - ordered.iter().filter(|tab| own(tab)).map(width).sum::<f32>();
    let (visible, overflow) = ordered.into_iter().partition(|tab| {
        let fits = own(tab) || (group_of(tab) == AgentGroup::Ready && width(tab) <= left);
        if fits && !own(tab) {
            left -= width(tab);
        }
        fits
    });
    TabSplit { visible, overflow }
}

/// `tabTrackCapacity`.
#[must_use]
pub fn tab_track_capacity(length: usize, pitch: usize, padding: usize) -> usize {
    if pitch == 0 {
        return 1;
    }
    length.saturating_sub(padding).checked_div(pitch).unwrap_or(0).max(1)
}

/// Rail orientation for `agentTrackCapacity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRail {
    Top,
    Left,
}

/// `agentTrackCapacity`.
#[must_use]
pub fn agent_track_capacity(rail: AgentRail, touch: bool, width: Option<usize>) -> usize {
    match rail {
        AgentRail::Left => tab_track_capacity(
            TRACK_LIST_MAX_HEIGHT,
            if touch { TRACK_RAIL_PITCH_TOUCH } else { TRACK_RAIL_PITCH },
            TRACK_RAIL_PADDING,
        ),
        AgentRail::Top if !touch => {
            tab_track_capacity(TRACK_STRIP_WIDTH, TRACK_STRIP_PITCH, TRACK_STRIP_PADDING)
        }
        AgentRail::Top => match width.filter(|w| *w > 0) {
            Some(w) => {
                tab_track_capacity(w, TRACK_STRIP_PITCH_TOUCH, TRACK_STRIP_PADDING_TOUCH)
            }
            None => TRACK_STRIP_FALLBACK_SLOTS,
        },
    }
}

/// `modelMatches`: case-insensitive match on name, id, and description.
#[must_use]
pub fn model_matches(model: &CatalogModel, query: &str) -> bool {
    let q = crate::js_trim(query).to_lowercase();
    if q.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {}",
        model.name,
        model.value,
        model.description.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    hay.contains(&q)
}

/// `statusBadge` in `use-selector-panel-state.ts`.
#[must_use]
pub fn status_badge(
    entry: Option<&SupportedEntry>,
    installing: bool,
    armable: bool,
) -> Option<&'static str> {
    let entry = entry?;
    match entry.status {
        AgentStatus::Ready if !armable => Some("Not set up"),
        AgentStatus::InstallRequired => {
            Some(if installing { "Installing…" } else { "Install" })
        }
        AgentStatus::NeedsRuntime => Some(if entry.runtime_launcher.as_deref() == Some("uvx") {
            "Needs uv"
        } else {
            "Needs Node"
        }),
        AgentStatus::ManualInstall => Some("Manual install"),
        AgentStatus::Unavailable => Some("Unavailable"),
        AgentStatus::Ready => None,
    }
}
