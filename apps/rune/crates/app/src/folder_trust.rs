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
    /// The requests that went again with trust and wait for their answer. A second refusal of
    /// one is final.
    retried: Vec<Retried>,
    /// The next `create_session` of the model carries trust.
    pub(crate) grant_next: bool,
}

#[derive(PartialEq)]
enum Retried {
    Launch(String),
    Command(String, u64),
}

impl Retried {
    fn of(effect: &Effect) -> Option<Self> {
        match effect {
            Effect::NewSession { agent_id, create, .. } => Some(Self::Command(agent_id.clone(), *create)),
            _ => None,
        }
    }
}

fn asks(e: &WsError) -> bool {
    e.message.starts_with(REQUIRED)
}

impl State {
    /// Whether `request` was a retry with trust. Its answer ends the retry.
    fn end_trust_retry(&mut self, request: &Retried) -> bool {
        let retried = &mut self.agent_auth.trust.retried;
        let before = retried.len();
        retried.retain(|r| r != request);
        retried.len() != before
    }

    pub(crate) fn end_launch_trust_retry(&mut self, agent_id: &str) {
        if !self.agent_auth.trust.retried.is_empty() {
            self.end_trust_retry(&Retried::Launch(agent_id.to_owned()));
        }
    }

    pub(crate) fn end_command_trust_retry(&mut self, effect: &Effect) {
        if !self.agent_auth.trust.retried.is_empty()
            && let Some(request) = Retried::of(effect)
        {
            self.end_trust_retry(&request);
        }
    }

    fn may_ask_trust(&mut self, request: &Retried, e: &WsError) -> bool {
        let retried = self.end_trust_retry(request);
        if !asks(e) {
            return false;
        }
        if retried {
            log::warn!("[folder-trust] the agent refused a folder the user trusted");
            return false;
        }
        if self.folder_trust().is_some() {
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
        let Some(folder) = self.session.composer.launching.as_ref().filter(|l| !l.quick()).map(|l| l.cwd.clone()) else {
            self.end_launch_trust_retry(agent_id);
            return false;
        };
        if !self.may_ask_trust(&Retried::Launch(agent_id.to_owned()), e) {
            return false;
        }
        let waiting = Waiting::Launch { agent_id: agent_id.to_owned(), seq: self.session.composer.launch_seq, servers: servers.to_vec() };
        self.agent_auth.trust.asking = Some(FolderTrust { folder, waiting, refusal: e.clone() });
        true
    }

    /// The same for a durable session the model creates, such as an agent switch.
    pub(crate) fn hold_command_for_trust(&mut self, effect: &Effect, e: &WsError) -> bool {
        let Effect::NewSession { agent_id, cwd, ephemeral: false, session_kind: None, create, .. } = effect else { return false };
        if !self.may_ask_trust(&Retried::Command(agent_id.clone(), *create), e) {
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
                self.agent_auth.trust.retried.push(Retried::Launch(agent_id.clone()));
                self.command(WsRequestType::CreateSession, create, Pending::LaunchSession(agent_id, seq, servers));
            }
            Waiting::Command(effect) if trust => {
                self.agent_auth.trust.retried.extend(Retried::of(&effect));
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
