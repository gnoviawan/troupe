//! First run on the web client: the server setup gate and wizard (`ServerSetupGate`,
//! `ServerSetupWizard`, `RestartingScreen`), the web access token gate (`web-auth-gate.ts`,
//! `WebTokenGateScreen`) and the first-run onboarding gate (`onboarding-gate.ts`). The web entry
//! probes `/health` before it opens `/ws`: a server in setup mode shows the wizard, a server
//! that refuses this client's token shows the token gate, and only then does the link start.
//! The desktop app has no setup mode and no token gate, so its gates stay off.
//!
//! The token is never logged. The boundary logs name the step, the host and port, and whether
//! a token was issued.

use client::Config;
use client::http::{HttpError, HttpRequest, Method};
use model::privacy::StepOutcome;
use model::setup::{self, Answers, AuthGate, Decision, Facts, HostRead, Submit, Writes};
use rune::{TextEdit, Waker};
use serde_json::{Value, json};

use crate::State;

/// The setup gate (`WebSetupGateStatus`); `Off` on the desktop app and in tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gate {
    #[default]
    Off,
    Checking,
    Setup,
    Ok,
}

/// What an HTTP reply answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// `GET /health` at boot (setup mode, write admission).
    Health,
    /// `GET /setup/status`: the wizard's defaults.
    Status,
    Validate,
    Apply,
    /// `GET /projects` with a token: the boot probe, or a submitted token's check.
    Projects { submitted: bool },
    /// The restarted server answered its new `/health`.
    Restarted,
}

/// A wizard answer the server took: where it comes back, and the token it issued.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub host: String,
    pub port: u16,
    pub token: Option<String>,
}

/// Total `/health` attempts before the setup gate opens anyway.
const MAX_PROBES: u32 = 5;
/// The restart handoff's first poll, its interval and when it offers the link.
const RESTART_FIRST_S: f64 = 0.5;
const RESTART_EVERY_S: f64 = 0.75;
const RESTART_SLOW_S: f64 = 30.0;

#[derive(Default)]
pub struct Wizard {
    pub answers: Option<Answers>,
    pub port: TextEdit,
    pub sessions_dir: TextEdit,
    pub projects_file: TextEdit,
    pub interval: TextEdit,
    pub load_error: bool,
    pub config_error: Option<String>,
    pub errors: std::collections::BTreeMap<String, String>,
    pub form_error: Option<String>,
    pub submitting: bool,
    pub advanced: bool,
    /// The two telemetry questions, sent with the apply alone.
    pub privacy: model::privacy::Answers,
    pub applied: Option<Applied>,
    /// The answers passed the dry run and the last card, "Open Troupe from your phone", shows
    /// (#2840 D15); it decides remote writes in place of the old switch.
    pub phone_card: bool,
    /// The card's Set up: the new origin opens "Set up remote access" (`#setup=remote-access`).
    pub open_remote_setup: bool,
    pub slow: bool,
    /// When the restart handoff polls next, and when it began.
    poll_at: Option<f64>,
    began: f64,
}

