//! Settings → Accounts (`provider-section.tsx` with `ProviderSettings.tsx`,
//! `CodexProviderSettings.tsx` and `AntigravityProviderSettings.tsx`): each provider's accounts
//! with their plan and usage, the row menu (make default, sign in, rename, remove), the remove
//! confirm, and the automatic switching opt-in behind its risk warning. The words are
//! `model::settings::accounts`; the dialogs are `settings_accounts_dialogs`. Only names, ids and
//! usage reach this page; nothing here reads or logs a token.

use std::collections::{BTreeMap, BTreeSet};

use model::settings::accounts::{
    self as rules, AccountTone, Meter, Provider, Readiness, UsageTone,
};
use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::{Menu, MenuItem, ToastKind};
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_SEMIBOLD};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::sync::Pending;

pub const PAGE: &str = "provider";
const MENU: &str = "account-menu";
/// `CLAUDE_USAGE_POLL_MS`, in seconds.
pub(crate) const USAGE_POLL: f64 = 300.0;

/// How long to wait before a failed first read is tried again: 5 s, then twice as long
/// each time, up to 5 minutes.
fn retry_wait(failures: u32) -> f64 {
    (5.0 * f64::from(1u32 << failures.saturating_sub(1).min(6))).min(300.0)
}

/// One provider's group: its snapshot, its usage reads, and what is in flight.
#[derive(Default)]
pub struct Group {
    pub snapshot: Option<Value>,
    pub usage: BTreeMap<String, Value>,
    pub loading: bool,
    pub error: Option<String>,
    pub refreshing: bool,
    /// The last usage reads that failed in a row; the rows keep the read before them.
    pub usage_failures: u32,
    /// How many list reads failed in a row with no list to show, and when to try again.
    pub(crate) list_failures: u32,
    pub(crate) list_retry: Option<f64>,
    /// The next timed usage read, while something on screen shows this usage.
    next_usage: Option<f64>,
    pub saving_auto: bool,
    /// Antigravity accounts whose "Check usage" round-trip is in flight.
    pub checking: BTreeSet<String>,
    /// Antigravity usage reads still out when a check of the account finished, by account.
    overtaken: BTreeMap<String, BTreeSet<u64>>,
    /// How many list reads went out.
    pub list_asked: u64,
    /// Chat picks the host applied, as (list reads out at the ack, chat, Account or `None`
    /// for the project): a list asked for before the ack is older than the pick and gets
    /// the pick laid over it.
    pub(crate) acked_chats: Vec<(u64, String, Option<String>)>,
}

impl Group {
    /// Records a chat pick the host applied in the snapshot (`chatAccounts`), now and over
    /// every list reply asked for before it.
    pub(crate) fn ack_chat(&mut self, session: &str, account: Option<String>) {
        self.acked_chats.retain(|(_, s, _)| s != session);
        self.acked_chats
            .push((self.list_asked, session.to_owned(), account));
        self.lay_acked_chats();
    }

    /// Takes usage reads: a read newer than the one held replaces it, so a slow reply never
    /// undoes a push or a check that came after it was asked for.
    fn take_usage(&mut self, reads: impl Iterator<Item = Value>, now_ms: f64) {
        for read in reads {
            let Some(id) = read["accountId"].as_str().map(str::to_owned) else {
                continue;
            };
            let at = |u: &Value| u["checkedAt"].as_f64().unwrap_or(0.0);
            if self.usage.get(&id).is_none_or(|held| at(&read) >= at(held)) {
                self.usage.insert(id, read);
            }
        }
        self.settle_usage(now_ms);
    }

    /// Takes an Antigravity check's reading. Usage reads still out (`out`) went out before it.
    fn take_checked_usage(&mut self, mut read: Value, out: BTreeSet<u64>, now_ms: f64) {
        if let Some(id) = read["accountId"].as_str() {
            self.overtaken.insert(id.to_owned(), out);
        }
        rules::prepare_antigravity_usage(&mut read);
        self.take_usage(std::iter::once(read), now_ms);
    }

    /// The accounts whose check finished after the usage read now answered went out. That
    /// read is the recorded one no longer in `out`.
    fn overtaken_accounts(&mut self, out: &BTreeSet<u64>) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        self.overtaken.retain(|id, calls| {
            let before = calls.len();
            calls.retain(|call| out.contains(call));
            if calls.len() < before {
                ids.insert(id.clone());
            }
            !calls.is_empty()
        });
        ids
    }

    /// Takes an Antigravity usage list. The host forgets a reading at a new sign-in or a
    /// restart and then lists `not_checked` with no time: that replaces the reading held,
    /// unless a check of the account runs or finished after this list was asked for.
    fn take_listed_usage(&mut self, reads: Vec<Value>, overtaken: &BTreeSet<String>, now_ms: f64) {
        for mut read in reads {
            let id = read["accountId"].as_str().unwrap_or_default().to_owned();
            if read["status"] == "not_checked"
                && read["checkedAt"].as_f64().unwrap_or(0.0) == 0.0
                && self.usage.get(&id).is_some_and(|held| held["status"] != "not_checked")
            {
                if self.checking.contains(&id) || overtaken.contains(&id) {
                    log::info!("[antigravity-usage] kept a check newer than the usage list");
                } else {
                    log::info!("[antigravity-usage] the host dropped a reading; dropping it here");
                    self.usage.remove(&id);
                }
            }
            rules::prepare_antigravity_usage(&mut read);
            self.take_usage(std::iter::once(read), now_ms);
        }
        self.settle_usage(now_ms);
    }

    fn settle_usage(&mut self, now_ms: f64) -> bool {
        self.usage.values_mut().fold(false, |any, u| rules::settle_windows(u, now_ms) || any)
    }

    fn lay_acked_chats(&mut self) {
        let Some(snapshot) = self.snapshot.as_mut().and_then(Value::as_object_mut) else {
            return;
        };
        let chats = snapshot.entry("chatAccounts").or_insert_with(|| json!({}));
        let Some(chats) = chats.as_object_mut() else {
            return;
        };
        for (_, session, account) in &self.acked_chats {
            match account {
                Some(id) => {
                    chats.insert(session.clone(), json!(id));
                }
                None => {
                    chats.remove(session);
                }
            }
        }
    }
}

