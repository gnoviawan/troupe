//! What one of a member's apps answers now, read as lists a routine could
//! watch: where each list is, which fields tell its items apart, and which
//! say when an item arrived. Every path suggested here is one that
//! [`events::check_source`] accepts and [`events::read_found`] can read.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::time::Instant;

use serde::Serialize;
use serde_json::Value;

use super::app_checks::clip;
use super::engine::poll::APP_CHECK_FAILED;
use super::events::{self, AppItems, MAX_LISTED, MIN_EVERY_MS};
use super::model::{IssueCode, NamedTemplate, Template};
use super::routine_events::{one_issue, refusal};
use super::scope::Scope;
use super::service::{AutomationService, ServiceError, ServiceResult};
use super::template;
use crate::crew::approvals::redact_title;
use crate::crew::model::MemberId;
use crate::crew::word_parts;

const MAX_LISTS: usize = 5;
/// How many fields down from the result a list may be.
const MAX_LIST_DEPTH: usize = 4;
/// The most fields suggested for `key`, and for `time`.
const MAX_SUGGESTED: usize = 10;
const MAX_PREVIEWED: usize = 5;
const MAX_TITLE_CHARS: usize = 80;
const TITLE_FIELDS: [&str; 5] = ["subject", "title", "name", "summary", "text"];
/// Words in the name of a time that says when an item came, and of one that
/// says something else about it.
const ARRIVED: [&str; 10] = [
    "created",
    "creation",
    "received",
    "arrived",
    "sent",
    "posted",
    "published",
    "date",
    "timestamp",
    "ts",
];
const NOT_ARRIVED: [&str; 16] = [
    "due",
    "deadline",
    "start",
    "starts",
    "end",
    "ends",
    "expire",
    "expires",
    "expiry",
    "expiration",
    "update",
    "updated",
    "modified",
    "edited",
    "changed",
    "scheduled",
];
/// 2000-01-01 to 2100-01-01. Any number reads as a time; one outside these
/// is a size or a count.
const TIMES_MS: std::ops::Range<i64> = 946_684_800_000..4_102_444_800_000;

/// The call to try out, and how to read its answer when that is known.
#[derive(Debug, Clone)]
pub struct SampleRequest {
    pub server_id: String,
    pub tool: String,
    pub arguments: Vec<NamedTemplate>,
    pub items: Option<Template>,
    pub key: Option<Template>,
    pub time: Option<Template>,
}

