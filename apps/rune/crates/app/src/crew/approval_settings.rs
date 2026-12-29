//! Crew Settings → Approvals, state and host calls: the rules a member follows without asking,
//! the fixed always-asks list, and which devices may approve (`device_set_can_approve`).
//!
//! Nothing here runs at boot. The page reads when it opens, and
//! [`State::crew_approval_settings_tick`] reads again when a link, a restored place or the
//! remote policy arrives while it is open. The approval cards need the rules and the
//! always-asks list too, so a link asks for each once, whoever comes first
//! ([`State::crew_approvals_probe`]). Rules stay live through the Crew view, devices through
//! the `device.*` events.

use std::collections::{BTreeMap, BTreeSet};

use client::link::Status;
use model::crew::CrewPage;
use model::crew_requests::{APPROVE_NOT_ALLOWED, CHECK_FIRST};
use model::crew_rules::{self, AlwaysAsks, Rule, Support, unknown_command};
use model::device_trust::is_compat_device;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, WsError};
use ui::overlay::ToastKind;

use super::apps::SettingsPage;
use super::initiative::NOT_ANSWERED;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const RULE_UNCHANGED: &str = "Could not change what is done without asking";
const RULE_FAILED: &str = "Could not change this. Try again.";
const RULE_NOT_ALLOWED: &str = "This device can't approve, so it can't turn this on.";
const DEVICE_FAILED: &str = "Could not change this device. Try again.";
const NOT_AN_APPROVER: &str = "This device can't approve, so it can't let another one.";
/// What always asks, and how far that holds: the host sees only what an AI sends a request for.
/// The same words wherever Troupe says it: [`always_asks_words`].
const ALWAYS_ASKS: &str = "Troupe asks you before a teammate pays, deletes, messages many people or uses an app that teammate wasn't given, also on \"Without asking\". An AI that doesn't check with Troupe first can still do these.";
/// The same of a computer that has `CHECK_FIRST` in its list. An older one does not look for it.
const ALWAYS_ASKS_WHO_TOO: &str = "Troupe asks you before a teammate pays, deletes, messages many people, uses an app that teammate wasn't given or sends to an address that looks wrong, also on \"Without asking\". An AI that doesn't check with Troupe first can still do these.";
pub(crate) const NEEDS_FULL_CONTROL: &str = "Give it full control in Remote access first.";

/// What always asks on this computer, in one sentence.
pub(crate) fn always_asks_words(s: &State) -> &'static str {
    let listed = s.crew_ui.approval_settings.always.iter().any(|a| a.id == CHECK_FIRST);
    if listed || s.crew_ui.approvals.always_asks.iter().any(|a| a.id == CHECK_FIRST) { ALWAYS_ASKS_WHO_TOO } else { ALWAYS_ASKS }
}

/// A rule change on the wire, drawn at once and dropped when the host answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleChange {
    Enabled(bool),
    Delete,
}

#[derive(Default)]
pub struct Ui {
    pub rules: Vec<Rule>,
    pub rules_support: Support,
    /// The last `crew_rules` read failed for a reason other than an older host.
    pub rules_failed: bool,
    /// The host lists rules but refused a change as an unknown command.
    pub rules_fixed: bool,
    pub rule_changes: BTreeMap<String, RuleChange>,
    pub rule_errors: BTreeMap<String, RuleError>,
    pub always: Vec<AlwaysAsks>,
    pub always_support: Support,
    pub always_failed: bool,
    /// Devices the host says may approve.
    pub approvers: BTreeSet<String>,
    pub approve_support: Support,
    pub approve_changes: BTreeMap<String, bool>,
    pub approve_errors: BTreeMap<String, String>,
    /// The page's reads went out on this link.
    pub asked: bool,
    pub devices_asked: bool,
    pub(crate) probed: bool,
    /// The rule whose sheet is open, by id.
    pub sheet: Option<String>,
    /// Where Back to Crew goes.
    pub back: Option<CrewPage>,
}

impl Ui {
    /// The rules to draw: the host's, with changes on the wire applied.
    pub fn shown_rules(&self) -> impl Iterator<Item = (&Rule, bool)> {
        self.rules.iter().filter_map(|rule| match self.rule_changes.get(&rule.id) {
            Some(RuleChange::Delete) => None,
            Some(RuleChange::Enabled(on)) => Some((rule, *on)),
            None => Some((rule, rule.enabled)),
        })
    }