/// The account a row action is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub provider: Provider,
    pub id: String,
    pub name: String,
}

#[derive(Default)]
pub struct AccountsUi {
    pub groups: [Group; 3],
    pub menu: Option<(Provider, String)>,
    pub expanded: BTreeSet<String>,
    pub renaming: Option<Target>,
    pub rename: TextEdit,
    pub rename_error: Option<String>,
    pub rename_busy: bool,
    pub removing: Option<Target>,
    pub remove_busy: bool,
    /// The provider whose automatic switching waits for the risk warning.
    pub risk: Option<Provider>,
    pub add: Option<crate::settings_accounts_dialogs::AddFlow>,
    pub(crate) token_use: crate::settings_token_usage::TokenUse,
    /// A Codex or Antigravity row's own sign-in dialog.
    pub sign_in: Option<AgentSignIn>,
    /// True only while the model settles a failed account sign-in: its refusal
    /// belongs in the sign-in dialog, not the composer's send-failure toast.
    pub auth_rejection: bool,
    pub(crate) sign_ins: crate::settings_accounts_dialogs::SignInBook,
    pub(crate) codex: crate::settings_accounts_dialogs::codex::CodexAccountsUi,
}

/// A Codex or Antigravity sign-in as the user moves through it (`CodexSignInRun`
/// and `AntigravitySignInRun`): the method pick, then the host round-trip.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentSignIn {
    pub target: Target,
    /// The method running; `None` while the user picks one.
    pub method: Option<String>,
    /// The sign-in agent the host spawned, while authenticate runs.
    pub agent_id: Option<String>,
    /// True once the host has spawned the sign-in agent. Antigravity shows
    /// "Starting…" until then (`onStarted` in `signInAntigravityAccount`).
    pub started: bool,
    /// Why the last attempt failed, back at the method pick.
    pub error: Option<String>,
    pub run: crate::settings_accounts_dialogs::Run,
}

impl AgentSignIn {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            method: None,
            agent_id: None,
            started: false,
            error: None,
            run: Default::default(),
        }
    }

    pub fn running(&self) -> bool {
        self.method.is_some()
    }
}

/// What an accounts reply is for.
#[derive(Clone, Debug, PartialEq)]
pub enum AccountsCall {
    /// The provider and the read's number (`Group::list_asked`).
    List(Provider, u64),
    Usage(Provider),
    /// `set_default_*_account` and the follower projects captured before the write.
    Default(Target, Vec<String>),
    AutoSwitch(Provider),
    Rename(Target),
    Remove(Target),
    Add(Provider),
    /// `start_*_account_login` for the target and the attempt's number.
    LoginStart(Target, u64),
    /// `logout_agent` before a new sign-in, for the attempt's number.
    Logout(u64),
    LinkStart(String),
    LinkFinish(String),
    /// `claude_account_login` for an Account id: the browser sign-in on a local host.
    BrowserLogin(String),
    Cancel(String),
    /// `set_project_*_account` from the project window's Save, for the project and the pick's
    /// revision (`ProjectAccountsUi::revision`).
    ProjectChoice(Provider, String, u64),
    /// `check_antigravity_usage` for one account.
    CheckUsage(String),
    /// `list_token_usage`.
    TokenUse,
    Codex(crate::agent_auth::cancel::CodexCall),
}

fn index(p: Provider) -> usize {
    match p {
        Provider::Claude => 0,
        Provider::Codex => 1,
        Provider::Antigravity => 2,
    }
}

/// An account action, as each provider's host request names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    List,
    Usage,
    Default,
    Auto,
    Add,
    Rename,
    Remove,
}

pub(crate) fn kind(p: Provider, act: Act) -> WsRequestType {
    use WsRequestType as W;
    match (p, act) {
        (Provider::Claude, Act::List) => W::ListClaudeAccounts,
        (Provider::Claude, Act::Usage) => W::ListClaudeUsage,
        (Provider::Claude, Act::Default) => W::SetDefaultClaudeAccount,
        (Provider::Claude, Act::Auto) => W::SetClaudeAutoSwitch,
        (Provider::Claude, Act::Add) => W::AddClaudeAccount,
        (Provider::Claude, Act::Rename) => W::RenameClaudeAccount,
        (Provider::Claude, Act::Remove) => W::RemoveClaudeAccount,
        (Provider::Codex, Act::List) => W::ListCodexAccounts,
        (Provider::Codex, Act::Usage) => W::ListCodexUsage,
        (Provider::Codex, Act::Default) => W::SetDefaultCodexAccount,
        (Provider::Codex, Act::Auto) => W::SetCodexAutoSwitch,
        (Provider::Codex, Act::Add) => W::AddCodexAccount,
        (Provider::Codex, Act::Rename) => W::RenameCodexAccount,
        (Provider::Codex, Act::Remove) => W::RemoveCodexAccount,
        (Provider::Antigravity, Act::List) => W::ListAntigravityAccounts,
        (Provider::Antigravity, Act::Usage) => W::ListAntigravityUsage,
        (Provider::Antigravity, Act::Default) => W::SetDefaultAntigravityAccount,
        (Provider::Antigravity, Act::Auto) => W::SetAntigravityAutoSwitch,
        (Provider::Antigravity, Act::Add) => W::AddAntigravityAccount,
        (Provider::Antigravity, Act::Rename) => W::RenameAntigravityAccount,
        (Provider::Antigravity, Act::Remove) => W::RemoveAntigravityAccount,
    }
}