#[derive(Default)]
pub struct FirstRun {
    pub gate: Gate,
    pub auth: AuthGate,
    /// The "Turned off by your administrator" gate's Try again (`policy_off`).
    pub policy_off: model::setup::policy_off::PolicyOff,
    pub token: TextEdit,
    pub token_error: Option<Submit>,
    /// "Sign in with GitHub" was pressed on the token screen: its failure shows there.
    pub sign_in_pressed: bool,
    pub submitting: bool,
    pub wizard: Wizard,
    pub writes: Writes,
    pub remote_policy: Option<String>,
    /// `/health` says this is a standalone troupe-server. The About card and
    /// the web tool strip both use it to offer pairing.
    pub standalone_server: bool,
    /// The onboarding decision once it stopped being pending (`useOnboardingGate`'s latch).
    pub latched: Option<Decision>,
    pub step: usize,
    pub landing: bool,
    /// The agent config the agents step picked, by id.
    pub agent: Option<String>,
    /// The project the project step picked: one created from its new project modal.
    pub project: Option<String>,
    /// The welcome screen's Crew path, and the suggestions Crew's empty Today opens.
    pub crew: crate::crew::first_run::CrewRun,
    /// The agents step's catalog read, toggle and row runs.
    pub agents_step: crate::first_run_agents::AgentsStep,
    /// The projects there were when the step opened the modal; a new one becomes the pick.
    known_projects: Option<Vec<String>>,
    probes: u32,
    retry_at: Option<f64>,
    /// This boot's one-time setup token (`?setup=`), for `/setup/*` only.
    setup_token: Option<String>,
    /// A submitted token waiting for its check.
    pending_token: Option<String>,
    pub(crate) config: Option<Config>,
    /// This page's origin on web (`location.origin`); `None` natively. A base URL equal to it
    /// is a server opened directly, not a saved host switched to.
    pub(crate) page_origin: Option<String>,
    /// The host id the last `/health` reply named, if any.
    pub(crate) health_host_id: Option<String>,
    /// The direct-origin open already ran this boot (`first_run_direct`): a refusal from the
    /// opened host shows the screen again instead of opening it in a loop.
    pub(crate) direct_opened: bool,
    /// The direct-origin screen's decision was logged once.
    pub(crate) direct_logged: bool,
    /// When the token screen next re-reads the Troupe Connect fleet (`first_run_fleet`).
    pub(crate) token_fleet_refresh_at: Option<f64>,
    /// The config the startup link was opened with, so a policy retry does not replace it.
    pub(crate) connected_config: Option<Config>,
    /// Startup timed out and opened the shell, or a policy-off gate lifted; later health replies
    /// are recovery probes that update write admission without routing the app.
    pub(crate) recovering: bool,
    /// The policy-off gate came up over a submitted token check: the retry checks that token,
    /// so its UNAUTHORIZED is the entered token being wrong.
    pub(crate) policy_token_held: bool,
    waker: Option<Waker>,
    inbox: Inbox,
    /// Every request sent, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(Ask, HttpRequest)>,
    #[cfg(test)]
    pub(crate) connect_attempts: usize,
}

type Reply = (Ask, Result<Value, HttpError>);

#[cfg(target_arch = "wasm32")]
type Inbox = std::rc::Rc<std::cell::RefCell<Vec<Reply>>>;
#[cfg(not(target_arch = "wasm32"))]
type Inbox = std::sync::Arc<std::sync::Mutex<Vec<Reply>>>;

fn field_error(errors: &Value) -> std::collections::BTreeMap<String, String> {
    errors
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|m| (k.clone(), m.to_owned()))).collect())
        .unwrap_or_default()
}

fn number_text(value: Option<f64>) -> String {
    value.map_or(String::new(), |v| format!("{v}"))
}

impl State {
    /// The web entry's boot: probe `/health` before the link starts.
    pub(crate) fn first_run_start(&mut self, mut config: Config, wake: Waker) {
        // The router took a `#token=` landing off the URL at launch.
        if let Some(token) = self.session.chat_route.landing_token.take() {
            log::info!("[first-run] took the access token from the landing link");
            page::save_token(&token);
            config.token = Some(token);
        }
        let f = &mut self.first_run;
        f.setup_token = page::setup_token();
        f.page_origin = crate::first_run_direct::page_origin();
        f.config = Some(config);
        f.waker = Some(wake);
        f.gate = Gate::Checking;
        f.auth = AuthGate::Checking;
        f.probes = 0;
        f.retry_at = None;
        f.recovering = false;
        f.policy_token_held = false;
        self.first_run_send(Ask::Health, HttpRequest::get("/health"));
    }

    pub(crate) fn first_run_send(&mut self, ask: Ask, request: HttpRequest) {
        let token = match &ask {
            Ask::Status | Ask::Validate | Ask::Apply => self.first_run.setup_token.clone(),
            Ask::Projects { submitted: true } => self.first_run.pending_token.clone(),
            _ => self.first_run.config.as_ref().and_then(|c| c.token.clone()),
        };
        let mut config = self.first_run.config.clone().unwrap_or_else(|| Config {
            base_url: self.session.server.clone(),
            token: None,
            device_id: self.session.device_id.clone(),
            client_instance_id: String::new(),
            seed: 0,
            expected_host_id: None,
            host_local: None,
            device: None,
        });
        config.token = token;
        if let Ask::Restarted = ask {
            config.base_url = request.path.clone();
        }
        #[cfg(test)]
        self.first_run.sent.push((ask.clone(), request.clone()));
        page::send(self.first_run.inbox.clone(), self.first_run.waker.clone(), config, ask, request);
    }

    /// Queues `result` as the reply to `ask`, as a finished request does; the next poll drains it.
    #[cfg(test)]
    pub(crate) fn first_run_queue_reply(&self, ask: Ask, result: Result<Value, HttpError>) {
        self.first_run.inbox.lock().unwrap().push((ask, result));
    }

    /// Ask `/health` again. The tool-strip QR uses this while remote policy is still unknown.
    pub(crate) fn request_health(&mut self) {
        self.first_run_send(Ask::Health, HttpRequest::get("/health"));
    }

