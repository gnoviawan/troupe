//! What the approval ledger says about each member: the kinds of action a
//! person allowed so often that a rule may help ([`RuleOffer`]), and what the
//! member did without asking ([`DoneAlone`]). Both look back 7 days, and the
//! ledger keeps 500 answered requests.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::approvals::{fired_guard, ApprovalRule, GuardContext, RuleMatch};
use super::harmless::known_tool;
use super::requests::{ApprovalRequest, RequestState};
use super::store::now_ms;
use super::tool_name::{names_files, plain_name};
use super::{CrewError, CrewMember, CrewState, CrewStore};
use crate::automation::mcp::McpServerEntry;

/// Yeses in a row before a rule is offered.
pub const YESES: usize = 5;
/// Yeses in a row since the last offer was answered, before the next one.
pub const YESES_AFTER_ANSWER: usize = 10;
/// How far back all of this looks. The ledger keeps some older entries.
const LOOK_BACK_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// "Should I just do it from now on?"
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleOffer {
    pub id: String,
    pub member_id: String,
    /// The tool's plain name: a request's title names one thing, and the rule
    /// covers all.
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp_server: Option<String>,
    /// The rule covers every file, not only those of the yeses. The offer has
    /// to say so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all_files: bool,
    pub yeses: usize,
    pub last_at: u64,
    /// The newest of the allowed requests, which the rule is made from.
    #[serde(skip)]
    newest: ApprovalRequest,
}

/// What a member did without asking because of one rule, or with one tool when
/// no rule is known: its own setting allowed it, or the entry is old.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneAlone {
    pub member_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    pub label: String,
    pub count: usize,
    pub last_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DoneAloneView {
    pub total: usize,
    /// The group with the newest action first.
    pub groups: Vec<DoneAlone>,
}

/// The newest answers to one kind of action, counted back until one is not a
/// plain yes.
struct Row<'a> {
    member: &'a CrewMember,
    newest: &'a ApprovalRequest,
    yeses: usize,
    over: bool,
}