/// `CODEX_SIGN_IN_METHODS` and the Antigravity methods. `offered_sign_in_methods` decides
/// whether `oauth-business` shows.
pub(crate) fn sign_in_methods(p: Provider) -> &'static [(&'static str, &'static str)] {
    match p {
        Provider::Codex => &[
            ("chat-gpt", "Sign in with ChatGPT"),
            ("chat-gpt-device-code", "Use a device code"),
        ],
        Provider::Antigravity => &[
            ("oauth-personal", "Continue with Google"),
            ("oauth-business", "Log in with Gemini Enterprise"),
        ],
        Provider::Claude => &[],
    }
}

pub(crate) fn sign_in_start(p: Provider) -> Option<WsRequestType> {
    match p {
        Provider::Codex => Some(WsRequestType::StartCodexAccountLogin),
        Provider::Antigravity => Some(WsRequestType::StartAntigravityAccountLogin),
        Provider::Claude => None,
    }
}

pub(crate) fn sign_in_config_id(p: Provider) -> &'static str {
    match p {
        Provider::Codex => "acp-registry:codex-acp",
        Provider::Antigravity => "acp-registry:antigravity-acp",
        Provider::Claude => "",
    }
}

impl State {
    /// The Antigravity usage reads still out.
    fn antigravity_usage_out(&self) -> BTreeSet<u64> {
        let asked = Pending::Accounts(AccountsCall::Usage(Provider::Antigravity));
        self.session.sync.pending.iter().filter(|(_, p)| **p == asked).map(|(call, _)| *call).collect()
    }

    pub(crate) fn account_group(&self, p: Provider) -> &Group {
        &self.accounts_ui.groups[index(p)]
    }

    pub(crate) fn account_group_mut(&mut self, p: Provider) -> &mut Group {
        &mut self.accounts_ui.groups[index(p)]
    }

    /// The page opened: every group reads its accounts and usage.
    pub(crate) fn accounts_opened(&mut self) {
        for p in Provider::ALL {
            let unread = self.account_group(p).snapshot.is_none();
            self.account_group_mut(p).loading = unread;
            self.accounts_reload(p);
            self.accounts_usage(p, false);
        }
        self.token_usage_read();
        self.accounts_load_catalog();
    }

    pub(crate) fn accounts_reload(&mut self, p: Provider) {
        let g = self.account_group_mut(p);
        g.list_asked += 1;
        let seq = g.list_asked;
        self.call(
            kind(p, Act::List),
            json!({}),
            Pending::Accounts(AccountsCall::List(p, seq)),
        );
    }

    /// The window leaves for another computer: the lists are that computer's. The ones read here
    /// are read again from the next link (`accounts_link_replaced`), and a late reply stays older.
    pub(crate) fn accounts_left_computer(&mut self) {
        for p in Provider::ALL {
            let g = self.account_group_mut(p);
            *g = Group { loading: g.loading || g.snapshot.is_some(), list_asked: g.list_asked, ..Group::default() };
        }
        // The chips ask for the next one's lists, and no longer wait for a pick on the last one.
        let chips = &mut self.session.composer.account_chips;
        let restarts = std::mem::take(&mut chips.restarts);
        *chips = Default::default();
        chips.restarts = restarts;
    }

    /// The link was replaced: a first account list still on its way went with it.
    pub(crate) fn accounts_link_replaced(&mut self) {
        for p in Provider::ALL {
            let g = self.account_group(p);
            if g.loading && g.snapshot.is_none() {
                self.accounts_reload(p);
            }
        }
    }

    pub(crate) fn accounts_usage(&mut self, p: Provider, force: bool) {
        let next = self.now + USAGE_POLL;
        let g = self.account_group_mut(p);
        g.refreshing = true;
        g.next_usage = Some(next);
        self.call(
            kind(p, Act::Usage),
            json!({ "force": force }),
            Pending::Accounts(AccountsCall::Usage(p)),
        );
    }

    /// `codex_usage_update`: a running Codex agent reported new limits of its Account.
    pub(crate) fn codex_usage_pushed(&mut self, mut payload: Value) {
        let read = std::iter::once(payload["usage"].take());
        self.account_group_mut(Provider::Codex)
            .take_usage(read, crate::ids::now_ms());
    }

    /// One Antigravity account's "Check usage" (`check_antigravity_usage`).
    pub(crate) fn accounts_check_usage(&mut self, id: String) {
        let p = Provider::Antigravity;
        if self.account_group(p).checking.contains(&id) {
            return;
        }
        // Without a saved config the host finds the installed agent itself.
        let mut payload = json!({ "accountId": id });
        if let Ok(config) = self.provider_sign_in_config(p) {
            payload["config"] = config;
        }
        self.account_group_mut(p).checking.insert(id.clone());
        log::info!("[antigravity-usage] check started");
        self.command(
            WsRequestType::CheckAntigravityUsage,
            payload,
            Pending::Accounts(AccountsCall::CheckUsage(id)),
        );
    }

