//! Cursor opens no chat in a folder the user has not trusted. The host refuses the
//! `create_session`, this dialog asks once, and a yes sends the same request again with
//! `trustWorkspace`. Warm sessions in the background never ask.

use model::acp::{Effect, Event};
use rune::{El, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::ConfirmDialog;
use ui::type_::MONO_XS;

use crate::State;
use crate::sync::Pending;

/// How the host's refusal starts (`acp::vendor::trust::REQUIRED`).
const REQUIRED: &str = "Workspace Trust Required: ";
pub(crate) const DECLINED: &str = "The chat did not start because this folder is not trusted.";

enum Waiting {
    Launch { agent_id: String, seq: u64, servers: Vec<Value> },
    Command(Box<Effect>),
}

/// A `create_session` that waits for the user's answer.
pub struct FolderTrust {
    folder: String,
    waiting: Waiting,
    refusal: WsError,
}

#[derive(Default)]
pub struct FolderTrustUi {
    asking: Option<FolderTrust>,
    /// The agent whose request went again with trust: a second refusal is final.
    retried: Option<String>,
    /// The next `create_session` of the model carries trust.
    pub(crate) grant_next: bool,
}

fn asks(e: &WsError) -> bool {
    e.message.starts_with(REQUIRED)
}

impl State {
    fn may_ask_trust(&mut self, agent_id: &str, e: &WsError) -> bool {
        if !asks(e) || self.folder_trust().is_some() {
            return false;
        }
        if self.agent_auth.trust.retried.as_deref() == Some(agent_id) {
            self.agent_auth.trust.retried = None;
            log::warn!("[folder-trust] the agent refused a folder the user trusted");
            return false;
        }
        log::info!("[folder-trust] asking the user to trust a folder");
        true
    }

    /// The question on screen. One whose launch was cancelled is gone.
    fn folder_trust(&self) -> Option<&FolderTrust> {
        let asking = self.agent_auth.trust.asking.as_ref()?;
        match &asking.waiting {
            Waiting::Launch { seq, .. } if *seq != self.session.composer.launch_seq || self.session.composer.launching.is_none() => None,
            _ => Some(asking),
        }
    }

    /// Holds a refused launch for the user's answer. False when the refusal is another one.
    pub(crate) fn hold_launch_for_trust(&mut self, agent_id: &str, servers: &[Value], e: &WsError) -> bool {
        let Some(folder) = self.session.composer.launching.as_ref().filter(|l| !l.quick()).map(|l| l.cwd.clone()) else { return false };
        if !self.may_ask_trust(agent_id, e) {
            return false;
        }
        let waiting = Waiting::Launch { agent_id: agent_id.to_owned(), seq: self.session.composer.launch_seq, servers: servers.to_vec() };
        self.agent_auth.trust.asking = Some(FolderTrust { folder, waiting, refusal: e.clone() });
        true
    }

    /// The same for a durable session the model creates, such as an agent switch.
    pub(crate) fn hold_command_for_trust(&mut self, effect: &Effect, e: &WsError) -> bool {
        let Effect::NewSession { agent_id, cwd, ephemeral: false, session_kind: None, .. } = effect else { return false };
        if !self.may_ask_trust(agent_id, e) {
            return false;
        }
        self.agent_auth.trust.asking = Some(FolderTrust { folder: cwd.clone(), waiting: Waiting::Command(Box::new(effect.clone())), refusal: e.clone() });
        true
    }

    /// Ends the launch whose question was dropped with it.
    pub(crate) fn folder_trust_tick(&mut self) {
        if self.agent_auth.trust.asking.is_some()
            && self.folder_trust().is_none()
            && let Some(FolderTrust { waiting: Waiting::Launch { agent_id, .. }, .. }) = self.agent_auth.trust.asking.take()
        {
            self.acp_step(Event::KillAgent(agent_id));
        }
    }

    pub(crate) fn answer_folder_trust(&mut self, trust: bool) {
        if self.folder_trust().is_none() {
            return self.folder_trust_tick();
        }
        let Some(FolderTrust { waiting, mut refusal, .. }) = self.agent_auth.trust.asking.take() else { return };
        log::info!("[folder-trust] answered: trust={trust}");
        refusal.message = DECLINED.to_owned();
        match waiting {
            Waiting::Launch { agent_id, seq, servers } => {
                let Some(launch) = self.session.composer.launching.as_ref().filter(|_| trust) else {
                    return self.launch_created(agent_id, servers, Err(refusal));
                };
                let mut create = crate::launch::create_payload(&agent_id, launch, &servers);
                create["trustWorkspace"] = json!(true);
                self.agent_auth.trust.retried = Some(agent_id.clone());
                self.command(WsRequestType::CreateSession, create, Pending::LaunchSession(agent_id, seq, servers));
            }
            Waiting::Command(effect) if trust => {
                if let Effect::NewSession { agent_id, .. } = effect.as_ref() {
                    self.agent_auth.trust.retried = Some(agent_id.clone());
                }
                self.agent_auth.trust.grant_next = true;
                self.run_agent_command(*effect);
            }
            Waiting::Command(effect) => self.agent_command_settled(*effect, Err(refusal)),
        }
    }
}

pub(crate) fn dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(asking) = s.folder_trust() else { return };
    let c = &t.colors;
    let folder = text(asking.folder.clone()).key("folder-trust-path").font(MONO_XS).color(c.foreground).wrap_anywhere().w_full().px(10.0).py(8.0).radius(6.0).fill(c.card).border(0.5, c.border);
    ConfirmDialog::new("folder-trust", "Trust this folder?", "Cursor can run code and read files in this folder. Trust it only if you know what it contains. Cursor remembers your choice.")
        .extra(folder)
        .confirm_label("Trust folder")
        .cancel_label("Cancel")
        .phone(s.session.terms.phone.get())
        .focus_cancel()
        .open(true)
        .on_cancel(|s: &mut State| s.answer_folder_trust(false))
        .on_confirm(|s: &mut State| s.answer_folder_trust(true))
        .build(t, layer);
}
