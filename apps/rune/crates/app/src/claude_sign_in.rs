//! "Sign in" where a Claude start failed because its Account is signed out: on a stopped
//! chat's notice and in the picker's setup step. It opens the Accounts sign-in for that
//! Account over the workspace, and starts the chat or the agent again once signed in.

use model::acp::types::SessionStatus;
use model::selector::PrepareError;
use model::settings::account_chip::{self as chip, CLAUDE_CONFIG_ID};
use model::settings::accounts::Provider;
use rune::El;
use serde_json::Value;
use theme::Tokens;
use ui::composer::selector::{AuthMethodView, SignInView};

use crate::State;
use crate::composer::{Draft, Host};
use crate::settings_accounts::Target;

/// Which Account a signed-out refusal is about.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SignedOut {
    /// The built-in Account.
    Builtin,
    Named(String),
    /// The refusal does not say.
    Unnamed,
}

const CODE: &str = "claude_account_signed_out";
/// How many refusals are remembered.
const REMEMBERED: usize = 32;

/// Reads a refusal `prepare_managed_launch` gave. The model keeps its words and drops the
/// code, so `coded` says the host sent these words with `claude_account_signed_out`. The
/// words only pick the Account. A profile that `CLAUDE_CONFIG_DIR` in the project env names
/// is no Account here.
pub(crate) fn signed_out(error: &str, coded: bool) -> Option<SignedOut> {
    if error.contains("CLAUDE_CONFIG_DIR") {
        return None;
    }
    if error.contains("Claude Code CLI is not signed in") {
        return Some(SignedOut::Builtin);
    }
    if let Some((_, rest)) = error.split_once("Claude account \"")
        && let Some((name, _)) = rest.split_once("\" is not signed in")
    {
        return Some(SignedOut::Named(name.to_owned()));
    }
    (coded || error.contains("ACP_CLAUDE_ACCOUNT_SIGNED_OUT")).then_some(SignedOut::Unnamed)
}

/// The Account to sign in to: the one the refusal names, else the one the chat resolves to.
fn target(snapshot: &Value, which: &SignedOut, project: &str, session: Option<&str>) -> Option<Target> {
    let accounts = snapshot.get("accounts").and_then(Value::as_array)?;
    let resolved = chip::account_for(snapshot, project, session).and_then(|id| chip::find_account(snapshot, &id));
    let fits = |a: &&Value| match which {
        SignedOut::Builtin => a.get("builtin").and_then(Value::as_bool) == Some(true),
        SignedOut::Named(name) => a.get("name").and_then(Value::as_str) == Some(name.as_str()),
        SignedOut::Unnamed => true,
    };
    let account = resolved.filter(fits).or_else(|| accounts.iter().find(fits)).or(resolved)?;
    let id = account.get("id").and_then(Value::as_str)?;
    let name = account.get("name").and_then(Value::as_str).unwrap_or(id);
    Some(Target { provider: Provider::Claude, id: id.to_owned(), name: name.to_owned() })
}

/// Where the sign-in was asked for.
#[derive(Clone, Debug, PartialEq)]
enum From {
    Chat(String),
    Picker(Host),
}

#[derive(Default)]
pub(crate) struct SignIn {
    /// The words of the refusals the host sent with the signed-out code.
    refusals: Vec<String>,
    /// Pressed before the account list came.
    waiting: Option<(From, SignedOut)>,
    /// The sign-in that runs, and its Account.
    running: Option<(From, String)>,
}

impl State {
    pub(crate) fn note_claude_signed_out(&mut self, error: &troupe_protocol::ws::WsError) {
        let refusals = &mut self.session.composer.account_chips.lifecycle.sign_in.refusals;
        if error.code != CODE || error.message.is_empty() || refusals.contains(&error.message) {
            return;
        }
        if refusals.len() == REMEMBERED {
            refusals.remove(0);
        }
        refusals.push(error.message.clone());
    }

    fn read_signed_out(&self, error: &str) -> Option<SignedOut> {
        let refusals = &self.session.composer.account_chips.lifecycle.sign_in.refusals;
        signed_out(error, refusals.iter().any(|words| error.contains(words.as_str())))
    }

    /// The signed-out refusal a stopped chat shows.
    pub(crate) fn claude_signed_out(&self, session: &str) -> Option<SignedOut> {
        let acp = &self.session.chat.acp;
        let chat = acp.sessions.get(session)?;
        if !matches!(chat.status, SessionStatus::Closed | SessionStatus::Error) {
            return None;
        }
        self.read_signed_out(chat.last_error.as_ref()?.as_deref()?)
    }

    fn picker_signed_out(&self, config: &str, cwd: &str) -> Option<SignedOut> {
        if config != CLAUDE_CONFIG_ID {
            return None;
        }
        let error = PrepareError::from_value(&self.session.chat.acp.prepare_status(config, cwd).error?)?;
        error.is_auth().then(|| self.read_signed_out(&error.detail)).flatten()
    }