    /// The timed usage reads: of every provider while the Accounts page shows, else of the
    /// providers the open composers run on, and none while the window is hidden (`visible`).
    /// Windows whose reset passed start again. Returns whether one did, and when to wake.
    pub(crate) fn accounts_tick(&mut self, now: f64, visible: bool) -> (bool, Option<f64>) {
        let page = self.overlays.is_open(crate::settings_view::APP) && self.settings_page().id == PAGE;
        let composers = self.composer_providers();
        let shown = if page { Provider::ALL.to_vec() } else { composers.clone() };
        let (mut settled, mut wake) = self.accounts_sign_in_tick(now);
        for p in Provider::ALL {
            // The composers' own tick tries their lists again; the page has the others.
            let retry = self.account_group(p).list_retry.filter(|_| page && !composers.contains(&p));
            if retry.is_some_and(|at| at <= now) {
                self.account_group_mut(p).list_retry = None;
                self.accounts_reload(p);
            } else {
                wake = retry.into_iter().chain(wake).reduce(f64::min);
            }
            if !shown.contains(&p) {
                self.account_group_mut(p).next_usage = None;
                continue;
            }
            if !visible {
                continue;
            }
            let due = *self.account_group_mut(p).next_usage.get_or_insert(now + USAGE_POLL);
            if due <= now {
                self.accounts_usage(p, false);
            }
            let now_ms = crate::ids::now_ms();
            let g = self.account_group_mut(p);
            settled |= g.settle_usage(now_ms);
            let reset = g.usage.values().filter_map(rules::next_reset).map(|at| now + (at - now_ms) / 1000.0);
            wake = reset.chain(g.next_usage).chain(wake).reduce(f64::min);
        }
        (settled, wake)
    }

    /// Projects that follow `p`'s default (no explicit project override) when the default changes.
    fn follower_projects(&self, p: Provider, next_default: &str) -> Vec<String> {
        let Some(snapshot) = self.account_group(p).snapshot.as_ref() else {
            return Vec::new();
        };
        if snapshot["defaultAccountId"].as_str() == Some(next_default) {
            return Vec::new();
        }
        self.session.projects
            .store
            .projects
            .iter()
            .filter(|project| {
                model::settings::project_accounts::saved(Some(snapshot), &project.id).is_none()
            })
            .map(|project| project.id.clone())
            .collect()
    }

    pub(crate) fn accounts_make_default(&mut self, target: Target) {
        self.accounts_ui.menu = None;
        let followers = self.follower_projects(target.provider, &target.id);
        let config_id = model::settings::project_accounts::config_id(target.provider);
        // Before the host write, as Project Settings does: a chat started while
        // setDefault runs must not land on an agent of the old default Account.
        for project_id in &followers {
            self.acp_step(model::acp::Event::RenewAgentCredentials(
                config_id.to_owned(),
                project_id.clone(),
            ));
        }
        log::info!(
            "[settings.Accounts] {} make default ({} follower project{})",
            target.provider.id(),
            followers.len(),
            if followers.len() == 1 { "" } else { "s" }
        );
        self.call(
            kind(target.provider, Act::Default),
            json!({ "accountId": target.id }),
            Pending::Accounts(AccountsCall::Default(target, followers)),
        );
    }

    /// The switch: on asks first through the risk warning; off saves at once.
    pub(crate) fn accounts_auto_switch(&mut self, p: Provider, enabled: bool) {
        if enabled {
            self.accounts_ui.risk = Some(p);
        } else {
            self.accounts_save_auto(p, false);
        }
    }

    /// `closeWarning`.
    pub(crate) fn accounts_risk_closed(&mut self, accepted: bool) {
        let Some(p) = self.accounts_ui.risk.take() else {
            return;
        };
        log::info!(
            "[AccountGroupFooter] [accounts] {} automatic switching risk warning {}",
            p.id(),
            if accepted { "accepted" } else { "cancelled" }
        );
        if accepted {
            self.accounts_save_auto(p, true);
        }
    }

    fn accounts_save_auto(&mut self, p: Provider, enabled: bool) {
        self.account_group_mut(p).saving_auto = true;
        self.call(
            kind(p, Act::Auto),
            json!({ "enabled": enabled }),
            Pending::Accounts(AccountsCall::AutoSwitch(p)),
        );
    }

    pub(crate) fn accounts_open_rename(&mut self, target: Target) {
        self.accounts_ui.menu = None;
        self.accounts_ui.rename = TextEdit::new(&target.name);
        self.accounts_ui.rename_error = None;
        self.accounts_ui.renaming = Some(target);
    }

    pub(crate) fn accounts_submit_rename(&mut self) {
        let Some(target) = self.accounts_ui.renaming.clone() else {
            return;
        };
        let name = self.accounts_ui.rename.text.trim().to_owned();
        if name.is_empty() {
            self.accounts_ui.rename_error = Some("Enter a name.".into());
            return;
        }
        self.accounts_ui.rename_busy = true;
        self.accounts_ui.rename_error = None;
        self.call(
            kind(target.provider, Act::Rename),
            json!({ "accountId": target.id, "name": name }),
            Pending::Accounts(AccountsCall::Rename(target)),
        );
    }

    pub(crate) fn accounts_open_remove(&mut self, target: Target) {
        self.accounts_ui.menu = None;
        self.accounts_ui.removing = Some(target);
    }

    /// `confirmRemove`: only the account the confirm names.
    pub(crate) fn accounts_confirm_remove(&mut self) {
        let Some(target) = self.accounts_ui.removing.clone() else {
            return;
        };
        if self.accounts_ui.remove_busy {
            return;
        }
        log::info!("[settings.Accounts] {} remove", target.provider.id());
        self.accounts_ui.remove_busy = true;
        self.account_removal_begins(&target);
        self.call(
            kind(target.provider, Act::Remove),
            json!({ "accountId": target.id }),
            Pending::Accounts(AccountsCall::Remove(target)),
        );
    }