    /// Runs the replies that came back and the timers that fell due: whether the page may have
    /// changed, so it needs a redraw (#3349), and the next wake.
    pub(crate) fn first_run_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let replies: Vec<Reply> = page::drain(&self.first_run.inbox);
        let mut changed = !replies.is_empty();
        for (ask, result) in replies {
            self.first_run_replied(ask, result);
        }
        if self.first_run.retry_at.is_some_and(|at| now >= at) {
            self.first_run.retry_at = None;
            self.first_run_send(Ask::Health, HttpRequest::get("/health"));
        }
        let w = &mut self.first_run.wizard;
        if let (Some(at), Some(applied)) = (w.poll_at, w.applied.clone())
            && now >= at
        {
            if w.began == 0.0 {
                w.began = now;
            }
            let slow = now - w.began >= RESTART_SLOW_S;
            changed |= slow != w.slow;
            w.slow = slow;
            w.poll_at = Some(now + RESTART_EVERY_S);
            let origin = setup::restart_origin(&applied.host, applied.port, &page::host());
            self.first_run_send(Ask::Restarted, HttpRequest::get(&origin));
        }
        // A live link the host refused for its token or a dead pairing/device credential:
        // the token screen comes back (#907, #2381).
        if self.first_run.gate != Gate::Off
            && matches!(self.first_run.auth, AuthGate::Ok | AuthGate::NetworkError)
            && matches!(
                &self.session.status,
                client::link::Status::Halted { code, .. }
                    if code.eq_ignore_ascii_case("unauthorized")
                        || code == "AUTH_INVALID_SECRET"
                        || code == "DEVICE_AUTH_UNAVAILABLE"
                        || code == "HOST_KEY_CHANGED"
                        || matches!(
                            client::device::device_refusal_kind(code),
                            Some(
                                client::device::RefusalKind::RePair
                                    | client::device::RefusalKind::Revoked
                            )
                        )
            )
        {
            log::warn!("[first-run] the server refused this client's credentials; showing the token screen");
            self.first_run.auth = AuthGate::Unauthorized;
            changed = true;
        }
        changed |= self.policy_off_halted();
        changed |= self.onboarding_latch();
        changed |= self.onboarding_pick_created();
        changed |= self.crew_hire_next();
        changed |= self.crew_ai_goes_on();
        let next = [self.first_run.retry_at, self.first_run.wizard.poll_at].into_iter().flatten().reduce(f64::min);
        (changed, next)
    }

    /// A `#token=` the URL landed on mid-session (the router took it off the URL): keep it,
    /// and check it if the token screen is up.
    pub(crate) fn first_run_url_token(&mut self, token: String) {
        log::info!("[first-run] took an access token from the URL");
        page::save_token(&token);
        if let Some(config) = self.first_run.config.as_mut() {
            config.token = Some(token.clone());
        }
        if self.first_run.auth == AuthGate::Unauthorized {
            self.first_run.token.replace_text(&token);
            self.submit_token();
        }
    }

    pub(crate) fn first_run_replied(&mut self, ask: Ask, result: Result<Value, HttpError>) {
        match ask {
            Ask::Health => self.health_replied(result),
            Ask::Status => self.status_replied(result),
            Ask::Validate => self.validate_replied(result),
            Ask::Apply => self.apply_replied(result),
            Ask::Projects { submitted } => self.projects_replied(submitted, result),
            Ask::Restarted => {
                if result.is_ok()
                    && let Some(applied) = self.first_run.wizard.applied.clone()
                {
                    self.first_run.wizard.poll_at = None;
                    let url = setup::restart_landing_url(&applied.host, applied.port, applied.token.as_deref(), &page::host(), &page::path());
                    let url = crate::remote_access_setup::landing_url(url, self.first_run.wizard.open_remote_setup);
                    log::info!("[first-run] the server is back on {}:{}; going there", applied.host, applied.port);
                    page::go(&url);
                }
            }
        }
    }

    fn set_write_admission(&mut self, writes: Writes) {
        self.first_run.writes = writes;
        self.refresh_connect_link();
        self.device_trust_reconcile();
    }

    /// React's resolved-policy coercion: unresolved and unrestricted answers stay as entered;
    /// any other confirmed policy disables remote writes, and off also binds loopback.
    pub(crate) fn coerce_remote_policy_answers(&mut self) {
        let policy = self.first_run.remote_policy.as_deref();
        if matches!(policy, None | Some("unresolved" | "unrestricted")) {
            return;
        }
        if let Some(answers) = self.first_run.wizard.answers.as_mut() {
            if policy == Some("off") {
                answers.set_host(setup::LOOPBACK);
            }
            answers.allow_remote_writes = false;
        }
    }

    fn health_replied(&mut self, result: Result<Value, HttpError>) {
        match result {
            Ok(body) => {
                self.first_run.health_host_id =
                    body.get("hostId").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_owned);
                if let Some(id) = self.first_run.health_host_id.as_deref().filter(|_| self.first_run_is_direct()) {
                    crate::remote_hosts::note_page_host(id);
                }
                if body["status"] == json!("ok") {
                    self.first_run.remote_policy = match body.get("remotePolicy").and_then(Value::as_str) {
                        Some("off") => Some("off".into()),
                        Some("view-only") => Some("view-only".into()),
                        Some("unrestricted") | None => Some("unrestricted".into()),
                        Some(_) => Some("unresolved".into()),
                    };
                } else {
                    self.first_run.remote_policy = None;
                }
                self.first_run.standalone_server =
                    body["status"] == json!("ok") && body["standaloneServer"] == json!(true);
                self.coerce_remote_policy_answers();
                // `set_write_admission` reconciles device trust once both inputs are in.
                let writes = if body["status"] == json!("ok") && body["allowRemoteWrites"] == json!(true) {
                    Writes::Admitted
                } else {
                    Writes::Refused
                };
                self.set_write_admission(writes);
                if !self.first_run.recovering {
                    if body["setupRequired"] == json!(true) {
                        log::info!("[first-run] /health reports setupRequired; showing the server setup wizard");
                        self.first_run.gate = Gate::Setup;
                        self.load_wizard();
                    } else {
                        self.first_run.gate = Gate::Ok;
                        // A credential counts only for the host `/health` named: one for another
                        // host cannot sign this host's challenge (DEVICE_AUTH_UNAVAILABLE).
                        let host_id = self.first_run.health_host_id.clone();
                        let has_device_auth = self
                            .first_run
                            .config
                            .as_ref()
                            .and_then(|c| c.device.as_ref())
                            .is_some_and(|d| {
                                // No host id: no browser can hold a credential for an
                                // identity that does not exist yet.
                                d.has_pairing() || host_id.as_deref().is_some_and(|id| d.has_stored_credential_for(id))
                            });
                        if has_device_auth {
                            self.first_run.auth = AuthGate::Ok;
                            self.first_run_connect();
                        } else {
                            self.first_run_send(Ask::Projects { submitted: false }, HttpRequest::get("/projects"));
                        }
                    }
                }
            }
            Err(e) => {
                self.first_run.probes += 1;
                let probes = self.first_run.probes;
                if probes >= MAX_PROBES {
                    log::warn!("[first-run] /health failed {} times; opening the app ({e})", probes);
                    self.first_run.retry_at = Some(self.now + 30.0);
                    if probes > MAX_PROBES {
                        return;
                    }
                    self.first_run.gate = Gate::Ok;
                    self.first_run.recovering = true;
                    self.set_write_admission(Writes::TimedOut);
                    self.first_run_send(Ask::Projects { submitted: false }, HttpRequest::get("/projects"));
                } else {
                    let delay = (2.0 * 2f64.powi(probes as i32 - 1)).min(16.0);
                    log::warn!("[first-run] /health failed (attempt {}/{MAX_PROBES}); retrying in {delay} s: {e}", probes);
                    self.first_run.retry_at = Some(self.now + delay);
                }
            }
        }
    }

    fn projects_replied(&mut self, submitted: bool, result: Result<Value, HttpError>) {
        if !submitted && self.first_run.policy_off.checking {
            return self.policy_off_replied(result);
        }
        let refused = match &result {
            Ok(_) => Ok(()),
            Err(HttpError::Refused { code, .. }) => Err(Some(code.as_str())),
            Err(_) => Err(None),
        };
        let verdict = setup::auth_verdict(refused);
        let f = &mut self.first_run;
        if submitted {
            f.submitting = false;
            match verdict {
                AuthGate::Ok => {
                    log::info!("[first-run] the server accepted the entered token");
                    if let (Some(config), Some(token)) = (f.config.as_mut(), f.pending_token.take()) {
                        config.token = Some(token);
                    }
                    f.token_error = None;
                    f.auth = AuthGate::Ok;
                    self.first_run_connect();
                }
                AuthGate::Unauthorized => {
                    log::info!("[first-run] the server refused the entered token");
                    f.token_error = Some(Submit::Invalid);
                }
                AuthGate::PolicyOff => {
                    // The policy refused before the token was judged: Try again probes with
                    // it, so the user does not have to enter it again once access returns. A
                    // wrong token then comes back to the token screen as UNAUTHORIZED.
                    if let (Some(config), Some(token)) = (f.config.as_mut(), f.pending_token.take()) {
                        config.token = Some(token);
                        f.policy_token_held = true;
                    }
                    self.policy_off_flag("the token check");
                }
                _ => f.token_error = Some(Submit::Unreachable),
            }
            return;
        }
        f.auth = verdict;
        match verdict {
            AuthGate::PolicyOff => self.policy_off_flag("the boot probe"),
            AuthGate::Unauthorized => {
                log::info!("[first-run] the server refused the boot probe; showing the token screen");
                self.first_run_token_gate_fleet();
                self.first_run_direct_open();
            }
            _ => {
                if verdict == AuthGate::NetworkError {
                    log::info!("[first-run] the boot probe failed; connecting anyway");
                    self.host_switcher.offline_reconnecting = false;
                }
                self.first_run_connect();
            }
        }
    }

    /// Whether the startup link for this exact config is already live or trying to connect.
    fn first_run_link_active(&self, config: &Config) -> bool {
        self.first_run.connected_config.as_ref() == Some(config)
            && self.session.host.is_some()
            && matches!(
                self.session.status,
                client::link::Status::Connecting | client::link::Status::Live | client::link::Status::Reconnecting { .. }
            )
    }

    /// The saved computer the page was opened for. The address alone can name another one: every
    /// computer on a relay has the relay's address. `None` on a page that its own computer serves.
    fn opened_computer(&self, config: &Config) -> Option<String> {
        if self.first_run_is_direct() {
            return None;
        }
        let id = config.expected_host_id.as_ref().unwrap_or(&self.host_switcher.active_host_id);
        self.remote_hosts.get(id, crate::ids::now_ms() as u64).map(|host| host.id)
    }

    /// Starts the link with the token the gates settled on.
    pub(crate) fn first_run_connect(&mut self) {
        let (Some(config), Some(wake)) = (self.first_run.config.clone(), self.first_run.waker.clone()) else {
            return;
        };
        if self.first_run_link_active(&config) {
            log::info!("[first-run] the startup link is already connecting; keeping it");
            return;
        }
        self.first_run.connected_config = Some(config.clone());
        #[cfg(test)]
        {
            self.first_run.connect_attempts += 1;
        }
        // The last link's race may have moved it, and it decides which credentials HTTP carries.
        self.session.server = config.base_url.clone();
        let race = self.route_race_config_for(self.opened_computer(&config).as_deref(), &config);
        self.connect_links(config, wake, race, true);
    }

    /// The token form's Continue (`handleSubmit`). The token is kept as the `#token=` link keeps
    /// it, then checked against a gated route.
    pub(crate) fn submit_token(&mut self) {
        if self.first_run.submitting {
            return;
        }
        let token = self.first_run.token.text.trim().to_owned();
        if token.is_empty() {
            self.first_run.token_error = Some(Submit::Empty);
            return;
        }
        page::save_token(&token);
        let f = &mut self.first_run;
        f.token_error = None;
        f.sign_in_pressed = false;
        f.submitting = true;
        f.pending_token = Some(token);
        self.first_run_send(Ask::Projects { submitted: true }, HttpRequest::get("/projects"));
    }

    /// The wizard's load and its Try again.
    pub(crate) fn load_wizard(&mut self) {
        let w = &mut self.first_run.wizard;
        w.load_error = false;
        w.answers = None;
        self.first_run_send(Ask::Status, HttpRequest::get("/setup/status"));
    }

    fn status_replied(&mut self, result: Result<Value, HttpError>) {
        let parsed = result.ok().and_then(|data| {
            let answers = serde_json::from_value::<Answers>(data["defaults"].clone()).ok()?;
            Some((answers, data["configError"].as_str().map(str::to_owned)))
        });
        match parsed {
            Some((answers, config_error)) => {
                let answers = answers.normalized();
                {
                    let w = &mut self.first_run.wizard;
                    w.port = TextEdit::new(&number_text(answers.port));
                    w.sessions_dir = TextEdit::new(&answers.sessions_dir);
                    w.projects_file = TextEdit::new(&answers.projects_file);
                    w.interval = TextEdit::new(&number_text(answers.update_interval_secs));
                    w.config_error = config_error;
                    w.answers = Some(answers);
                }
                self.coerce_remote_policy_answers();
            }
            None => {
                log::warn!("[first-run] setup answer load failed");
                self.first_run.wizard.load_error = true;
            }
        }
    }

    /// The answers with what the text fields hold.
    pub(crate) fn wizard_answers(&self) -> Option<Answers> {
        let w = &self.first_run.wizard;
        let mut a = w.answers.clone()?;
        a.port = w.port.text.trim().parse::<f64>().ok();
        a.sessions_dir = w.sessions_dir.text.clone();
        a.projects_file = w.projects_file.text.clone();
        a.update_interval_secs = w.interval.text.trim().parse::<f64>().ok();
        Some(a)
    }

    /// A field changed: its error and the form's go.
    pub(crate) fn wizard_edited(&mut self, field: &str) {
        let w = &mut self.first_run.wizard;
        w.errors.remove(field);
        w.form_error = None;
    }

    pub(crate) fn wizard_set_host(&mut self, value: &str) {
        if !self.remote_controls_allowed() { return; }
        if let Some(a) = self.first_run.wizard.answers.as_mut() {
            a.set_host(value);
        }
        self.wizard_edited("host");
        self.wizard_edited("allowRemoteWrites");
    }

    pub(crate) fn wizard_set_channel(&mut self, value: &str) {
        if let Some(a) = self.first_run.wizard.answers.as_mut() {
            a.update_channel = (value != "none").then(|| value.to_owned());
        }
        self.wizard_edited("updateChannel");
    }

    /// Start Troupe (`handleSubmit`): the port check here, then the server's dry run. First run
    /// decides writes on its last card; until then devices view only.
    pub(crate) fn submit_wizard(&mut self) {
        if self.first_run.wizard.submitting {
            return;
        }
        let Some(mut answers) = self.wizard_answers() else { return };
        answers.allow_remote_writes = false;
        let w = &mut self.first_run.wizard;
        w.form_error = None;
        if let Some(error) = answers.port_error() {
            w.errors.insert("port".into(), error.into());
            return;
        }
        w.submitting = true;
        let body = answers.to_request();
        self.first_run_send(Ask::Validate, HttpRequest { method: Method::Post, path: "/setup/validate".into(), body: Some(body), command_id: None });
    }

    fn validate_replied(&mut self, result: Result<Value, HttpError>) {
        let w = &mut self.first_run.wizard;
        match result {
            Err(_) => {
                w.submitting = false;
                w.form_error = Some("Could not reach the server. Check the connection and try again.".into());
            }
            Ok(verdict) if verdict["ok"] != json!(true) => {
                w.submitting = false;
                w.errors = field_error(&verdict["fieldErrors"]);
            }
            Ok(_) => {
                // First run ends on "Open Troupe from your phone" unless the administrator
                // turned remote access off.
                if self.first_run.remote_policy.as_deref() != Some("off") {
                    w.submitting = false;
                    w.phone_card = true;
                    log::info!("[first-run] the answers passed the dry run; showing Open Troupe from your phone");
                    return;
                }
                self.first_run_apply(false);
            }
        }
    }

    /// Apply the answers (`applyAnswers`). `writes` is the last card's Set up; CLI parity keeps
    /// remote writes off on a loopback bind and under a policy that refuses them.
    pub(crate) fn first_run_apply(&mut self, writes: bool) {
        let Some(mut answers) = self.wizard_answers() else { return };
        // A confirmed policy other than unrestricted locks writes off (`submittable`).
        let locked = !matches!(self.first_run.remote_policy.as_deref(), None | Some("unresolved" | "unrestricted"));
        answers.allow_remote_writes = writes && answers.host == setup::ALL && !locked;
        self.first_run.wizard.submitting = true;
        self.first_run.wizard.form_error = None;
        let mut body = answers.to_request();
        body["privacy"] = self.first_run.wizard.privacy.setup_body();
        self.first_run_send(Ask::Apply, HttpRequest { method: Method::Post, path: "/setup/apply".into(), body: Some(body), command_id: None });
    }

    pub(crate) fn apply_replied(&mut self, result: Result<Value, HttpError>) {
        let now = self.now;
        let w = &mut self.first_run.wizard;
        w.submitting = false;
        match result {
            Err(e) => {
                let message = match &e {
                    HttpError::Refused { code, message, .. } => {
                        log::warn!("[first-run] setup apply failed (code {code})");
                        message.clone()
                    }
                    other => {
                        log::warn!("[first-run] setup apply failed ({other})");
                        String::new()
                    }
                };
                w.form_error = Some(if message.is_empty() { "The server rejected these settings. Try again.".into() } else { message });
                // A refused apply goes back to the form with its errors.
                w.phone_card = false;
            }
            Ok(reply) if reply["ok"] == json!(false) => {
                w.errors = field_error(&reply["fieldErrors"]);
                w.phone_card = false;
            }
            Ok(reply) => {
                let applied = Applied {
                    host: reply["host"].as_str().unwrap_or(setup::LOOPBACK).to_owned(),
                    port: reply["port"].as_u64().map_or(8080, |p| p as u16),
                    token: reply["webAuthToken"].as_str().map(str::to_owned),
                };
                log::info!(
                    "[first-run] server setup applied; restarting on {}:{} (web auth token {})",
                    applied.host,
                    applied.port,
                    if applied.token.is_some() { "issued" } else { "not issued" }
                );
                w.applied = Some(applied);
                w.poll_at = Some(now + RESTART_FIRST_S);
                w.began = 0.0;
            }
        }
    }

    /// The facts the onboarding gate reads (`useOnboardingGate`).
    pub(crate) fn onboarding_facts(&self) -> Facts {
        let host_read = match self.settings.host_read {
            model::settings::HostRead::Pending => HostRead::Pending,
            model::settings::HostRead::Found => HostRead::Found,
            model::settings::HostRead::Missing => HostRead::Missing,
            model::settings::HostRead::Failed => HostRead::Failed,
        };
        let writes = if self.first_run.gate == Gate::Off { Writes::Admitted } else { self.first_run.writes };
        Facts {
            host_read,
            completed_at: self.settings.get("onboardingCompletedAt").as_str().map(str::to_owned),
            projects_loaded: self.session.projects.store.is_loaded,
            project_count: self.session.projects.store.projects.len(),
            writes,
        }
    }

    /// Whether the decision latched now.
    fn onboarding_latch(&mut self) -> bool {
        if self.first_run.latched.is_none() && self.session.status == client::link::Status::Live {
            let live = setup::decide(&self.onboarding_facts());
            if live != Decision::Pending {
                log::info!("[onboarding] first run {}", if live == Decision::Show { "shows" } else { "skipped" });
                self.first_run.latched = Some(live);
                return true;
            }
        }
        false
    }

    /// Whether the first-run onboarding replaces the shell.
    pub(crate) fn onboarding_shown(&self) -> bool {
        self.first_run.latched == Some(Decision::Show)
    }

    pub(crate) fn onboarding_step(&mut self, step: usize) {
        self.first_run.step = step.min(setup::STEPS.len() - 1);
        log::info!("[onboarding] Step {} ({})", self.first_run.step + 1, setup::STEPS[self.first_run.step]);
        match self.first_run.step {
            setup::AGENTS_STEP => self.onboarding_agents_opened(),
            setup::PRIVACY_STEP => self.privacy_step_opened(),
            _ => {}
        }
    }

    /// The project step's two choices open the new project modal over onboarding.
    pub(crate) fn onboarding_new_project(&mut self) {
        self.first_run.known_projects = Some(self.session.projects.store.projects.iter().map(|p| p.id.clone()).collect());
        self.overlays.open(crate::rail::NEW_PROJECT);
    }

    /// A project the modal created shows up in the registry: it is the step's pick.
    /// Whether one did now.
    fn onboarding_pick_created(&mut self) -> bool {
        let Some(known) = &self.first_run.known_projects else { return false };
        if let Some(new) = self.session.projects.store.projects.iter().find(|p| !known.contains(&p.id)) {
            log::info!("[onboarding] Project created");
            self.first_run.project = Some(new.id.clone());
            self.first_run.known_projects = None;
            return true;
        }
        false
    }

    /// The project step's Skip or Continue (`landOnboarding`): record completion, leave, land.
    pub(crate) fn finish_onboarding(&mut self, project_id: Option<String>) {
        if self.first_run.landing {
            return;
        }
        self.first_run.landing = true;
        self.leave_onboarding_step(StepOutcome::picked(project_id.is_some()));
        if self.onboarding_land_agent() {
            // `landOnboarding` awaits the pick's save before it leaves; Skip and Continue stay off.
            self.first_run.agents_step.land_after_save = Some(project_id);
            return;
        }
        self.complete_onboarding(project_id);
    }

    /// Records completion, leaves onboarding and opens the landing.
    pub(crate) fn complete_onboarding(&mut self, project_id: Option<String>) {
        self.set_setting("onboardingCompletedAt", json!(model::snapshots::iso(crate::editor_host::epoch_ms())));
        self.first_run.latched = Some(Decision::Skip);
        let landing = setup::landing(self.first_run.agent.as_deref(), project_id.as_deref());
        log::info!("[onboarding] Completed: landing={landing:?} agent={}", self.first_run.agent.as_deref().unwrap_or("none"));
        // `landOnboarding`: a project lands on its New chat launcher, an agent without one on the
        // quick chat launcher. Neither starts an agent before Send (#2052).
        match landing {
            setup::Landing::Launcher { project_id } => self.open_new_chat(Some(&project_id), None, "onboarding"),
            setup::Landing::QuickChat => self.open_new_quick_chat("onboarding"),
            setup::Landing::Workspace => {}
        }
    }
}