/// The same for the same member, hire and match.
fn offer_id(member: &CrewMember, matcher: &RuleMatch) -> String {
    let key = json!([member.id, member.created_at, matcher]).to_string();
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

/// Allowed once as it was, and nothing about it always asks.
fn is_plain_yes(request: &ApprovalRequest) -> bool {
    request.state == RequestState::Answered
        && request.always_asks.is_none()
        && !request.beyond_offer
        && request.answer.as_ref().is_some_and(|answer| {
            !answer.edited
                && answer.option_id.is_some()
                && answer.option_id == request.option("allow_once")
        })
}

/// Whether a rule made from `request` would help `member`: none is there, on
/// or off, and nothing would ask anyway. The name is looked at again, because
/// entries of older hosts do not say that they are beyond an offer.
fn may_be_offered(
    crew: &CrewState,
    member: &CrewMember,
    request: &ApprovalRequest,
    registry: &[McpServerEntry],
) -> bool {
    let nothing_said = GuardContext::from_raw(Some(&json!({})));
    let tool_name = request.tool_name.as_deref().unwrap_or_default();
    let is_known = known_tool(request.kind.as_deref(), tool_name, &BTreeSet::new()).is_some();
    let has_rule = crew
        .rules
        .iter()
        .any(|rule| rule.member_id == member.id && rule.matcher.covers(request));
    !has_rule && is_known && fired_guard(member, request, &nothing_said, registry).is_none()
}

/// Whether a rule made from `request` covers every file.
fn covers_all_files(request: &ApprovalRequest) -> bool {
    let kind = request.kind.as_deref();
    let of_agent = request.mcp_server.is_none();
    (of_agent && matches!(kind, Some("read" | "edit" | "move" | "search")))
        || request.tool_name.as_deref().is_some_and(names_files)
}

/// The offers in `requests` since `since`, oldest first there, newest first
/// here. `answered` holds the time of the newest yes of each offer that was
/// answered.
fn offers_in(
    crew: &CrewState,
    since: u64,
    requests: &[ApprovalRequest],
    answered: &BTreeMap<String, u64>,
    registry: &[McpServerEntry],
) -> Vec<RuleOffer> {
    let mut rows: HashMap<String, Row<'_>> = HashMap::new();
    for request in requests.iter().rev() {
        // One that nobody was asked, or that still waits, says nothing.
        let asked = matches!(
            request.state,
            RequestState::Answered | RequestState::Expired
        );
        let member = request.member_id.as_deref().and_then(|id| crew.member(id));
        let counted = asked && request.resolved_at() >= since;
        let Some(member) = member.filter(|m| counted && request.created_at >= m.created_at) else {
            continue;
        };
        let id = offer_id(member, &RuleMatch::of(request));
        let counts = is_plain_yes(request)
            && answered
                .get(&id)
                .is_none_or(|at| request.resolved_at() > *at);
        let row = rows.entry(id).or_insert(Row {
            member,
            newest: request,
            yeses: 0,
            over: false,
        });
        row.over |= !counts;
        row.yeses += usize::from(!row.over);
    }
    let mut offers: Vec<RuleOffer> = rows
        .into_iter()
        .filter(|(id, row)| {
            let needed = if answered.contains_key(id) {
                YESES_AFTER_ANSWER
            } else {
                YESES
            };
            row.yeses >= needed && may_be_offered(crew, row.member, row.newest, registry)
        })
        .map(|(id, row)| RuleOffer {
            id,
            member_id: row.member.id.clone(),
            label: tool_label(row.newest),
            tool_name: row.newest.tool_name.clone(),
            mcp_server: row.newest.mcp_server.clone(),
            all_files: covers_all_files(row.newest),
            yeses: row.yeses,
            last_at: row.newest.resolved_at(),
            newest: row.newest.clone(),
        })
        .collect();
    offers.sort_by(|a, b| b.last_at.cmp(&a.last_at).then_with(|| a.id.cmp(&b.id)));
    offers
}

fn tool_label(request: &ApprovalRequest) -> String {
    let name = request.tool_name.as_deref().map(plain_name);
    name.filter(|name| !name.is_empty())
        .or_else(|| request.mcp_server.clone())
        .unwrap_or_else(|| "Something else".to_string())
}

/// The MCP servers the host knows. Without an automation service it knows
/// none, and then no app's tool is offered.
fn known_apps() -> Vec<McpServerEntry> {
    let service = crate::automation::service::installed();
    let registry = service.map(|service| service.engine().mcp().servers(""));
    registry.unwrap_or_default()
}

/// The rules to offer now, for everyone on the crew or for `only`.
#[must_use]
pub fn rule_offers(crew: &CrewStore, only: Option<&str>) -> Vec<RuleOffer> {
    crew.rule_offers(only, &known_apps())
}

/// Makes the rule of the offer `id`. `None` when it is no longer open.
pub fn accept_offer(
    crew: &CrewStore,
    id: &str,
    device: Option<String>,
) -> Result<Option<ApprovalRule>, CrewError> {
    crew.accept_offer(id, &known_apps(), device)
}

impl CrewStore {
    /// The rules to offer now, for everyone on the crew or for `only`.
    pub(crate) fn rule_offers(
        &self,
        only: Option<&str>,
        registry: &[McpServerEntry],
    ) -> Vec<RuleOffer> {
        let crew = self.state();
        let since = now_ms().saturating_sub(LOOK_BACK_MS);
        let mut offers = self
            .requests
            .read(|requests, answered| offers_in(&crew, since, requests, answered, registry));
        offers.retain(|offer| only.is_none_or(|only| offer.member_id == only));
        offers
    }

    /// Makes the rule of the offer `id`. `None` when it is not open any more:
    /// the ledger or the rules changed since the person saw it.
    pub(crate) fn accept_offer(
        &self,
        id: &str,
        registry: &[McpServerEntry],
        device: Option<String>,
    ) -> Result<Option<ApprovalRule>, CrewError> {
        // No rule changes between the look and the save.
        let _writer = self.writer.lock();
        let offers = self.rule_offers(None, registry);
        let Some(offer) = offers.into_iter().find(|offer| offer.id == id) else {
            return Ok(None);
        };
        self.save_rule(&offer.newest, &offer.label, device, true)
            .map(Some)
    }

    /// The member goes on asking; see [`YESES_AFTER_ANSWER`].
    pub fn keep_asking(&self, offer: &RuleOffer) -> Result<(), CrewError> {
        let answered = BTreeMap::from([(offer.id.clone(), offer.last_at)]);
        self.requests.answer_offers(answered)
    }

    /// A person deleted `rule`: what it covered so far does not offer it
    /// again.
    pub(super) fn hold_offers(&self, rule: &ApprovalRule) {
        let crew = self.state();
        let Some(member) = crew.member(&rule.member_id) else {
            return;
        };
        let mut held = BTreeMap::new();
        self.requests.read(|requests, _| {
            for request in requests.iter().filter(|request| {
                request.member_id.as_deref() == Some(&member.id) && rule.matcher.covers(request)
            }) {
                let id = offer_id(member, &RuleMatch::of(request));
                let newest = held.entry(id).or_insert(0);
                *newest = request.resolved_at().max(*newest);
            }
        });
        if !held.is_empty() && self.requests.answer_offers(held).is_err() {
            log::warn!("[crew-approvals] the offers of a deleted rule could not be held back");
        }
    }

    /// What the members on the crew, or `only`, did without asking since
    /// `since` (epoch ms), at most 7 days back.
    #[must_use]
    pub fn done_alone(&self, only: Option<&str>, since: u64) -> DoneAloneView {
        let crew = self.state();
        let since = since.max(now_ms().saturating_sub(LOOK_BACK_MS));
        let mut groups: Vec<DoneAlone> = Vec::new();
        self.requests.read(|requests, _| {
            let mut places: HashMap<(&str, Option<&str>, String), usize> = HashMap::new();
            let alone = requests.iter().rev().filter(|request| {
                request.state == RequestState::AutoAllowed && request.resolved_at() >= since
            });
            for request in alone {
                let member = request.member_id.as_deref().and_then(|id| crew.member(id));
                let Some(member) = member.filter(|member| {
                    request.created_at >= member.created_at
                        && only.is_none_or(|only| member.id == only)
                }) else {
                    continue;
                };
                let rule_id = request.rule_id.as_deref();
                let rule = crew
                    .rules
                    .iter()
                    .find(|rule| Some(rule.id.as_str()) == rule_id);
                let label = rule.map_or_else(|| tool_label(request), |rule| rule.label.clone());
                let tool = match rule_id {
                    Some(_) => String::new(),
                    None => request.tool_name.clone().unwrap_or_default(),
                };
                let place = *places
                    .entry((member.id.as_str(), rule_id, tool))
                    .or_insert_with(|| {
                        groups.push(DoneAlone {
                            member_id: member.id.clone(),
                            rule_id: rule_id.map(str::to_string),
                            label,
                            count: 0,
                            last_at: request.resolved_at(),
                        });
                        groups.len() - 1
                    });
                groups[place].count += 1;
            }
        });
        DoneAloneView {
            total: groups.iter().map(|group| group.count).sum(),
            groups,
        }
    }
}

#[cfg(test)]
#[path = "offers_tests.rs"]
mod tests;