    pub(crate) fn accounts_answered(
        &mut self,
        call: AccountsCall,
        result: Result<Option<Value>, WsError>,
    ) {
        match call {
            AccountsCall::List(p, seq) => {
                let now = self.now;
                let g = self.account_group_mut(p);
                g.loading = false;
                if matches!(result, Ok(Some(_))) || g.snapshot.is_some() {
                    g.list_failures = 0;
                    g.list_retry = None;
                } else {
                    g.list_failures += 1;
                    g.list_retry = Some(now + retry_wait(g.list_failures));
                }
                match result {
                    Ok(Some(snapshot)) => {
                        g.snapshot = Some(snapshot);
                        // A read asked for after a pick's ack already holds it.
                        g.acked_chats.retain(|(asked, _, _)| *asked >= seq);
                        g.lay_acked_chats();
                        g.error = None;
                        // A followed host switch takes its key first, so the sync below finds
                        // the chat's agent keyed to it.
                        self.limit_listed(p, seq);
                        // A chat's own Account keys its next agent to it.
                        self.sync_own_account_chats();
                        // Only a list that arrived settles a saved pick; a failed read keeps it.
                        self.project_accounts_listed(p, seq);
                        self.accounts_sign_in_listed(p, seq, true);
                    }
                    Ok(None) => {
                        g.error = Some("The host sent no account list".into());
                        self.accounts_sign_in_listed(p, seq, false);
                    }
                    Err(e) => {
                        log::warn!(
                            "[{}Accounts.list] {} account list failed: {}",
                            p.id(),
                            p.name(),
                            e.code
                        );
                        g.error = Some(e.message);
                        self.accounts_sign_in_listed(p, seq, false);
                    }
                }
                self.account_list_settled(p);
            }
            AccountsCall::Usage(p) => {
                let now = self.now;
                let out = if p == Provider::Antigravity { self.antigravity_usage_out() } else { BTreeSet::new() };
                let g = self.account_group_mut(p);
                let overtaken = g.overtaken_accounts(&out);
                g.refreshing = false;
                g.usage_failures = if matches!(result, Ok(Some(_))) { 0 } else { g.usage_failures + 1 };
                // With nothing to show yet, five minutes is too long to wait.
                if g.usage_failures > 0 && g.usage.is_empty() {
                    g.next_usage = Some(now + retry_wait(g.usage_failures));
                }
                match result {
                    Ok(Some(mut reply)) => {
                        let reads = match reply["usage"].take() {
                            Value::Array(reads) => reads,
                            _ => Vec::new(),
                        };
                        // The host listed its accounts when it was asked. One added since then is
                        // in the list held here, and its reading stays.
                        let listed = |id: &str| g.snapshot.as_ref().is_some_and(|s| model::settings::account_chip::find_account(s, id).is_some());
                        g.usage.retain(|id, _| listed(id) || reads.iter().any(|u| u["accountId"] == json!(id)));
                        if p == Provider::Antigravity {
                            g.take_listed_usage(reads, &overtaken, crate::ids::now_ms());
                        } else {
                            g.take_usage(reads.into_iter(), crate::ids::now_ms());
                        }
                    }
                    Ok(None) => log::warn!("[{}Accounts.usage] the host sent no usage", p.id()),
                    Err(e) => log::warn!("[{}Accounts.usage] usage read failed: {}", p.id(), e.code),
                }
            }
            AccountsCall::TokenUse => self.token_usage_answered(result),
            AccountsCall::CheckUsage(id) => {
                self.account_group_mut(Provider::Antigravity)
                    .checking
                    .remove(&id);
                let name = usage::account_name(
                    self.account_group(Provider::Antigravity).snapshot.as_ref(),
                    &id,
                );
                match result {
                    Ok(Some(mut reply)) => {
                        let out = self.antigravity_usage_out();
                        self.account_group_mut(Provider::Antigravity)
                            .take_checked_usage(reply["usage"].take(), out, crate::ids::now_ms());
                    }
                    Ok(None) => {
                        self.toasts.push(
                            self.now,
                            ToastKind::Error,
                            format!("Could not check the usage of {name}"),
                            Some("The host sent no usage."),
                        );
                    }
                    Err(e) => {
                        log::warn!("[antigravityAccounts.checkUsage] check failed: {}", e.code);
                        self.toasts.push(
                            self.now,
                            ToastKind::Error,
                            format!("Could not check the usage of {name}: {}", e.message),
                            None,
                        );
                    }
                }
            }
            AccountsCall::Default(target, followers) => {
                match result {
                    Ok(_) => {
                        log::info!(
                            "[settings.Accounts] {} default changed; restarting chats of {} follower project{}",
                            target.provider.id(),
                            followers.len(),
                            if followers.len() == 1 { "" } else { "s" }
                        );
                        for project_id in &followers {
                            self.apply_project_account(target.provider, project_id);
                        }
                        self.toasts.push(
                            self.now,
                            ToastKind::Success,
                            format!("{} is now the default account", target.name),
                            None,
                        );
                    }
                    Err(e) => {
                        log::warn!(
                            "[settings.Accounts] {} make default failed: {}",
                            target.provider.id(),
                            e.code
                        );
                        self.toasts.push(
                            self.now,
                            ToastKind::Error,
                            "Could not change the default account",
                            Some(&e.message),
                        );
                    }
                };
                self.accounts_reload(target.provider);
            }
            AccountsCall::AutoSwitch(p) => {
                self.account_group_mut(p).saving_auto = false;
                if let Err(e) = result {
                    self.toasts.push(
                        self.now,
                        ToastKind::Error,
                        format!("Could not change automatic switching: {}", e.message),
                        None,
                    );
                }
                self.accounts_reload(p);
            }
            AccountsCall::Rename(target) => {
                self.accounts_ui.rename_busy = false;
                match result {
                    Ok(_) => {
                        self.accounts_ui.renaming = None;
                        self.accounts_reload(target.provider);
                    }
                    Err(e) => self.accounts_ui.rename_error = Some(e.message),
                }
            }
            AccountsCall::Remove(target) => {
                self.accounts_ui.remove_busy = false;
                match result {
                    Ok(reply) => {
                        self.accounts_ui.removing = None;
                        self.account_removed(&target, reply.as_ref());
                        self.accounts_reload(target.provider);
                        self.toasts.push(
                            self.now,
                            ToastKind::Success,
                            format!("{} was removed", target.name),
                            None,
                        );
                    }
                    Err(e) => {
                        self.account_removal_failed(&target);
                        self.toasts.push(
                            self.now,
                            ToastKind::Error,
                            format!("Could not remove {}: {}", target.name, e.message),
                            None,
                        );
                    }
                }
            }
            AccountsCall::ProjectChoice(p, project, revision) => {
                self.project_account_saved_reply(p, &project, revision, result)
            }
            other => self.accounts_add_answered(other, result),
        }
    }

