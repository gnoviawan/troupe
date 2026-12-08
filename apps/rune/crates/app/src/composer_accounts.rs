//! The composer's account chips at work (`ClaudeAccountChip`, `CodexAccountChip`,
//! `AntigravityAccountChip` and `stores/*-account-switch.ts`): the chip a Claude, Codex or
//! Antigravity chat or launcher shows, a pick that sets the chat's own Account
//! (`set_chat_*_account`) or the Project's (`set_project_*_account`), and the restart that moves
//! a chat onto the Account it resolves to now (`restart*Session`): once its turn ended, its
//! session closes (and its agent stops when no other chat runs on it), and it reopens and
//! resumes on a fresh agent the host starts with the new Account.
//!
//! Only Account names and ids reach this module; nothing here reads or logs a token.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::types::SessionStatus;
use model::settings::account_chip::{self as chip, ChatSwitch, ToastLevel};
use model::settings::accounts::{Provider, Readiness, UsageTone};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::account_chip::{AccountAct, AccountChipView, AccountRow, ChipDot, ChipReading};
use ui::composer::view::Place;
use ui::overlay::ToastKind;

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

/// How long a closed chat may take to come back on its new agent.
const REOPEN_TIMEOUT_S: f64 = 60.0;
/// How long a session close may take before the restart gives up.
const CLOSE_TIMEOUT_S: f64 = 20.0;