    /// An error goes once the rules are as they were wanted: the change arrived after all.
    fn settle_errors(&mut self) {
        let rules = &self.rules;
        self.rule_errors.retain(|id, error| {
            let on = rules.iter().find(|rule| rule.id == *id).map(|rule| rule.enabled);
            match error.wanted {
                RuleChange::Enabled(wanted) => on.is_some_and(|on| on != wanted),
                RuleChange::Delete => on.is_some(),
            }
        });
    }

    #[must_use]
    pub fn can_approve(&self, device: &str) -> bool {
        self.approve_changes.get(device).copied().unwrap_or_else(|| self.approvers.contains(device))
    }
}

/// Why a rule may not have changed, with the change it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleError {
    wanted: RuleChange,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SettingsCall {
    Rule(String, RuleChange),
    CanApprove(String, bool),
    /// Asks only whether the host knows `device_set_can_approve`.
    ApproveProbe,
}

impl State {
    /// Crew Settings → Approvals is on screen.
    pub(crate) fn crew_approval_settings_open(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Settings && self.crew_apps.page == SettingsPage::Approvals
    }

    /// The page opened, or Try again was pressed: read what this link has not answered yet.
    pub(crate) fn crew_approval_settings_opened(&mut self) {
        let ui = &mut self.crew_ui.approval_settings;
        ui.asked = false;
        ui.devices_asked = false;
        ui.sheet = None;
        ui.rules_failed = false;
        ui.always_failed = false;
        ui.rule_errors.clear();
        ui.approve_errors.clear();
        self.crew_ui.known.close();
        self.crew_ui.known.ask_again();
        self.crew_approval_settings_tick();
    }

    /// Check again, after the computer got a newer Troupe: both lists are asked for once more.
    pub(crate) fn crew_rules_check_again(&mut self) {
        let ui = &mut self.crew_ui.approval_settings;
        for support in [&mut ui.rules_support, &mut ui.always_support] {
            if *support == Support::No {
                *support = Support::Unknown;
            }
        }
        self.crew_ui.approval.probed = false;
        self.crew_approval_settings_opened();
    }

    /// Send the open page's reads once they can be answered. Cheap when there is nothing to do.
    pub(crate) fn crew_approval_settings_tick(&mut self) {
        if !self.crew_approval_settings_open() || self.session.status != Status::Live {
            return;
        }
        if !std::mem::replace(&mut self.crew_ui.approval_settings.asked, true) {
            self.crew_approvals_probe();
        }
        // The device list waits for the administrator's remote policy.
        if !self.crew_ui.approval_settings.devices_asked && self.device_trust_policy().allows_device_trust() {
            self.crew_ui.approval_settings.devices_asked = true;
            self.refresh_devices();
        }
        self.known_addresses_tick();
    }

    fn crew_settings_command(&mut self, kind: &str, payload: Value, call: SettingsCall) {
        self.raw_call_with_command_id(kind, payload, crate::ids::uuid(), |_| Pending::Crew(Call::Settings(call)));
    }

    /// The way out of Settings: the page it was opened from, in Code too.
    pub(crate) fn leave_crew_settings(&mut self) {
        if self.page_from_code().is_some() {
            self.leave_crew_page();
            return;
        }
        self.crew_address.up = true;
        match self.crew_ui.approval_settings.back.take() {
            Some(CrewPage::Member { id }) => self.show_crew_member(&id),
            Some(page) => self.open_crew_page(page),
            None => self.open_crew_page(CrewPage::Today),
        }
    }

    pub(crate) fn crew_rule_set_enabled(&mut self, id: &str, enabled: bool) {
        if self.crew_rule_change(id, RuleChange::Enabled(enabled)) {
            log::info!("[crew.settings] set a rule enabled={enabled}");
            let payload = json!({"ruleId": id, "enabled": enabled});
            self.crew_settings_command("crew_rule_set_enabled", payload, SettingsCall::Rule(id.to_owned(), RuleChange::Enabled(enabled)));
        }
    }