    /// The names of the projects that chose each account, in the projects list's order.
    pub(crate) fn projects_by_account(&self, p: Provider) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let Some(map) = self
            .account_group(p)
            .snapshot
            .as_ref()
            .and_then(|s| s["projectAccounts"].as_object())
        else {
            return out;
        };
        for project in &self.session.projects.store.projects {
            if let Some(account) = map.get(&project.id).and_then(Value::as_str) {
                out.entry(account.to_owned())
                    .or_default()
                    .push(project.name.clone());
            }
        }
        out
    }
}

pub(crate) fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

pub(crate) fn dot(t: &Tokens, tone: AccountTone) -> El {
    let c = &t.colors;
    let fill = match tone {
        AccountTone::Ok => c.success,
        AccountTone::Warning | AccountTone::SignedOut => c.warning,
        AccountTone::Critical => c.destructive,
        AccountTone::Waiting | AccountTone::Unknown => c.muted_foreground.alpha(0.5),
    };
    rune::el()
        .key("dot")
        .w(6.0)
        .h(6.0)
        .radius(3.0)
        .fill(fill)
        .a11y_hidden()
}

pub(crate) fn provider_data(p: Provider) -> ui::agent_icon::AgentIconData {
    let template = match p {
        Provider::Claude => "claude-acp",
        Provider::Codex => "codex-acp",
        Provider::Antigravity => "antigravity-acp",
    };
    ui::agent_icon::AgentIconData {
        agent_id: None,
        template_id: Some(template.to_owned()),
        name: Some(p.name().to_owned()),
        icon: None,
        definition_icon: None,
    }
}

/// `AccountAvatar`.

pub(crate) fn avatar(t: &Tokens, name: &str) -> El {
    let c = &t.colors;
    let letter: String = name
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_default();
    row()
        .key("avatar")
        .w(28.0)
        .h(28.0)
        .radius(14.0)
        .fill(c.muted)
        .border(1.0, c.foreground.alpha(0.1))
        .items_center()
        .justify_center()
        .child(
            text(letter)
                .font(TEXT_XS_SEMIBOLD)
                .color(c.secondary_foreground),
        )
        .a11y_hidden()
}

pub(crate) fn percent_color(t: &Tokens, tone: UsageTone) -> rune::Color {
    match tone {
        UsageTone::Normal => t.colors.foreground,
        UsageTone::Warning => t.colors.warning,
        UsageTone::Critical => t.colors.destructive,
    }
}

/// `UsageBar`: a 4 px track; any use above zero shows a sliver.
pub(crate) fn bar(t: &Tokens, m: &Meter) -> El {
    bar_at(t, m, None)
}

/// [`bar`] with a mark at the share of the window that has passed.
fn bar_at(t: &Tokens, m: &Meter, elapsed: Option<f64>) -> El {
    let c = &t.colors;
    let fill = if m.percent > 0.0 {
        m.percent.clamp(1.5, 100.0)
    } else {
        0.0
    };
    let ink = match rules::usage_tone(m.percent) {
        UsageTone::Normal => c.primary,
        UsageTone::Warning => c.warning,
        UsageTone::Critical => c.destructive,
    };
    let track = row()
        .key("bar")
        .role("progressbar")
        .label(format!("{} usage", m.label))
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(c.muted)
        .child(
            rune::el()
                .key("fill")
                .w_frac(fill as f32 / 100.0)
                .h_full()
                .radius(2.0)
                .fill(ink),
        );
    let Some(elapsed) = elapsed else {
        return track;
    };
    // The mark stands 2 px over and under the track, in the space around it.
    let mark = row()
        .key("pace")
        .w_full()
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .a11y_hidden()
        .child(rune::el().w_frac(elapsed as f32 * 0.995))
        // A gap in the card's own fill on both sides keeps it apart from the bar.
        .child(rune::el().w(4.0).h(8.0).px(1.0).fill(c.card).child(rune::el().w(2.0).h(8.0).radius(1.0).fill(c.muted_foreground)));
    row().w_full().h(8.0).my(-2.0).items_center().child(track).child(mark)
}