    pub(crate) fn claude_sign_in_chat(&mut self, session: &str) {
        if let Some(which) = self.claude_signed_out(session) {
            self.claude_sign_in(From::Chat(session.to_owned()), which);
        }
    }

    /// A press on the picker's Sign in. False when the method is another one.
    pub(crate) fn claude_sign_in_picker(&mut self, host: &Host, config: &str, method: &str) -> bool {
        if method != ui::composer::selector::ACCOUNT_SIGN_IN {
            return false;
        }
        let cwd = self.selector_ctx(host).cwd;
        let Some(which) = self.picker_signed_out(config, &cwd) else { return false };
        // The dialog takes the picker's place.
        self.composer_agent_menu(host, false);
        if self.overlays.is_open(crate::model_sheet::MODEL_SHEET) {
            self.close_model_sheet();
        }
        self.claude_sign_in(From::Picker(host.clone()), which);
        true
    }

    /// The picker's sign-in step when no agent started because the Account is signed out.
    pub(crate) fn claude_sign_in_view<'a>(&self, config: &str, name: &str, cwd: &str, draft: &'a Draft) -> Option<SignInView<'a>> {
        self.picker_signed_out(config, cwd)?;
        Some(SignInView {
            config_id: config.to_owned(),
            agent_name: name.to_owned(),
            methods: vec![AuthMethodView {
                id: ui::composer::selector::ACCOUNT_SIGN_IN.to_owned(),
                name: "Sign in".to_owned(),
                description: None,
                kind: ui::composer::selector::ACCOUNT_KIND.to_owned(),
            }],
            signing_in_method: None,
            cancellable: false,
            api_key_edit: &draft.selector_api_key,
            gateway_url_edit: &draft.selector_gateway_url,
            gateway_key_edit: &draft.selector_gateway_key,
            factory_open: false,
            factory_saving: false,
            factory_key_edit: &draft.factory_key,
        })
    }

    fn claude_sign_in(&mut self, from: From, which: SignedOut) {
        log::info!("[claude-sign-in] sign-in asked for from a signed-out start");
        if self.account_group(Provider::Claude).snapshot.is_none() {
            self.session.composer.account_chips.lifecycle.sign_in.waiting = Some((from, which));
            return self.ensure_account_list(Provider::Claude);
        }
        self.open_claude_sign_in(from, &which);
    }

    pub(super) fn claude_sign_in_listed(&mut self) {
        if let Some((from, which)) = self.session.composer.account_chips.lifecycle.sign_in.waiting.take() {
            self.open_claude_sign_in(from, &which);
        }
    }

    fn open_claude_sign_in(&mut self, from: From, which: &SignedOut) {
        let (project, session) = match &from {
            From::Chat(id) => (self.session.chat.acp.session_project_id(id).unwrap_or_default().to_owned(), Some(id.as_str())),
            // The picker starts its agent on the Project's Account.
            From::Picker(host) => (self.project_of(host).unwrap_or_default(), None),
        };
        let found = self.account_group(Provider::Claude).snapshot.as_ref().and_then(|s| target(s, which, &project, session));
        let Some(found) = found else {
            log::warn!("[claude-sign-in] no account to sign in to; opening the Accounts settings");
            return self.open_settings(Some(crate::settings_accounts::PAGE));
        };
        self.session.composer.account_chips.lifecycle.sign_in.running = Some((from, found.id.clone()));
        self.accounts_sign_in(found);
    }

    /// `account` signed in: what waited for it starts again.
    pub(crate) fn claude_signed_in(&mut self, account: &str) {
        let sign_in = &mut self.session.composer.account_chips.lifecycle.sign_in;
        let Some((from, _)) = sign_in.running.take_if(|(_, id)| id == account) else { return };
        log::info!("[claude-sign-in] signed in; starting again");
        self.accounts_ui.add = None;
        match from {
            From::Chat(id) if self.session.chat.acp.is_failed_launch(&id) => self.retry_failed_launch(&id),
            From::Chat(id) => {
                self.session.chat.reader.dismissed_error.remove(&id);
                self.resume_stopped_chat(&id);
            }
            From::Picker(host) => self.selector_setup_prepare(&host, CLAUDE_CONFIG_ID, true),
        }
    }
}

/// The sign-in dialog over the workspace. Settings draws its own.
pub(crate) fn dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if s.session.composer.account_chips.lifecycle.sign_in.running.is_none() || s.accounts_ui.add.is_none() {
        return;
    }
    let in_settings = s.overlays.is_open(crate::settings_view::APP) && s.settings_page().id == crate::settings_accounts::PAGE;
    if in_settings || s.overlays.is_open(crate::project_settings::PROJECT) {
        return;
    }
    crate::settings_accounts_dialogs::dialogs(s, t, layer);
}