    pub(crate) fn crew_rule_delete(&mut self, id: &str) {
        if self.crew_rule_change(id, RuleChange::Delete) {
            log::info!("[crew.settings] delete a rule");
            self.crew_settings_command("crew_rule_delete", json!({"ruleId": id}), SettingsCall::Rule(id.to_owned(), RuleChange::Delete));
        }
    }

    /// Mark a change as on the wire. False while one already is, or the crew is read-only.
    fn crew_rule_change(&mut self, id: &str, change: RuleChange) -> bool {
        let ui = &mut self.crew_ui.approval_settings;
        if self.crew.read_only || ui.rules_fixed || ui.rule_changes.contains_key(id) {
            return false;
        }
        ui.rule_errors.remove(id);
        ui.rule_changes.insert(id.to_owned(), change);
        true
    }

    /// Let a device approve, or only watch. Never this device: the host refuses a self-grant.
    pub(crate) fn device_set_can_approve(&mut self, id: &str, can: bool) {
        let own = self.device_trust.list.current_device_id.as_deref() == Some(id);
        let ui = &mut self.crew_ui.approval_settings;
        if own || ui.approve_changes.contains_key(id) || ui.can_approve(id) == can {
            return;
        }
        ui.approve_errors.remove(id);
        ui.approve_changes.insert(id.to_owned(), can);
        log::info!("[crew.settings] set a device canApprove={can}");
        let payload = json!({"deviceId": id, "canApprove": can});
        self.crew_settings_command("device_set_can_approve", payload, SettingsCall::CanApprove(id.to_owned(), can));
    }

    /// Rules from the host, for this page and the approval cards alike: the whole list (the
    /// Crew view, `crew_rules`, a rule command's reply) or the one a card just made.
    pub(crate) fn crew_rules_learned(&mut self, value: &Value) {
        let ui = &mut self.crew_ui.approval_settings;
        if let Some(rules) = crew_rules::rules(value) {
            ui.rules = rules;
            ui.rules_support = Support::Yes;
            ui.rules_failed = false;
        } else if let Some(rule) = crew_rules::rule(value) {
            // Before the list is read, one rule would pass for all of them.
            if ui.rules_support == Support::Yes {
                match ui.rules.iter_mut().find(|r| r.id == rule.id) {
                    Some(known) => *known = rule,
                    None => ui.rules.push(rule),
                }
            }
        } else {
            return;
        }
        ui.settle_errors();
        self.crew_ui.approvals.note_rules(value);
    }

    /// The link's `crew_rules` answer. A closed link says nothing: the next one asks again.
    pub(crate) fn crew_rules_read(&mut self, result: &Result<Option<Value>, WsError>) {
        if let Ok(Some(value)) = result {
            self.crew_rules_learned(value);
        }
        let ui = &mut self.crew_ui.approval_settings;
        match result {
            Err(e) if e.code == CLOSED => {}
            Err(e) if unknown_command(&e.code, &e.message) => ui.rules_support = Support::No,
            _ => ui.rules_failed = ui.rules_support != Support::Yes,
        }
        if ui.rules_failed {
            self.crew_ui.approval.probed = false;
        }
    }

    /// The link's `crew_always_asks` answer.
    pub(crate) fn crew_always_asks_read(&mut self, result: &Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.approval_settings;
        if let Some(list) = result.as_ref().ok().and_then(Option::as_ref).and_then(crew_rules::always_asks) {
            ui.always = list;
            ui.always_support = Support::Yes;
            ui.always_failed = false;
            return;
        }
        match result {
            Err(e) if e.code == CLOSED => {}
            Err(e) if unknown_command(&e.code, &e.message) => ui.always_support = Support::No,
            _ => {
                ui.always_failed = true;
                self.crew_ui.approval.probed = false;
            }
        }
    }

    /// A fresh device list landed. `canApprove` is left out when it is false, so with nobody
    /// marked, a full-control device means either "turned off" or "an older host": ask once.
    pub(crate) fn crew_approvers_listed(&mut self, approvers: BTreeSet<String>) {
        let ui = &mut self.crew_ui.approval_settings;
        if !approvers.is_empty() {
            ui.approve_support = Support::Yes;
        }
        ui.approvers = approvers;
        let ambiguous = ui.approve_support == Support::Unknown
            && self.device_trust.list.devices.iter().any(|d| {
                d.approval == DeviceApproval::Approved
                    && !d.revoked
                    && d.access == DeviceAccess::FullControl
                    && !is_compat_device(d)
            });
        if ambiguous
            && self.crew_approval_settings_open()
            && self.remote_manages_devices()
            && !std::mem::replace(&mut self.crew_ui.approval_settings.probed, true)
        {
            log::info!("[crew.settings] asking whether the host can limit who approves");
            // No device is named, so a host that knows the command can only refuse it.
            self.crew_settings_command("device_set_can_approve", json!({}), SettingsCall::ApproveProbe);
        }
    }