/// `MainMeter` and the Codex and Antigravity meters: label, percent, reset, bar.
fn meter(t: &Tokens, key: String, m: &Meter, now: f64) -> El {
    let c = &t.colors;
    let tone = rules::usage_tone(m.percent);
    let label = if tone == UsageTone::Critical {
        format!("{} limit reached", m.label)
    } else {
        m.label.clone()
    };
    let mut line = row()
        .key("line")
        .w_full()
        .gap(6.0)
        .items_center()
        .child(
            text(label)
                .font(TEXT_XS_MEDIUM)
                .color(if tone == UsageTone::Critical {
                    c.destructive
                } else {
                    c.secondary_foreground
                })
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(
            text(format!("{}%", m.percent.round() as i64))
                .font(TEXT_XS_SEMIBOLD)
                .color(percent_color(t, tone)),
        );
    let reset_ms = m
        .resets_at
        .as_deref()
        .and_then(crate::git_history::parse_iso);
    let ahead = tone != UsageTone::Critical && m.ahead_of_pace(now);
    let reset = rules::format_reset(reset_ms, now).map(|reset| if ahead { format!("ahead of pace · {reset}") } else { reset });
    if let Some(reset) = reset {
        line = line.child(
            text(reset)
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .items_stretch()
        .child(line)
        .child(match m.elapsed(now) {
            Some(elapsed) => bar_at(t, m, Some(elapsed)).help(format!("{}% used, {}% of the time has passed", m.percent.round(), (elapsed * 100.0).round())),
            None => bar_at(t, m, None),
        })
}

/// The ⋯ menu (`ClaudeAccountActions` and its Codex and Antigravity twins).
fn actions(
    s: &State,
    t: &'static Tokens,
    target: &Target,
    builtin: bool,
    is_default: bool,
    readiness: Readiness,
    layer: &mut Vec<El>,
) -> El {
    let open = s.accounts_ui.menu.as_ref() == Some(&(target.provider, target.id.clone()));
    let key = (target.provider, target.id.clone());
    let trigger = ui::quiet_icon_button(
        t,
        glyph("MoreHorizontal"),
        format!("Actions for {}", target.name),
        28.0,
        14.0,
    )
    .key("actions")
    .on_press(move |s: &mut State| s.accounts_ui.menu = Some(key.clone()));
    let mut menu = Menu::new(format!("{MENU}-{}-{}", target.provider.id(), target.id))
        .width(176.0)
        .open(open)
        .on_close(|s: &mut State| s.accounts_ui.menu = None);
    if !is_default {
        let tg = target.clone();
        let ready = readiness == Readiness::Ready;
        let mut item = MenuItem::new("Make default")
            .disabled(!ready)
            .on_select(move |s: &mut State| s.accounts_make_default(tg.clone()));
        if !ready {
            item = item.shortcut("Sign in to it first");
        }
        menu = menu.item(item);
    }
    let sign = target.clone();
    menu = menu.item(
        MenuItem::new(if readiness == Readiness::SignedOut {
            "Sign in"
        } else {
            "Sign in again"
        })
        .on_select(move |s: &mut State| {
            s.accounts_ui.menu = None;
            s.accounts_menu_sign_in(sign.clone(), readiness);
        }),
    );
    let rename = target.clone();
    menu = menu.item(
        MenuItem::new("Rename")
            .on_select(move |s: &mut State| s.accounts_open_rename(rename.clone())),
    );
    menu = crate::settings_accounts_dialogs::codex::sign_out_item(menu, target, builtin, readiness);
    if !builtin {
        let remove = target.clone();
        menu = menu.separator().item(
            MenuItem::new("Remove")
                .destructive()
                .on_select(move |s: &mut State| s.accounts_open_remove(remove.clone())),
        );
    }
    menu.build(t, layer, trigger)
}

fn small(t: &Tokens, words: String) -> El {
    text(words)
        .font(TEXT_XS)
        .color(t.colors.muted_foreground)
        .wrap()
}

/// A Claude row's body under its name (`ClaudeAccountRow`).
fn claude_body(
    s: &State,
    t: &'static Tokens,
    target: &Target,
    usage: Option<&Value>,
    tone: AccountTone,
    projects: &[String],
    mut out: El,
) -> El {
    let (id, name) = (target.id.as_str(), target.name.as_str());
    let c = &t.colors;
    let now = crate::editor_host::epoch_ms();
    if tone == AccountTone::Waiting {
        return out.child(small(
            t,
            format!("Finish signing in to {name} in your browser…"),
        ));
    }
    if tone == AccountTone::SignedOut {
        out = out.child(small(
            t,
            "Sign in to use this account and see its limits.".into(),
        ));
        if !projects.is_empty() {
            out = out.child(small(
                t,
                format!("Chats in projects that use {name} cannot start until then."),
            ));
        }
        return out;
    }
    let Some(u) = usage else { return out };
    match u["status"].as_str() {
        Some("error") => {
            return out.child(
                row()
                    .key("usage-error")
                    .gap(6.0)
                    .items_center()
                    .child(small(t, "Usage is not available right now.".into()))
                    .child(
                        Button::new("Try again")
                            .variant(ButtonVariant::Link)
                            .size(ButtonSize::Xs)
                            .build(t)
                            .key("retry-usage")
                            .on_press(|s: &mut State| s.accounts_usage(Provider::Claude, true)),
                    ),
            );
        }
        Some("unavailable" | "signed_out") => {
            let note = rules::claude_usage_note(u).unwrap_or_default();
            return out.child(small(t, note).key("usage-unavailable"));
        }
        _ => {}
    }
    let Some(primary) = rules::claude_primary(Some(u)) else {
        return out.child(small(t, "No usage yet.".into()));
    };
    let expanded = s.accounts_ui.expanded.contains(id);
    let toggle_id = id.to_owned();
    out = out.child(
        meter(t, "main-meter".into(), &primary, now)
            .role("button")
            .focusable(true)
            .label(format!(
                "{} all limits for {name}",
                if expanded { "Hide" } else { "Show" }
            ))
            .on_press(move |s: &mut State| {
                if !s.accounts_ui.expanded.remove(&toggle_id) {
                    s.accounts_ui.expanded.insert(toggle_id.clone());
                }
            }),
    );
    let others = rules::claude_others(Some(u));
    if !others.is_empty() {
        let mut chips = row().key("others").gap(12.0).flex_wrap();
        for (i, o) in others.iter().enumerate() {
            let tone = rules::usage_tone(o.percent);
            let ink = if tone == UsageTone::Normal {
                c.secondary_foreground
            } else {
                percent_color(t, tone)
            };
            chips = chips.child(
                row()
                    .key(format!("other-{i}"))
                    .gap(6.0)
                    .child(
                        text(o.label.clone())
                            .font(TEXT_XS)
                            .color(c.muted_foreground),
                    )
                    .child(
                        text(format!("{}%", o.percent.round() as i64))
                            .font(TEXT_XS_MEDIUM)
                            .color(ink),
                    ),
            );
        }
        out = out.child(chips);
    }
    if expanded {
        let mut detail = col()
            .key("detail")
            .w_full()
            .gap(12.0)
            .pl(38.0)
            .items_stretch();
        for (i, m) in rules::claude_all(Some(u)).iter().enumerate() {
            detail = detail.child(meter(t, format!("detail-{i}"), m, now));
        }
        let mut foot = row().key("detail-foot").gap(16.0).flex_wrap();
        if !projects.is_empty() {
            foot = foot.child(small(t, format!("Used by: {}", projects.join(", "))));
        }
        foot = foot.child(small(
            t,
            rules::format_checked(u["checkedAt"].as_f64().unwrap_or(now), now),
        ));
        out = out.child(detail.child(foot));
    }
    out
}

/// One account row.
fn account_row(
    s: &State,
    t: &'static Tokens,
    p: Provider,
    account: &Value,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let g = s.account_group(p);
    let id = account["id"].as_str().unwrap_or_default().to_owned();
    let name = account["name"].as_str().unwrap_or_default().to_owned();
    let usage = g.usage.get(&id);
    let is_default = g
        .snapshot
        .as_ref()
        .is_some_and(|snap| snap["defaultAccountId"] == json!(id));
    let projects = s.projects_by_account(p).remove(&id).unwrap_or_default();
    let signing = s.accounts_signing_in(&id);
    let readiness = Readiness::of_provider(p, account, usage);
    let (tone, meta) = match p {
        Provider::Claude => rules::claude_status(account, usage, signing, projects.len()),
        _ => rules::other_status(account, usage, &projects),
    };
    let mut title = row().key("title").min_w(0.0).gap(6.0).items_center().child(
        text(name.clone())
            .font(TEXT_XS_MEDIUM)
            .color(c.foreground)
            .single_line()
            .truncate()
            .min_w(0.0),
    );
    if is_default && rules::shows_default_pill(&name) {
        title = title.child(
            text("Default")
                .font(TEXT_XS_MEDIUM)
                .color(c.secondary_foreground)
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(c.muted)
                .key("default-pill"),
        );
    }
    let meta_row = row()
        .key("meta")
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(dot(t, tone))
        .child(
            text(meta)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        );
    let who = col()
        .key("who")
        .min_w(0.0)
        .gap(4.0)
        .child(title)
        .child(meta_row);
    let target = Target {
        provider: p,
        id: id.clone(),
        name: name.clone(),
    };
    let menu = actions(
        s,
        t,
        &target,
        account["builtin"].as_bool() == Some(true),
        is_default,
        readiness,
        layer,
    );
    let line = row()
        .key("line")
        .w_full()
        .gap(10.0)
        .items_center()
        .child(avatar(t, &name))
        .child(who.grow(1.0).min_w(0.0))
        .child(menu);
    let out = col()
        .key(format!("{}-account-{id}", p.id()))
        .w_full()
        .py(14.0)
        .gap(10.0)
        .items_stretch()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border.alpha(0.6))
        .child(line);
    if p == Provider::Claude {
        return claude_body(s, t, &target, usage, tone, &projects, out);
    }
    let now = crate::editor_host::epoch_ms();
    let mut out = rules::meters(p, usage)
        .iter()
        .enumerate()
        .fold(out, |out, (i, m)| {
            out.child(meter(t, format!("meter-{i}"), m, now).pl(38.0))
        });
    if p == Provider::Codex
        && readiness != Readiness::SignedOut
        && let Some(why) = usage.and_then(rules::codex_usage_problem)
    {
        out = out.child(small(t, why).key("usage-problem").pl(38.0));
    }
    if p == Provider::Antigravity
        && let Some(check) = usage::usage_check(
            t,
            &id,
            &name,
            usage,
            readiness,
            g.checking.contains(&id),
            now,
        )
    {
        out = out.child(check);
    }
    out
}

#[path = "settings_accounts_live.rs"]
pub(crate) mod live;

#[path = "settings_accounts_usage.rs"]
mod usage;
pub use usage::page;

#[cfg(test)]
#[path = "settings_accounts_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "settings_accounts_props_tests.rs"]
mod props_tests;