/// The best list first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppSample {
    pub lists: Vec<SampleList>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SampleList {
    /// `{{result.messages}}`
    pub items: Template,
    pub count: usize,
    /// `{{item.id}}`, the best first. Empty when nothing tells the items
    /// apart, or when there are too many or none.
    pub keys: Vec<Template>,
    /// `{{item.received_at}}`, the likeliest time of arrival first.
    pub times: Vec<Template>,
    pub preview: Vec<PreviewItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreviewItem {
    pub title: String,
    /// Left out when it looks like a secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

impl SampleRequest {
    /// The same as an event routine would ask it, checked by the same rules.
    fn source(&self) -> ServiceResult<AppItems> {
        if self.items.is_none() && (self.key.is_some() || self.time.is_some()) {
            return Err(one_issue(
                IssueCode::InvalidTemplate,
                "key and time need items".to_string(),
            ));
        }
        let or = |template: &Option<Template>, default: &str| {
            template
                .clone()
                .unwrap_or_else(|| Template(default.to_string()))
        };
        let source = AppItems {
            server_id: self.server_id.clone(),
            tool: self.tool.clone(),
            arguments: self.arguments.clone(),
            items: or(&self.items, "{{result}}"),
            key: or(&self.key, "{{item.id}}"),
            time: self.time.clone(),
            every_ms: MIN_EVERY_MS,
            active_hours: None,
        };
        let mut issues = Vec::new();
        events::check_source(&source, &mut issues);
        if issues.is_empty() {
            Ok(source)
        } else {
            Err(ServiceError::HasIssues(issues))
        }
    }
}

impl AutomationService {
    /// Calls the tool once and answers what a routine could watch in its
    /// result. Only a tool that says it only reads is called. Nothing is
    /// saved or marked as seen, and the log has no arguments or results.
    pub async fn app_sample(
        &self,
        member: &MemberId,
        asked: SampleRequest,
    ) -> ServiceResult<AppSample> {
        let source = asked.source()?;
        let _turn = self.app_calls.sample_turn(member).await?;
        self.check_app(member, &source).await?;
        let scope = Scope::member_key(member);
        let started = Instant::now();
        let sampled = self
            .engine()
            .sample_app(&scope, &source)
            .await
            .and_then(|answer| read_sample(&asked, source.clone(), &answer));
        log::info!(
            "[Automation] sampled MCP {} tool {} for {scope}: {} in {} ms",
            source.server_id,
            source.tool,
            match &sampled {
                Ok(lists) => format!(
                    "{} list(s), {} item(s) in the first",
                    lists.len(),
                    lists.first().map_or(0, |list| list.count)
                ),
                Err(reason) => (*reason).to_string(),
            },
            started.elapsed().as_millis()
        );
        sampled.map(|lists| AppSample { lists }).map_err(|reason| {
            let server = self.engine().mcp().server(&scope, &source.server_id);
            let app = server.map_or_else(|| source.server_id.clone(), |server| server.name);
            refusal(reason, &app, &source.tool)
        })
    }
}

/// The one list `asked` names, or every list a routine could watch.
fn read_sample(
    asked: &SampleRequest,
    mut source: AppItems,
    answer: &Value,
) -> Result<Vec<SampleList>, &'static str> {
    if was_cut(answer) {
        return Err(APP_CHECK_FAILED);
    }
    let Some(items) = &asked.items else {
        return Ok(find_lists(answer));
    };
    let found = events::read_list(items, answer)?;
    let found: Vec<&Value> = found.iter().collect();
    let list = describe(items.clone(), &found, asked.key.clone(), asked.time.clone());
    if let Some(key) = list.keys.first() {
        source.key = key.clone();
        events::read_found(&source, answer)?;
    } else if let Some(time) = &asked.time {
        // The rule of `read_found`, which needs a key.
        let untimed = |item: &&Value| events::item_time(time, item).is_none();
        if !found.is_empty() && found.iter().all(untimed) {
            return Err(events::ITEMS_INVALID);
        }
    }
    Ok(vec![list])
}

/// Whether the text of the answer was over the size cap, so it is no longer
/// the JSON it may have been.
fn was_cut(answer: &Value) -> bool {
    answer
        .as_object()
        .is_some_and(|fields| fields.len() == 2 && fields.contains_key("text"))
        && answer["truncated"] == Value::Bool(true)
}

pub(super) fn find_lists(result: &Value) -> Vec<SampleList> {
    let mut lists = Vec::new();
    collect_lists(result, &mut vec!["result"], &mut lists);
    lists.sort_by_cached_key(|(_, items)| {
        let named = items.iter().filter(|item| has_id(item)).count();
        Reverse((named, items.len()))
    });
    lists
        .into_iter()
        .take(MAX_LISTS)
        .map(|(path, items)| describe(path, &items, None, None))
        .collect()
}

/// Every array of objects at or below `value`, an empty one included.
fn collect_lists<'a>(
    value: &'a Value,
    path: &mut Vec<&'a str>,
    lists: &mut Vec<(Template, Vec<&'a Value>)>,
) {
    match value {
        Value::Array(items) if items.iter().all(Value::is_object) => {
            lists.push((hole(path), items.iter().collect()));
        }
        Value::Object(fields) if path.len() <= MAX_LIST_DEPTH => {
            for (name, field) in fields {
                if template::is_segment(name) {
                    path.push(name);
                    collect_lists(field, path, lists);
                    path.pop();
                }
            }
        }
        _ => {}
    }
}

fn hole(path: &[&str]) -> Template {
    Template(format!("{{{{{}}}}}", path.join(".")))
}

/// `key` and `time` are what the person chose; they come before what is
/// suggested here.
fn describe(
    items_path: Template,
    items: &[&Value],
    key: Option<Template>,
    time: Option<Template>,
) -> SampleList {
    let (mut keys, mut times) = if items.len() > MAX_LISTED {
        (Vec::new(), Vec::new())
    } else {
        suggest(items)
    };
    for (chosen, suggested) in [(key, &mut keys), (time, &mut times)] {
        if let Some(chosen) = chosen.filter(|_| !items.is_empty()) {
            suggested.retain(|other| *other != chosen);
            suggested.insert(0, chosen);
        }
    }
    SampleList {
        items: items_path,
        count: items.len(),
        preview: items
            .iter()
            .take(MAX_PREVIEWED)
            .map(|item| preview(item, keys.first(), times.first()))
            .collect(),
        keys,
        times,
    }
}

/// The fields of `items` that can be its key, and those that can be its time.
fn suggest(items: &[&Value]) -> (Vec<Template>, Vec<Template>) {
    let Some(first) = items.first().and_then(|item| item.as_object()) else {
        return (Vec::new(), Vec::new());
    };
    let mut keys: Vec<&str> = first
        .keys()
        .map(String::as_str)
        .filter(|name| template::is_segment(name))
        .collect();
    // Ten digits read as a time, so an id is never offered as one: with it,
    // every new item could look older than the first check.
    let mut times: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|name| !names_id(name))
        .collect();
    times.sort_by_cached_key(|name| time_rank(name));
    if items.len() == 1 {
        // Every field tells one item apart.
        keys.retain(|name| names_id(name));
    }
    keys.sort_by_key(|name| key_rank(name));
    let pick = |names: Vec<&str>, fits: fn(&Template, &[&Value]) -> bool| -> Vec<Template> {
        names
            .into_iter()
            .map(|name| hole(&["item", name]))
            .filter(|field| fits(field, items))
            .take(MAX_SUGGESTED)
            .collect()
    };
    (pick(keys, tells_apart), pick(times, says_when))
}