/// The chips' state: the open menu, the picks in flight, the restarts.
#[derive(Default)]
pub struct AccountChipsUi {
    /// The chip whose menu is open: (composer, provider id).
    pub open: Option<(Host, &'static str)>,
    /// Chips with a pick in flight (the spinner), by (composer, provider id). A chip stays
    /// disabled until the idle restarts its pick started have finished (React awaits them).
    pub switching: BTreeSet<(Host, &'static str)>,
    /// Restarts by session.
    pub(crate) restarts: BTreeMap<String, Restart>,
    /// Providers whose account list a chip asked for.
    asked: BTreeSet<&'static str>,
}

/// One chat's move onto the Account it resolves to now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Restart {
    pub phase: Phase,
    /// The toast at the end: the Account picked (`None`: the project account). Unset when
    /// the toast was shown already (a busy chat's "moves when its reply ends").
    pub announce: Option<Option<String>>,
    /// The chips held disabled until this restart finishes (a chat and its launcher can
    /// both hold one restart when their replies land in one pump).
    pub holds: Vec<(Host, &'static str)>,
    /// Another restart was asked for after this one closed the session, so the chat may
    /// have reopened on an Account the host no longer records: restart it once more.
    pub again: bool,
    /// The chat's own Account was checked once this restart ended (a restart for the
    /// Project may land before its own Account shows in a list).
    pub own_checked: bool,
    /// A switch off an Account at its limit: the prompt the chat continues with once it runs
    /// again, and its held turn is stopped first (`{ notice, cancelTurn: true }`).
    pub notice: Option<String>,
    /// The turn's cancel went out.
    pub cancel_sent: bool,
}

impl Restart {
    fn new(phase: Phase, announce: Option<Option<String>>) -> Self {
        Self {
            phase,
            announce,
            holds: Vec::new(),
            again: false,
            own_checked: false,
            notice: None,
            cancel_sent: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Phase {
    /// The chat was opening from its history when a Project's Account changed; it
    /// restarts once open if it belongs to one of these (Project, config) pairs and does
    /// not run that Project's current launch.
    AfterReopen(Vec<(String, String)>),
    /// The account list first showed the chat runs its own Account after its agent may
    /// have started on the Project's (React awaits that read before an open): it restarts
    /// once open unless its agent is keyed to it.
    OwnAfterOpen(String),
    /// The chat's turn, queue or pending request still runs.
    WaitIdle,
    /// The restart gave up waiting on the close, which still runs: the chat reopens when
    /// it lands (React awaits the close without a limit), with no toast.
    LateClose,
    /// The session close (and the agent stop) went out at this time.
    Closing(f64),
    /// The reopen went out at this time.
    Reopening(f64),
}

/// An account pick on the wire.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChipCall {
    Chat {
        provider: Provider,
        host: Host,
        session: String,
        account: Option<String>,
        runs_on: String,
        project_account: String,
        target: Option<String>,
        /// The limit dock's switch: the prompt the chat continues with.
        notice: Option<String>,
    },
    Project {
        provider: Provider,
        host: Host,
        project: String,
        target: Option<String>,
    },
}

fn provider_of(id: &str) -> Option<Provider> {
    Provider::ALL.into_iter().find(|p| p.id() == id)
}

fn set_chat(p: Provider) -> WsRequestType {
    match p {
        Provider::Claude => WsRequestType::SetChatClaudeAccount,
        Provider::Codex => WsRequestType::SetChatCodexAccount,
        Provider::Antigravity => WsRequestType::SetChatAntigravityAccount,
    }
}

fn set_project(p: Provider) -> WsRequestType {
    match p {
        Provider::Claude => WsRequestType::SetProjectClaudeAccount,
        Provider::Codex => WsRequestType::SetProjectCodexAccount,
        Provider::Antigravity => WsRequestType::SetProjectAntigravityAccount,
    }
}

fn name_of(snapshot: &Value, id: &str) -> Option<String> {
    chip::find_account(snapshot, id)
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn toast_kind(level: ToastLevel) -> ToastKind {
    match level {
        ToastLevel::Success => ToastKind::Success,
        ToastLevel::Info => ToastKind::Info,
        ToastLevel::Error => ToastKind::Error,
    }
}

/// A chat whose session still runs or failed (`isOpen`).
fn is_open(status: SessionStatus) -> bool {
    matches!(status, SessionStatus::Active | SessionStatus::Error)
}

impl State {
    /// The managed provider a composer's chip is for, with its Project and, for a chat, the
    /// chat. The phone keeps the Claude account in its model sheet.
    fn chip_scope(&self, host: &Host, place: Place) -> Option<(Provider, String, Option<String>)> {
        let (config, session) = match host {
            Host::Chat(id) => (self.chat_config_id(id)?, Some(id.clone())),
            Host::Launcher(_) => (self.shown_agent_id(host)?, None),
        };
        let provider = chip::provider_for_config(&config)?;
        if place == Place::Phone && provider == Provider::Claude {
            return None;
        }
        let project = self.project_of(host).filter(|p| !p.is_empty())?;
        Some((provider, project, session))
    }

    /// The account chips a composer draws; none until the provider's list is read.
    pub(crate) fn account_chip_views(&self, host: &Host, place: Place) -> Vec<AccountChipView> {
        let Some((provider, project, session)) = self.chip_scope(host, place) else {
            return Vec::new();
        };
        let group = self.account_group(provider);
        let Some(snapshot) = group.snapshot.as_ref() else {
            return Vec::new();
        };
        let Some(current_id) = chip::account_for(snapshot, &project, session.as_deref()) else {
            return Vec::new();
        };
        let Some(current) = chip::find_account(snapshot, &current_id) else {
            return Vec::new();
        };
        let now_ms = self.now * 1000.0;
        let usage_of = |id: &str| group.usage.get(id);
        let live = session
            .as_ref()
            .and_then(|s| self.chat.acp.session_usage.get(s))
            .and_then(|u| u.rate_limit.as_ref())
            .filter(|v| v.is_object());
        let live = if provider == Provider::Claude {
            live
        } else {
            None
        };
        let (readings, signed_out) =
            chip::chip_readings(provider, current, usage_of(&current_id), live, now_ms);
        let own = session
            .as_deref()
            .and_then(|s| chip::own_chat_account(snapshot, s));
        let chat_only = own.is_some();
        let name = current
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&current_id)
            .to_owned();
        let dot = if signed_out {
            ChipDot::SignedOut
        } else {
            match chip::chip_tone(&readings) {
                UsageTone::Normal => ChipDot::Ok,
                UsageTone::Warning => ChipDot::Warning,
                UsageTone::Critical => ChipDot::Critical,
            }
        };
        let aria = chip::chip_aria(provider, chat_only, &name, &readings);
        // The follow row: a chat follows its Project's Account, a Project the Default.
        let (follow_label, follow_id, chosen) = match &session {
            Some(_) => (
                "Follow project",
                chip::account_for(snapshot, &project, None),
                own.clone(),
            ),
            None => (
                "Follow default",
                snapshot
                    .get("defaultAccountId")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                chip::project_choice(snapshot, &project),
            ),
        };
        let mut rows = Vec::new();
        if let Some(follow) = follow_id
            .as_deref()
            .and_then(|id| chip::find_account(snapshot, id))
        {
            let fid = follow.get("id").and_then(Value::as_str).unwrap_or_default();
            let readiness = Readiness::of(follow, usage_of(fid));
            let state = if readiness == Readiness::Ready {
                String::new()
            } else {
                format!(" · {}", readiness.reason().to_lowercase())
            };
            let fname = follow.get("name").and_then(Value::as_str).unwrap_or(fid);
            rows.push(AccountRow {
                id: None,
                title: follow_label.to_owned(),
                detail: format!("Uses {fname}{state}"),
                checked: chosen.is_none(),
                disabled: readiness != Readiness::Ready,
            });
        }
        for account in snapshot
            .get("accounts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = account.get("id").and_then(Value::as_str) else {
                continue;
            };
            rows.push(AccountRow {
                id: Some(id.to_owned()),
                title: account
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned(),
                detail: chip::row_detail(provider, account, usage_of(id), now_ms),
                checked: chosen.as_deref() == Some(id),
                disabled: Readiness::of(account, usage_of(id)) != Readiness::Ready,
            });
        }
        let ui = &self.composer.account_chips;
        vec![AccountChipView {
            provider: provider.id(),
            name,
            chat_only,
            readings: readings
                .into_iter()
                .map(|r| ChipReading {
                    short: r.short,
                    percent: r.percent,
                    tone: r.tone,
                })
                .collect(),
            dot,
            aria,
            switching: ui.switching.contains(&(host.clone(), provider.id())),
            open: ui
                .open
                .as_ref()
                .is_some_and(|(h, p)| h == host && *p == provider.id()),
            heading: if session.is_some() {
                "Account for this chat"
            } else {
                "Account for this project"
            }
            .to_owned(),
            rows,
            phone: place == Place::Phone,
        }]
    }

    /// A press on a chip or in its menu.
    pub(crate) fn account_chip_act(
        &mut self,
        host: &Host,
        provider_id: &'static str,
        act: AccountAct,
    ) {
        let Some(provider) = provider_of(provider_id) else {
            return;
        };
        match act {
            AccountAct::Open(open) => {
                self.composer.account_chips.open = open.then(|| (host.clone(), provider_id));
                if open {
                    // The menu reads the list and the usage again (`onOpenChange`).
                    self.accounts_reload(provider);
                    self.accounts_usage(provider, false);
                }
            }
            AccountAct::Manage => {
                self.composer.account_chips.open = None;
                self.open_settings(Some(crate::settings_accounts::PAGE));
            }
            AccountAct::Choose(account) => {
                self.composer.account_chips.open = None;
                self.account_chip_choose(host, provider, account);
            }
        }
    }

    fn account_chip_choose(&mut self, host: &Host, provider: Provider, account: Option<String>) {
        let Some((_, project, session)) = self.chip_scope(host, Place::Chat) else {
            return;
        };
        let Some(snapshot) = self.account_group(provider).snapshot.clone() else {
            return;
        };
        let key = (host.clone(), provider.id());
        if self.composer.account_chips.switching.contains(&key) {
            return;
        }
        match session {
            Some(session) => {
                let own = chip::own_chat_account(&snapshot, &session);
                let Some(runs_on) = chip::account_for(&snapshot, &project, Some(&session)) else {
                    return;
                };
                if account == own {
                    if provider == Provider::Claude {
                        let words = match &own {
                            Some(id) => format!(
                                "This chat already uses {}",
                                name_of(&snapshot, id).unwrap_or_else(|| id.clone())
                            ),
                            None => "This chat already follows the project".to_owned(),
                        };
                        self.toasts.push(self.now, ToastKind::Info, words, None);
                    }
                    return;
                }
                let project_account =
                    chip::account_for(&snapshot, &project, None).unwrap_or_default();
                let target = account
                    .as_deref()
                    .map(|id| name_of(&snapshot, id).unwrap_or_else(|| id.to_owned()));
                log::info!(
                    "[composer.accounts] a chat picks its {} account",
                    provider.id()
                );
                self.composer.account_chips.switching.insert(key);
                self.call(
                    set_chat(provider),
                    json!({ "projectId": project, "sessionId": session, "accountId": account, "expectedAccountId": runs_on }),
                    Pending::AccountChip(Box::new(ChipCall::Chat {
                        provider,
                        host: host.clone(),
                        session,
                        account,
                        runs_on,
                        project_account,
                        target,
                        notice: None,
                    })),
                );
            }
            None => {
                let chosen = chip::project_choice(&snapshot, &project);
                if account == chosen {
                    if provider == Provider::Claude {
                        let words = match &chosen {
                            Some(id) => format!(
                                "This project already uses {}",
                                name_of(&snapshot, id).unwrap_or_else(|| id.clone())
                            ),
                            None => "This project already follows the default account".to_owned(),
                        };
                        self.toasts.push(self.now, ToastKind::Info, words, None);
                    }
                    return;
                }
                let next = account.clone().or_else(|| {
                    snapshot
                        .get("defaultAccountId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
                let target = next.as_deref().and_then(|id| name_of(&snapshot, id));
                log::info!(
                    "[composer.accounts] a project picks its {} account",
                    provider.id()
                );
                // Agents already spawned for the Project stop taking new chats first.
                self.acp_step(Event::RenewAgentCredentials(
                    chip::config_for(provider).to_owned(),
                    project.clone(),
                ));
                self.composer.account_chips.switching.insert(key);
                self.call(
                    set_project(provider),
                    json!({ "projectId": project, "accountId": account }),
                    Pending::AccountChip(Box::new(ChipCall::Project {
                        provider,
                        host: host.clone(),
                        project,
                        target,
                    })),
                );
            }
        }
    }

    /// The host answered a pick.
    pub(crate) fn account_chip_answered(
        &mut self,
        call: ChipCall,
        result: Result<Option<Value>, WsError>,
    ) {
        let applied = |r: &Option<Value>| {
            r.as_ref()
                .and_then(|v| v.get("applied"))
                .and_then(Value::as_bool)
                != Some(false)
        };
        match call {
            ChipCall::Chat {
                provider,
                host,
                session,
                account,
                runs_on,
                project_account,
                target,
                notice,
            } => {
                let key = (host, provider.id());
                let limit = notice.is_some();
                match result {
                    Err(e) => {
                        log::warn!("[composer.accounts] a chat account pick failed: {}", e.code);
                        if limit {
                            self.limit_switch_done(&session);
                            self.limit_switch_settled(&session, false);
                            self.toast_error("Could not switch", &e.message);
                        } else {
                            self.toast_error("Could not switch the account", &e.message);
                        }
                    }
                    Ok(reply) if !applied(&reply) => {
                        log::info!(
                            "[composer.accounts] a chat's account changed elsewhere first; not restarting it"
                        );
                        self.limit_switch_done(&session);
                        if limit {
                            self.limit_switch_settled(&session, false);
                        }
                        self.account_toast(ChatSwitch::Lost, target.as_deref());
                    }
                    Ok(_) => {
                        self.account_group_mut(provider)
                            .ack_chat(&session, account.clone());
                        self.note_own_account(&session, account.is_some());
                        if account.as_deref().unwrap_or(&project_account) == runs_on {
                            self.limit_switch_done(&session);
                            if limit {
                                self.limit_switch_settled(&session, false);
                            }
                            self.account_toast(ChatSwitch::Kept, target.as_deref());
                        } else if let Some(notice) = notice {
                            // A held turn is stopped and the chat continues with the notice now.
                            self.restart_chat(&session, Some(target));
                            if let Some(r) = self.composer.account_chips.restarts.get_mut(&session)
                            {
                                r.notice = Some(notice);
                            }
                        } else {
                            // A warning's switch shows no progress; the chip's spinner and the
                            // restart toast tell the rest.
                            self.limit_switch_done(&session);
                            let idle = !self.chat.acp.switch_gate(&session).blocked;
                            if !idle {
                                self.account_toast(ChatSwitch::Pending, target.as_deref());
                            }
                            self.restart_chat(&session, idle.then_some(target));
                            if idle {
                                self.hold_chip(&session, key.clone());
                            }
                        }
                    }
                }
                self.release_chip(&key);
                self.accounts_reload(provider);
            }
            ChipCall::Project {
                provider,
                host,
                project,
                target,
            } => {
                let key = (host, provider.id());
                match result {
                    Err(e) => {
                        log::warn!(
                            "[composer.accounts] a project account pick failed: {}",
                            e.code
                        );
                        self.toast_error("Could not switch the account", &e.message);
                    }
                    Ok(reply) => {
                        if applied(&reply) {
                            for session in self.apply_project_account(provider, &project) {
                                self.hold_chip(&session, key.clone());
                            }
                        }
                        let words = target.map_or_else(
                            || "Account changed".to_owned(),
                            |n| format!("This project now uses {n}"),
                        );
                        self.toasts.push(self.now, ToastKind::Success, words, None);
                    }
                }
                self.release_chip(&key);
                self.accounts_reload(provider);
            }
        }
    }

    /// Keeps the chip disabled until the chat's restart finishes.
    fn hold_chip(&mut self, session: &str, key: (Host, &'static str)) {
        if let Some(r) = self.composer.account_chips.restarts.get_mut(session) {
            if !r.holds.contains(&key) {
                r.holds.push(key);
            }
        }
    }

    /// Clears the chip's spinner unless a restart still holds it.
    fn release_chip(&mut self, key: &(Host, &'static str)) {
        let ui = &mut self.composer.account_chips;
        if !ui.restarts.values().any(|r| r.holds.contains(key)) {
            ui.switching.remove(key);
        }
    }

    fn account_toast(&mut self, outcome: ChatSwitch, target: Option<&str>) {
        if let Some((level, title, detail)) = chip::chat_switch_toast(outcome, target) {
            self.toasts
                .push(self.now, toast_kind(level), title, detail.as_deref());
        }
    }

    /// Keys the chat's next agent to it (`reuseScopeFor`) while it runs an Account of its own.
    fn note_own_account(&mut self, session: &str, own: bool) {
        let mut chats = self.chat.acp.book.own_account_chats.clone();
        if own {
            chats.insert(session.to_owned());
        } else {
            chats.remove(session);
        }
        self.acp_step(Event::SetOwnAccountChats(chats.into_iter().collect()));
    }

    /// Every provider's chats with their own Account, after a list read.
    pub(crate) fn sync_own_account_chats(&mut self) {
        let mut chats = BTreeSet::new();
        let mut configs = BTreeMap::new();
        for p in Provider::ALL {
            let Some(snapshot) = self.account_group(p).snapshot.as_ref() else {
                continue;
            };
            for id in snapshot
                .get("chatAccounts")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(k, _)| k)
            {
                if chip::own_chat_account(snapshot, id).is_some() {
                    chats.insert(id.clone());
                    configs.insert(id.clone(), chip::config_for(p));
                }
            }
        }
        if chats == self.chat.acp.book.own_account_chats {
            return;
        }
        let added: Vec<String> = chats
            .difference(&self.chat.acp.book.own_account_chats)
            .cloned()
            .collect();
        self.acp_step(Event::SetOwnAccountChats(chats.into_iter().collect()));
        for id in added {
            let acp = &self.chat.acp;
            let live = acp.book.open_chat_tabs.contains(&id) || acp.history_opening(&id);
            let restarts = &mut self.composer.account_chips.restarts;
            if live && !restarts.contains_key(&id) {
                let phase = Phase::OwnAfterOpen(configs[&id].to_owned());
                restarts.insert(id, Restart::new(phase, None));
            }
        }
    }

    /// `applyProjectClaudeAccount` (and its twins): every open chat of the Project that follows
    /// it restarts on the new Account; an unopened chat's agent stops; the Project's prepared
    /// sessions are prepared again; a chat still reopening from its history restarts once it
    /// has opened unless it came back on the new Account (`restartAfterReopen`). Returns the
    /// idle open chats that restart now, which the chip waits for.
    pub(crate) fn apply_project_account(
        &mut self,
        provider: Provider,
        project: &str,
    ) -> Vec<String> {
        let config = chip::config_for(provider);
        let own = self.chat.acp.book.own_account_chats.clone();
        let open_tabs = self.chat.acp.book.open_chat_tabs.clone();
        let chats: Vec<(String, String)> = self
            .chat
            .acp
            .sessions
            .values()
            .filter(|s| {
                s.rest.get("projectId").and_then(Value::as_str) == Some(project)
                    && is_open(s.status)
            })
            .filter(|s| self.chat_config_id(&s.id).as_deref() == Some(config))
            .map(|s| (s.id.clone(), s.agent_id.clone()))
            .collect();
        let kept_agents: BTreeSet<String> = chats
            .iter()
            .filter(|(id, _)| open_tabs.contains(id) || own.contains(id))
            .map(|(_, a)| a.clone())
            .collect();
        // Agents an unopened chat still runs a turn on: every unopened chat on one stops it
        // only once all of them are idle.
        let busy_agents: BTreeSet<String> = chats
            .iter()
            .filter(|(id, _)| {
                !own.contains(id)
                    && !open_tabs.contains(id)
                    && self.chat.acp.switch_gate(id).blocked
            })
            .map(|(_, a)| a.clone())
            .collect();
        let mut stopped = BTreeSet::new();
        let mut restarted = 0;
        let mut idle_now = Vec::new();
        for (id, agent) in &chats {
            if own.contains(id) {
                continue;
            }
            if open_tabs.contains(id) {
                if !self.chat.acp.switch_gate(id).blocked {
                    idle_now.push(id.clone());
                }
                self.restart_chat(id, None);
                restarted += 1;
            } else if !kept_agents.contains(agent) {
                if busy_agents.contains(agent) {
                    // Its agent stops after the running turns of every chat on it.
                    self.restart_chat(id, None);
                } else if stopped.insert(agent.clone()) {
                    self.acp_step(Event::KillAgent(agent.clone()));
                }
            }
        }
        // Prepared sessions of the Project on the old Account are prepared again.
        let prepared: Vec<(String, String)> = self
            .chat
            .acp
            .prepared_sessions
            .iter()
            .filter(|(key, session)| {
                let mut parts = key.split('\0');
                parts.next() == Some(config)
                    && parts.next().is_some_and(|cwd| !cwd.is_empty())
                    // A warm session prepared for an MCP set stays (React skips an `mcpKey`).
                    && parts.next().is_none_or(str::is_empty)
                    && self
                        .chat
                        .acp
                        .sessions
                        .get(*session)
                        .and_then(|s| s.rest.get("projectId"))
                        .and_then(Value::as_str)
                        == Some(project)
            })
            .map(|(key, _)| {
                (
                    key.clone(),
                    key.split('\0').nth(1).unwrap_or_default().to_owned(),
                )
            })
            .collect();
        // Chats still reopening from their history may land on an agent of the old Account.
        let reopening: Vec<String> = self
            .chat
            .acp
            .history_opening_ids()
            .filter(|id| !own.contains(*id) && !chats.iter().any(|(c, _)| c == *id))
            .map(str::to_owned)
            .collect();
        log::info!(
            "[composer.accounts] project account changed: restarting {restarted} open chats and {} reopening ones, stopping {} agents, preparing {} warm sessions again",
            reopening.len(),
            stopped.len(),
            prepared.len()
        );
        for id in reopening {
            self.restart_chat_after_reopen(&id, project, config);
        }
        for (key, cwd) in prepared {
            self.acp_step(Event::CancelPreparedChat(key));
            if !cwd.is_empty() {
                let request = model::acp::PrepareRequest(
                    config.to_owned(),
                    cwd,
                    None,
                    Some(project.to_owned()),
                    Some(model::acp::PrepareOptions { silent: true }),
                );
                self.acp_step(Event::PrepareChat(request));
            }
        }
        idle_now
    }

    /// `restartAfterReopen`: once the chat has opened from its history, it restarts unless it
    /// left the Project or already runs the Project's current launch.
    fn restart_chat_after_reopen(&mut self, session: &str, project: &str, config: &str) {
        let target = (project.to_owned(), config.to_owned());
        let restarts = &mut self.composer.account_chips.restarts;
        match restarts.get_mut(session) {
            Some(Restart {
                phase: Phase::AfterReopen(targets),
                ..
            }) => {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
            Some(_) => {}
            None => {
                let phase = Phase::AfterReopen(vec![target]);
                restarts.insert(session.to_owned(), Restart::new(phase, None));
            }
        }
    }

    /// `restartClaudeSession` (and its twins), run by [`Self::account_chips_tick`]. A second
    /// restart of the same chat does not stack: before the session closes the one queued
    /// already reopens on the Account the host records then; after, it runs once more.
    pub(crate) fn restart_chat(&mut self, session: &str, announce: Option<Option<String>>) {
        let restarts = &mut self.composer.account_chips.restarts;
        match restarts.get_mut(session) {
            Some(r) => {
                match r.phase {
                    Phase::WaitIdle => {}
                    Phase::AfterReopen(_) | Phase::OwnAfterOpen(_) => r.phase = Phase::WaitIdle,
                    Phase::Closing(_) | Phase::Reopening(_) | Phase::LateClose => r.again = true,
                }
                if announce.is_some() {
                    r.announce = announce;
                }
            }
            None => {
                restarts.insert(session.to_owned(), Restart::new(Phase::WaitIdle, announce));
            }
        }
    }

    /// Loads the account lists a chip needs and moves each restart on. Returns when to wake.
    pub(crate) fn account_chips_tick(&mut self, now: f64) -> Option<f64> {
        // The composers on screen: every open chat tab, the current project's launcher, and
        // any composer with a draft.
        let mut hosts: Vec<Host> = self
            .chat
            .acp
            .book
            .open_chat_tabs
            .iter()
            .map(|id| Host::Chat(id.clone()))
            .collect();
        hosts.extend(
            self.workspace
                .project()
                .map(|p| Host::Launcher(p.to_owned())),
        );
        hosts.extend(self.composer.drafts.keys().cloned());
        for host in hosts {
            if let Some((provider, _, _)) = self.chip_scope(&host, Place::Chat)
                && self.composer.account_chips.asked.insert(provider.id())
                && self.account_group(provider).snapshot.is_none()
            {
                self.accounts_reload(provider);
                self.accounts_usage(provider, false);
            }
        }
        let sessions: Vec<String> = self
            .composer
            .account_chips
            .restarts
            .keys()
            .cloned()
            .collect();
        let mut wake: Option<f64> = None;
        for session in sessions {
            if let Some(due) = self.restart_step(&session, now) {
                wake = Some(wake.map_or(due, |w: f64| w.min(due)));
            }
        }
        wake
    }

    fn finish_restart(&mut self, session: &str, ok: bool) {
        if ok
            && let Some(r) = self.composer.account_chips.restarts.get_mut(session)
            && r.again
        {
            log::info!(
                "[composer.accounts] a chat's account changed during its restart; restarting it again"
            );
            r.again = false;
            r.phase = Phase::WaitIdle;
            // The next wait stops whatever turn holds the chat then.
            r.cancel_sent = false;
            return;
        }
        // A chat that runs its own Account but came back on the Project's agent (its
        // override showed while this restart ran) restarts once more onto its own.
        if ok
            && self.chat.acp.book.own_account_chats.contains(session)
            && let Some(config) = self
                .chat_config_id(session)
                .filter(|c| chip::provider_for_config(c).is_some())
            && !self.chat.acp.runs_own_account_launch(session, &config)
            && let Some(r) = self.composer.account_chips.restarts.get_mut(session)
            && !r.own_checked
        {
            log::info!(
                "[composer.accounts] a chat with its own account reopened on the project's agent; restarting it"
            );
            r.own_checked = true;
            r.phase = Phase::WaitIdle;
            r.cancel_sent = false;
            return;
        }
        let Some(restart) = self.composer.account_chips.restarts.remove(session) else {
            return;
        };
        for key in &restart.holds {
            self.release_chip(key);
        }
        if ok {
            // A chat that did not come back keeps its limit dock, so the person can retry.
            if let Some(usage) = self.chat.acp.session_usage.get_mut(session) {
                usage.rate_limit = None;
            }
            if let Some(notice) = &restart.notice {
                log::info!(
                    "[composer.accounts] a chat moved off its limit continues with the switch notice"
                );
                self.limit_notice_send(session, notice.clone());
            }
        }
        if restart.notice.is_some() {
            self.limit_switch_done(session);
            self.limit_switch_settled(session, ok);
        }
        log::info!(
            "[composer.accounts] a chat restart {}",
            if ok { "finished" } else { "did not finish" }
        );
        if let Some(target) = restart.announce {
            self.account_toast(
                if ok {
                    ChatSwitch::Restarted
                } else {
                    ChatSwitch::Failed
                },
                target.as_deref(),
            );
        }
    }

    /// One restart's next step; the time it waits until, when it waits on a clock.
    fn restart_step(&mut self, session: &str, now: f64) -> Option<f64> {
        let phase = self
            .composer
            .account_chips
            .restarts
            .get(session)?
            .phase
            .clone();
        let status = self.chat.acp.sessions.get(session).map(|s| s.status);
        match phase {
            Phase::AfterReopen(targets) => {
                if self.chat.acp.history_opening(session) {
                    return None;
                }
                let chat_config = self.chat_config_id(session);
                let acp = &self.chat.acp;
                let chat_project = acp
                    .sessions
                    .get(session)
                    .and_then(|s| s.rest.get("projectId"))
                    .and_then(Value::as_str);
                let stale = targets.iter().any(|(project, config)| {
                    chat_project == Some(project.as_str())
                        && chat_config.as_deref() == Some(config.as_str())
                        && !acp.runs_project_account(session, config)
                });
                if !stale || !status.is_some_and(is_open) {
                    self.composer.account_chips.restarts.remove(session);
                    return None;
                }
                log::info!(
                    "[composer.accounts] a chat reopened on an agent of the previous account; restarting it"
                );
                self.set_phase(session, Phase::WaitIdle);
                self.restart_step(session, now)
            }
            Phase::OwnAfterOpen(config) => {
                if self.chat.acp.history_opening(session) {
                    return None;
                }
                // The override may have gone again while the chat opened: it then follows
                // the Project and has nothing to move onto.
                let current = !self.chat.acp.book.own_account_chats.contains(session)
                    || self.chat_config_id(session).as_deref() != Some(config.as_str())
                    || self.chat.acp.runs_own_account_launch(session, &config);
                if current || !status.is_some_and(is_open) {
                    self.composer.account_chips.restarts.remove(session);
                    return None;
                }
                log::info!(
                    "[composer.accounts] a chat with its own account opened on the project's agent; restarting it"
                );
                self.set_phase(session, Phase::WaitIdle);
                self.restart_step(session, now)
            }
            Phase::WaitIdle => {
                if !status.is_some_and(is_open) {
                    self.finish_restart(session, false);
                    return None;
                }
                let limit = self
                    .composer
                    .account_chips
                    .restarts
                    .get(session)
                    .is_some_and(|r| r.notice.is_some());
                if limit {
                    // A usage limit can keep a turn open until reset: stop it, then go on once
                    // nothing but background work holds the chat (that work runs on the same
                    // exhausted Account).
                    if !self.chat.acp.limit_switch_blocked(session) {
                        // Idle enough.
                    } else {
                        let turn = self
                            .chat
                            .acp
                            .sessions
                            .get(session)
                            .is_some_and(model::acp::types::Session::turn_busy);
                        let r = self.composer.account_chips.restarts.get_mut(session)?;
                        if turn && !r.cancel_sent {
                            r.cancel_sent = true;
                            log::info!(
                                "[composer.accounts] stopping a chat's held turn before its limit switch"
                            );
                            self.acp_step(Event::CancelPrompt(session.to_owned()));
                        }
                        return None;
                    }
                } else if self.chat.acp.switch_gate(session).blocked {
                    return None;
                }
                let acp = &self.chat.acp;
                let restarts = &self.composer.account_chips.restarts;
                let agent = acp
                    .sessions
                    .get(session)
                    .map(|s| s.agent_id.clone())
                    .unwrap_or_default();
                let others: Vec<&str> = acp
                    .sessions
                    .values()
                    .filter(|s| s.id != session && s.agent_id == agent && is_open(s.status))
                    .map(|s| s.id.as_str())
                    .collect();
                let unopened = !acp.book.open_chat_tabs.contains(session);
                if unopened
                    && others
                        .iter()
                        .any(|o| restarts.contains_key(*o) && acp.switch_gate(o).blocked)
                {
                    // Another chat leaving this agent still runs a turn: the agent stops once
                    // every one of them is idle.
                    return None;
                }
                // Another chat keeps the agent unless it is an idle unopened chat waiting to
                // leave it too.
                let shared = others.iter().any(|o| {
                    acp.book.open_chat_tabs.contains(*o)
                        || acp.switch_gate(o).blocked
                        || !matches!(
                            restarts.get(*o),
                            Some(Restart {
                                phase: Phase::WaitIdle,
                                ..
                            })
                        )
                });
                if unopened {
                    // An unopened chat is not reopened; its agent stops unless another chat
                    // runs on it.
                    if !shared && !agent.is_empty() {
                        self.acp_step(Event::KillAgent(agent));
                    }
                    self.finish_restart(session, false);
                    return None;
                }
                log::info!(
                    "[composer.accounts] restarting a chat on its account (shared agent={shared})"
                );
                // Release the old process first so the reopen cannot adopt it; a shared one
                // keeps running and only this chat's session closes.
                self.acp_step(Event::CloseSession(session.to_owned()));
                if !shared && !agent.is_empty() {
                    self.acp_step(Event::KillAgent(agent));
                }
                self.set_phase(session, Phase::Closing(now));
                Some(now + CLOSE_TIMEOUT_S)
            }
            Phase::Closing(since) => {
                match status {
                    // The close settles as `Closed` whether the host closed it or failed to.
                    Some(SessionStatus::Closed) => {
                        self.reopen_chat(session);
                        self.set_phase(session, Phase::Reopening(now));
                        Some(now + REOPEN_TIMEOUT_S)
                    }
                    None => {
                        self.finish_restart(session, false);
                        None
                    }
                    _ if now - since >= CLOSE_TIMEOUT_S => {
                        log::warn!(
                            "[composer.accounts] a chat's session did not close in time; it reopens when it does"
                        );
                        // The switch counts as failed here (its notice is dropped and a set-aside
                        // continue shows again): the late reopen sends no notice.
                        self.finish_restart(session, false);
                        let restarts = &mut self.composer.account_chips.restarts;
                        if !restarts.contains_key(session) {
                            restarts
                                .insert(session.to_owned(), Restart::new(Phase::LateClose, None));
                        }
                        None
                    }
                    _ => Some(since + CLOSE_TIMEOUT_S),
                }
            }
            Phase::LateClose => match status {
                Some(SessionStatus::Closed)
                    if self.chat.acp.book.open_chat_tabs.contains(session) =>
                {
                    self.reopen_chat(session);
                    self.set_phase(session, Phase::Reopening(now));
                    Some(now + REOPEN_TIMEOUT_S)
                }
                None | Some(SessionStatus::Closed) => {
                    self.composer.account_chips.restarts.remove(session);
                    None
                }
                _ => None,
            },
            Phase::Reopening(since) => match status {
                Some(SessionStatus::Active) => {
                    self.finish_restart(session, true);
                    None
                }
                _ if now - since >= REOPEN_TIMEOUT_S => {
                    self.finish_restart(session, false);
                    None
                }
                Some(SessionStatus::Error | SessionStatus::Closed)
                    if !self.chat.acp.history_opening(session) =>
                {
                    self.finish_restart(session, false);
                    None
                }
                _ => Some(since + REOPEN_TIMEOUT_S),
            },
        }
    }

    fn set_phase(&mut self, session: &str, phase: Phase) {
        if let Some(r) = self.composer.account_chips.restarts.get_mut(session) {
            r.phase = phase;
        }
    }
}
