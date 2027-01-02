//! OpenCode's sign-in: "Sign in" on a chat whose provider refused the turn, and "Connect a
//! provider" in Settings and in the model picker. Each opens the login terminal. When it ends
//! well, no process from before is reused, and the chat that asked moves to a new one.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::opencode_errors::Kind;
use model::acp::types::SessionStatus;
use model::selector::{AgentStatus, PanelProjection, PanelView, StoredConfig, SupportedEntry, same_config};
use model::workspace::Tab;
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::selector::opencode_connect::{Connect, LABEL, METHOD};
use ui::overlay::ToastKind;
use ui::type_::TEXT_XS;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::composer::Host;

/// Where the sign-in was asked for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum From {
    /// A chat's notice. `resend`: the refused prompt goes again afterwards.
    Chat { session: String, resend: bool },
    Picker(Host),
    Settings,
}

/// The OpenCode sign-ins that run, by the key of their login terminal.
#[derive(Default)]
pub(super) struct Runs(BTreeMap<String, From>);

impl Runs {
    pub(super) fn forget(&mut self, key: &str) {
        self.0.remove(key);
    }

    pub(super) fn take(&mut self, key: &str) -> Option<From> {
        self.0.remove(key)
    }
}

/// One sign-in per config: the process that asked may be gone before it ends.
fn key(config: &str) -> String {
    format!("opencode:{config}")
}

fn raw_of(config: &StoredConfig) -> Value {
    if config.raw.is_object() {
        return config.raw.clone();
    }
    json!({ "command": config.command, "args": config.args, "env": config.env })
}

fn is_opencode(config_id: &str, config: &StoredConfig) -> bool {
    model::acp::opencode::is_config(config_id, raw_of(config).as_object())
}

/// The command that signs in by hand.
fn manual_command(config: &StoredConfig) -> String {
    let program = if config.command.contains(' ') { format!("\"{}\"", config.command) } else { config.command.clone() };
    [program].into_iter().chain(config.args.iter().cloned()).chain(["--login".to_owned()]).collect::<Vec<_>>().join(" ")
}

impl State {
    fn opencode_stored(&self, config: &str) -> Option<StoredConfig> {
        let saved = self.session.composer.agents.iter().find(|a| a.id == config).and_then(|a| StoredConfig::from_value(&a.raw));
        saved.or_else(|| {
            let entries = self.agent_entries();
            entries.into_iter().find(|e| same_config(Some(&e.config_id), Some(config)))?.config
        })
    }

    pub(crate) fn opencode_signing_in(&self, config: &str) -> bool {
        self.agent_auth.login.opencode.0.contains_key(&key(config))
    }