fn tells_apart(field: &Template, items: &[&Value]) -> bool {
    let mut seen = HashSet::new();
    items
        .iter()
        .all(|item| events::item_key(field, item).is_some_and(|key| seen.insert(key)))
}

fn says_when(field: &Template, items: &[&Value]) -> bool {
    items
        .iter()
        .all(|item| events::item_time(field, item).is_some_and(|at| TIMES_MS.contains(&at)))
}

/// Names that usually hold an identity first.
fn key_rank(name: &str) -> usize {
    let name = name.to_ascii_lowercase();
    if name == "id" {
        return 0;
    }
    ["id", "key", "url"]
        .iter()
        .position(|end| name.ends_with(end))
        .map_or(4, |at| at + 1)
}

fn names_id(name: &str) -> bool {
    key_rank(name) < 4
}

/// Names that say when an item arrived first, those of another time last.
fn time_rank(name: &str) -> usize {
    let words = word_parts(name);
    let has = |some: &[&str]| words.iter().any(|word| some.contains(&word.as_str()));
    if has(&NOT_ARRIVED) {
        2
    } else if has(&ARRIVED) {
        0
    } else {
        1
    }
}

fn has_id(item: &Value) -> bool {
    item.as_object().is_some_and(|fields| {
        fields
            .iter()
            .any(|(name, value)| names_id(name) && (value.is_string() || value.is_number()))
    })
}

fn preview(item: &Value, key: Option<&Template>, time: Option<&Template>) -> PreviewItem {
    let key = key.and_then(|key| events::item_key(key, item));
    let title = TITLE_FIELDS
        .iter()
        .filter_map(|name| item.get(name)?.as_str())
        .find(|text| !text.trim().is_empty())
        .map(|text| redact_title(text, None, None))
        .or_else(|| key.as_deref().map(redact_key))
        .unwrap_or_default();
    PreviewItem {
        title: clip(&title, MAX_TITLE_CHARS),
        at: time.and_then(|time| events::item_time(time, item)),
        key: key.filter(|key| redact_key(key) == *key),
    }
}

/// `redact_title` takes a UUID for a token; as a key it is an id.
fn redact_key(key: &str) -> String {
    let is_uuid = key.len() == 36 && uuid::Uuid::parse_str(key).is_ok();
    if is_uuid {
        key.to_string()
    } else {
        redact_title(key, None, None)
    }
}