    /// A rule was turned off from Today, where no switch shows it.
    fn rule_changed(&mut self, id: &str, change: RuleChange) {
        if change != RuleChange::Enabled(false) || self.rule_rows_shown() {
            return;
        }
        let rule = self.crew_ui.approval_settings.rules.iter().find(|rule| rule.id == id);
        let Some(m) = rule.and_then(|rule| self.crew.members.iter().find(|m| m.id == rule.member_id)) else { return };
        let name = &m.name;
        let (words, detail) = if m.just_does_it() {
            let detail = format!(
                "About {name} still says \"Without asking\", under Brain. {name} now asks only in groups that ask first."
            );
            (format!("{name} may still act without asking"), Some(detail))
        } else {
            (format!("{name} asks again from now on"), None)
        };
        self.toasts.push(self.now, ToastKind::Info, words, detail.as_deref());
    }

    pub(crate) fn crew_settings_reply(&mut self, call: SettingsCall, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.approval_settings;
        let unknown = result.as_ref().is_err_and(|e| unknown_command(&e.code, &e.message));
        if let Err(e) = &result {
            log::warn!("[crew.settings] {call:?} refused: {}", e.code);
        }
        match call {
            SettingsCall::Rule(id, change) => {
                ui.rule_changes.remove(&id);
                match result {
                    Ok(value) => {
                        if let Some(value) = value {
                            self.crew_rules_learned(&value);
                        }
                        self.rule_changed(&id, change);
                    }
                    Err(e) => {
                        let (title, why) = match e.code.as_str() {
                            // The host may have changed it, and says so with its next view.
                            CLOSED => ("This may not have changed", NOT_ANSWERED),
                            APPROVE_NOT_ALLOWED => (RULE_UNCHANGED, RULE_NOT_ALLOWED),
                            _ => (RULE_UNCHANGED, RULE_FAILED),
                        };
                        if unknown {
                            ui.rules_fixed = true;
                        } else {
                            ui.rule_errors.insert(id, RuleError { wanted: change, why: why.to_owned() });
                        }
                        if e.code == APPROVE_NOT_ALLOWED {
                            self.crew_ui.approvals.view_only = true;
                        }
                        if !self.rule_rows_shown() {
                            self.toast_error(title, why);
                        }
                    }
                }
            }
            SettingsCall::CanApprove(id, wanted) => {
                ui.approve_changes.remove(&id);
                match result {
                    Ok(value) => {
                        ui.approve_support = Support::Yes;
                        // The reply is the device with its effective right, absent when false.
                        let can = value.as_ref().and_then(|d| d.get("canApprove")).and_then(Value::as_bool) == Some(true);
                        if can {
                            ui.approvers.insert(id.clone());
                        } else {
                            ui.approvers.remove(&id);
                        }
                        if wanted && !can {
                            ui.approve_errors.insert(id, NEEDS_FULL_CONTROL.to_owned());
                        }
                        self.refresh_devices();
                    }
                    Err(_) if unknown => ui.approve_support = Support::No,
                    Err(e) if e.code == APPROVE_NOT_ALLOWED => {
                        ui.approve_errors.insert(id, NOT_AN_APPROVER.to_owned());
                        self.crew_ui.approvals.view_only = true;
                    }
                    Err(_) => {
                        ui.approve_errors.insert(id, DEVICE_FAILED.to_owned());
                    }
                }
            }
            SettingsCall::ApproveProbe => {
                let closed = result.as_ref().is_err_and(|e| e.code == CLOSED);
                if unknown {
                    ui.approve_support = Support::No;
                } else if closed {
                    ui.probed = false;
                } else {
                    ui.approve_support = Support::Yes;
                }
            }
        }
    }
}
