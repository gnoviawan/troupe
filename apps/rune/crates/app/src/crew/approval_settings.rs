//! Crew Settings → Approvals, state and host calls: the rules a member follows without asking,
//! the fixed always-asks list, and which devices may approve (`device_set_can_approve`).
//!
//! Nothing here runs at boot. The page reads when it opens, and [`State::crew_approvals_tick`]
//! reads again when a link, a restored place or the remote policy arrives while it is open.
//! Rules stay live through the Crew view, devices through the `device.*` events.

use std::collections::{BTreeMap, BTreeSet};

use client::link::Status;
use model::crew::CrewPage;
use model::crew_rules::{self, AlwaysAsks, Rule, Support, unknown_command};
use model::device_trust::is_compat_device;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, WsError};

use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const RULE_FAILED: &str = "Could not change this. Try again.";
const DEVICE_FAILED: &str = "Could not change this device. Try again.";
pub(crate) const NEEDS_FULL_CONTROL: &str = "Give it full control in Remote access first.";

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
    pub rule_errors: BTreeMap<String, String>,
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

    #[must_use]
    pub fn can_approve(&self, device: &str) -> bool {
        self.approve_changes.get(device).copied().unwrap_or_else(|| self.approvers.contains(device))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SettingsCall {
    Rules,
    AlwaysAsks,
    Rule(String),
    CanApprove(String, bool),
    /// Asks only whether the host knows `device_set_can_approve`.
    ApproveProbe,
}

impl State {
    /// Crew Settings → Approvals is on screen.
    pub(crate) fn crew_approvals_open(&self) -> bool {
        self.in_crew() && self.crew.crew_page == CrewPage::Settings
    }

    /// The page opened: read it all again.
    pub(crate) fn crew_approvals_opened(&mut self) {
        let ui = &mut self.crew_ui.approval_settings;
        ui.asked = false;
        ui.devices_asked = false;
        ui.rule_errors.clear();
        ui.approve_errors.clear();
        self.crew_approvals_tick();
    }

    /// Send the open page's reads once they can be answered. Cheap when there is nothing to do.
    pub(crate) fn crew_approvals_tick(&mut self) {
        if !self.crew_approvals_open() || self.session.status != Status::Live {
            return;
        }
        if !std::mem::replace(&mut self.crew_ui.approval_settings.asked, true) {
            log::info!("[crew.settings] reading approval rules");
            self.crew_settings_read("crew_rules", SettingsCall::Rules);
            self.crew_settings_read("crew_always_asks", SettingsCall::AlwaysAsks);
        }
        // The device list waits for the administrator's remote policy.
        if !self.crew_ui.approval_settings.devices_asked && self.device_trust_policy().allows_device_trust() {
            self.crew_ui.approval_settings.devices_asked = true;
            self.refresh_devices();
        }
    }

    fn crew_settings_read(&mut self, kind: &str, call: SettingsCall) {
        self.raw_call(kind, json!({}), Pending::Crew(Call::Settings(call)));
    }

    fn crew_settings_command(&mut self, kind: &str, payload: Value, call: SettingsCall) {
        self.raw_call_with_command_id(kind, payload, crate::ids::uuid(), |_| Pending::Crew(Call::Settings(call)));
    }

    /// Back to Crew: the page Settings was opened from.
    pub(crate) fn leave_crew_settings(&mut self) {
        match self.crew_ui.approval_settings.back.take() {
            Some(CrewPage::Member { id }) => self.open_crew_member(&id),
            Some(page) => self.open_crew_page(page),
            None => self.open_crew_page(CrewPage::Today),
        }
    }

    pub(crate) fn crew_rule_set_enabled(&mut self, id: &str, enabled: bool) {
        if self.crew_rule_change(id, RuleChange::Enabled(enabled)) {
            log::info!("[crew.settings] set a rule enabled={enabled}");
            let payload = json!({"ruleId": id, "enabled": enabled});
            self.crew_settings_command("crew_rule_set_enabled", payload, SettingsCall::Rule(id.to_owned()));
        }
    }

    pub(crate) fn crew_rule_delete(&mut self, id: &str) {
        if self.crew_rule_change(id, RuleChange::Delete) {
            log::info!("[crew.settings] delete a rule");
            self.crew_settings_command("crew_rule_delete", json!({"ruleId": id}), SettingsCall::Rule(id.to_owned()));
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

    /// The Crew view carries the rules on a host that has them.
    pub(crate) fn crew_rules_watched(&mut self, view: &Value) {
        if let Some(rules) = crew_rules::rules(view) {
            let ui = &mut self.crew_ui.approval_settings;
            ui.rules = rules;
            ui.rules_support = Support::Yes;
            ui.rules_failed = false;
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
            && self.crew_approvals_open()
            && self.remote_manages_devices()
            && !std::mem::replace(&mut self.crew_ui.approval_settings.probed, true)
        {
            log::info!("[crew.settings] asking whether the host can limit who approves");
            // No device is named, so a host that knows the command can only refuse it.
            self.crew_settings_command("device_set_can_approve", json!({}), SettingsCall::ApproveProbe);
        }
    }

    pub(crate) fn crew_settings_reply(&mut self, call: SettingsCall, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.approval_settings;
        let unknown = result.as_ref().is_err_and(|e| unknown_command(&e.code, &e.message));
        if let Err(e) = &result {
            log::warn!("[crew.settings] {call:?} refused: {}", e.code);
        }
        match call {
            SettingsCall::Rules => match result.ok().flatten().as_ref().and_then(crew_rules::rules) {
                Some(rules) => {
                    ui.rules = rules;
                    ui.rules_support = Support::Yes;
                    ui.rules_failed = false;
                }
                None if unknown => ui.rules_support = Support::No,
                None => ui.rules_failed = true,
            },
            SettingsCall::AlwaysAsks => match result.ok().flatten().as_ref().and_then(crew_rules::always_asks) {
                Some(list) => {
                    ui.always = list;
                    ui.always_support = Support::Yes;
                    ui.always_failed = false;
                }
                None if unknown => ui.always_support = Support::No,
                None => ui.always_failed = true,
            },
            SettingsCall::Rule(id) => {
                ui.rule_changes.remove(&id);
                match result {
                    Ok(value) => {
                        if let Some(value) = value {
                            self.crew_rules_watched(&value);
                        }
                    }
                    Err(_) if unknown => ui.rules_fixed = true,
                    Err(_) => {
                        ui.rule_errors.insert(id, RULE_FAILED.to_owned());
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