    /// The project and folder the login terminal opens in. A terminal tab lives in the project
    /// on screen, so a chat outside one borrows that project.
    fn opencode_place(&self) -> Result<(String, String), &'static str> {
        if !self.writes_admitted() {
            return Err("This connection cannot open a terminal.");
        }
        if matches!(self.route, crate::Route::ThreadWindow(_)) {
            return Err("Sign in from the main window.");
        }
        if !cfg!(test) && self.session.terms.host.is_none() {
            return Err("The terminal is not available here.");
        }
        let project = self.active_project().filter(|p| self.session.workspace.project() == Some(p.id.as_str()));
        project
            .and_then(|p| Some((p.id.clone(), p.path.clone().filter(|path| !path.trim().is_empty())?)))
            .ok_or("Open a project to sign in here.")
    }

    /// Why no login terminal can open, and what to do by hand.
    pub(crate) fn opencode_by_hand(&self, config: &str) -> Option<String> {
        let why = self.opencode_place().err()?;
        let command = self.opencode_stored(config).map_or_else(|| "opencode auth login".to_owned(), |c| manual_command(&c));
        let place = if self.host_is_local() { "in a terminal" } else { "on the host computer" };
        Some(format!("{why} To sign in by hand, run this {place}: {command}"))
    }

    pub(crate) fn opencode_sign_in(&mut self, config: &str, from: From) {
        if let Some(advice) = self.opencode_by_hand(config) {
            log::info!("[acp-opencode] no login terminal here; telling the user what to run");
            return self.toast_error("Cannot open the OpenCode sign-in", &advice);
        }
        let (Ok((project, folder)), Some(stored)) = (self.opencode_place(), self.opencode_stored(config)) else {
            log::warn!("[acp-opencode] no OpenCode config to sign in with");
            return self.toast_error("Cannot open the OpenCode sign-in", "Set up OpenCode first.");
        };
        let key = key(config);
        if self.opencode_signing_in(config) {
            return log::info!("[acp-opencode] the login terminal is already open");
        }
        let host = match &from {
            From::Chat { session, .. } => Host::Chat(session.clone()),
            From::Picker(host) => host.clone(),
            From::Settings => Host::Launcher(project.clone()),
        };
        let own = self.project_of(&host).as_deref() == Some(project.as_str());
        let cwd = Some(self.selector_cwd(&host)).filter(|cwd| own && !cwd.is_empty()).unwrap_or(folder);
        log::info!("[acp-opencode] opening the login terminal");
        match &from {
            From::Picker(host) => {
                self.composer_agent_menu(host, false);
                if self.overlays.is_open(crate::model_sheet::MODEL_SHEET) {
                    self.close_model_sheet();
                }
            }
            From::Settings => self.close_settings(),
            From::Chat { .. } => {}
        }
        self.show_workspace();
        self.leave_quick_view("opencode-sign-in");
        if !self.host_is_local() {
            let note = "Open any sign-in link yourself. A provider that needs a browser on that computer may not work from here.";
            self.toasts.push(self.now, ToastKind::Info, "Sign-in runs on the host computer", Some(note));
        }
        let method = self.session.chat.acp.opencode_login(config);
        self.login_terminal_open(&host, config, &key, &method, (stored.name.clone(), raw_of(&stored)), (project, cwd));
        if self.agent_auth.login.method_of(&key).is_some() {
            self.agent_auth.login.opencode.0.insert(key, from);
        }
    }

    /// A press on the picker's "Connect a provider". False when the method is another one.
    pub(crate) fn opencode_sign_in_picker(&mut self, host: &Host, config: &str, method: &str) -> bool {
        if method != METHOD {
            return false;
        }
        self.opencode_sign_in(config, From::Picker(host.clone()));
        true
    }

    /// "Connect a provider" for the OpenCode list the picker shows.
    pub(crate) fn opencode_connect_offer(&self, projection: &PanelProjection) -> Option<Connect> {
        if projection.searching || !matches!(projection.view, PanelView::Effective { .. } | PanelView::Current { .. } | PanelView::Other { .. }) {
            return None;
        }
        let tab = projection.view_tab.as_ref()?;
        let config = tab.config.as_ref().or_else(|| tab.entry.as_ref()?.config.as_ref())?;
        if !is_opencode(&tab.config_id, config) || self.opencode_place().is_err() {
            return None;
        }
        Some(Connect { config_id: tab.config_id.clone(), running: self.opencode_signing_in(&tab.config_id) })
    }

    /// The login terminal ended well.
    pub(super) fn opencode_signed_in(&mut self, from: From, host: Host, config: &str, pty: Option<String>) {
        log::info!("[acp-opencode] signed in; moving off the old processes");
        let mut projects: BTreeSet<String> = self.session.projects.store.projects.iter().map(|p| p.id.clone()).collect();
        projects.insert(String::new());
        projects.extend(self.session.chat.acp.opencode_detach_all(config));
        for project in projects {
            self.acp_step(Event::RenewAgentCredentials(config.to_owned(), project));
        }
        if let Some(pty) = pty {
            self.opencode_close_terminal(&pty);
        }
        match &from {
            From::Chat { session, .. } | From::Picker(Host::Chat(session)) => self.show_chat(session),
            From::Picker(Host::Launcher(_) | Host::Group(_) | Host::Today) | From::Settings => {}
        }
        let chat = match &host {
            Host::Chat(id) if same_config(self.chat_config_id(id).as_deref(), Some(config)) => Some(id.as_str()),
            _ => None,
        };
        let resend = matches!(from, From::Chat { resend: true, .. });
        if let Some(chat) = chat
            && resend
            && self.session.chat.acp.opencode_failure(chat).is_some_and(|f| f.kind == Kind::SignIn)
        {
            return self.opencode_resend(chat);
        }
        if let Some(chat) = chat {
            if self.opencode_movable(chat) {
                self.acp_step(Event::ReloadChat(chat.to_owned()));
                self.toasts.push(self.now, ToastKind::Success, "Signed in to OpenCode", Some("This chat now uses the new sign-in."));
                return;
            }
            let note = "Open a new chat, or reload this one, to use the new sign-in.";
            self.toasts.push(self.now, ToastKind::Success, "Signed in to OpenCode", Some(note));
            return;
        }
        self.toasts.push(self.now, ToastKind::Success, "Signed in to OpenCode", None);
        // Idle chats of this config pick the sign-in up too. Busy ones keep working.
        let idle: Vec<String> = self
            .session
            .chat
            .acp
            .sessions
            .keys()
            .filter(|id| same_config(self.chat_config_id(id).as_deref(), Some(config)) && self.opencode_movable(id))
            .cloned()
            .collect();
        for id in idle {
            self.acp_step(Event::ReloadChat(id));
        }
        if matches!(from, From::Picker(_)) {
            self.selector_setup_prepare(&host, config, true);
        }
    }

    /// Whether the chat can move to a new process now without losing work. OpenCode drops a
    /// session that never had a prompt, so an empty chat stays.
    fn opencode_movable(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.sessions.get(chat).is_some_and(|s| s.status == SessionStatus::Active)
            && self.last_user_blocks(chat).is_some()
            && acp.reload_blocked_reason(chat).is_none()
            && acp.reload_background_work(chat) == (0, 0)
    }

    /// Move the chat to a new process and send its last prompt again.
    pub(crate) fn opencode_resend(&mut self, chat: &str) {
        log::info!("[acp-opencode] moving a chat to a new process to send its prompt again");
        self.retry_stopped(chat);
    }

    fn opencode_close_terminal(&mut self, pty: &str) {
        let tab = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .find(|tab| matches!(tab, Tab::Terminal { terminal_id, .. } if terminal_id == pty))
            .map(|tab| tab.id().to_owned());
        if let Some(tab) = tab {
            self.session.workspace.step(model::workspace::Event::RemoveTab(tab));
        }
    }
}