/// The page the web client runs in: its URL, its storage and its navigation.
#[cfg(target_arch = "wasm32")]
mod page {
    use super::{Ask, Config, HttpRequest, Inbox, Reply, Waker};

    const TOKEN_KEY: &str = "termul.webAuthToken";

    fn window() -> Option<web_sys::Window> {
        web_sys::window()
    }

    /// This boot's `?setup=` token. A `#token=` landing is the router's (`chat_route.rs`).
    pub fn setup_token() -> Option<String> {
        let search = window()?.location().search().unwrap_or_default();
        search
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("setup="))
            .map(|v| js_sys::decode_uri_component(v).ok().and_then(|s| s.as_string()).unwrap_or_else(|| v.to_owned()))
            .filter(|v| !v.is_empty())
    }

    pub fn save_token(token: &str) {
        let saved = window().and_then(|w| w.local_storage().ok().flatten()).is_some_and(|s| s.set_item(TOKEN_KEY, token).is_ok());
        if !saved {
            log::warn!("[first-run] could not keep the access token in this browser");
        }
    }

    pub fn host() -> String {
        window().and_then(|w| w.location().hostname().ok()).unwrap_or_default()
    }

    pub fn path() -> String {
        window().and_then(|w| w.location().pathname().ok()).unwrap_or_else(|| "/".into())
    }

    pub fn go(url: &str) {
        if let Some(w) = window() {
            let _ = w.location().assign(url);
        }
    }

    pub fn send(inbox: Inbox, wake: Option<Waker>, config: Config, ask: Ask, request: HttpRequest) {
        wasm_bindgen_futures::spawn_local(async move {
            let result = match ask {
                // `/health` is not a Troupe body; the restart poll is cross-origin, so any
                // answer at all means the server is up.
                Ask::Health => client::web::http_get_bytes(&config, "/health")
                    .await
                    .and_then(|b| serde_json::from_slice(&b).map_err(|e| client::http::HttpError::Network(e.to_string()))),
                Ask::Restarted => ping(&format!("{}/health", config.base_url)).await,
                _ => client::web::http_send(&config, &request).await,
            };
            inbox.borrow_mut().push((ask, result));
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    async fn ping(url: &str) -> Result<serde_json::Value, client::http::HttpError> {
        use wasm_bindgen::JsCast;
        let failed = |e: wasm_bindgen::JsValue| client::http::HttpError::Network(format!("{e:?}"));
        let init = web_sys::RequestInit::new();
        init.set_mode(web_sys::RequestMode::NoCors);
        let request = web_sys::Request::new_with_str_and_init(url, &init).map_err(failed)?;
        let window = window().ok_or_else(|| client::http::HttpError::Network("no window".into()))?;
        let reply = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request)).await.map_err(failed)?;
        reply.dyn_into::<web_sys::Response>().map_err(failed)?;
        Ok(serde_json::Value::Null)
    }

    pub fn drain(inbox: &Inbox) -> Vec<Reply> {
        std::mem::take(&mut *inbox.borrow_mut())
    }
}

/// The desktop app and the tests: no page. Requests wait in the inbox's sender list.
#[cfg(not(target_arch = "wasm32"))]
mod page {
    use super::{Ask, Config, HttpRequest, Inbox, Reply, Waker};

    pub fn setup_token() -> Option<String> {
        None
    }

    pub fn save_token(_: &str) {}

    pub fn host() -> String {
        String::new()
    }

    pub fn path() -> String {
        "/".into()
    }

    pub fn go(url: &str) {
        log::info!("[first-run] would go to {}", url.split('#').next().unwrap_or_default());
    }

    pub fn send(_: Inbox, _: Option<Waker>, _: Config, _: Ask, _: HttpRequest) {}

    pub fn drain(inbox: &Inbox) -> Vec<Reply> {
        inbox.lock().map(|mut i| std::mem::take(&mut *i)).unwrap_or_default()
    }
}