/// "Connect a provider" in OpenCode's row in Settings.
pub(crate) fn settings_row(s: &State, t: &'static Tokens, entry: &SupportedEntry) -> Option<El> {
    let config = entry.config.as_ref().filter(|c| entry.status == AgentStatus::Ready && is_opencode(&entry.config_id, c))?;
    let id = if s.session.composer.agents.iter().any(|a| a.id == config.id) { config.id.clone() } else { entry.config_id.clone() };
    let line = row().key("opencode-connect").mt(8.0).gap(8.0).items_center().flex_wrap();
    let note = |words: String| text(words).font(TEXT_XS).color(t.colors.muted_foreground).wrap().min_w(0.0).shrink();
    if let Some(advice) = s.opencode_by_hand(&id) {
        return Some(line.child(note(advice).selectable(true)));
    }
    let running = s.opencode_signing_in(&id);
    let button = Button::new(if running { "Signing in…" } else { LABEL })
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .disabled(running)
        .build(t)
        .key(format!("opencode-connect-{}", entry.id))
        .on_press(move |s: &mut State| s.opencode_sign_in(&id, From::Settings));
    Some(line.child(button).child(note("Opens the OpenCode sign-in in a terminal.".into())))
}

#[cfg(test)]
#[path = "opencode_sign_in_tests.rs"]
mod tests;
