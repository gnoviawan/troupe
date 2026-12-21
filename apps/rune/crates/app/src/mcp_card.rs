//! `McpInstallCard`: an agent's `mcp_install` request, docked where the composer was. The card
//! shows the consent review once the host planned the launch, the form the server needs, and
//! the outcome; Decline, "Review command" and Install answer the request (`answerMcpInstall`),
//! and an installed OAuth server offers Sign in. Secret values stay in the card until Install:
//! they never reach the model's request, the log or the result.

use std::collections::BTreeMap;

use model::acp::Event;
use model::settings::mcp_install::{Control, Field, initial_values, missing, split_values};
use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::mcp_install_view::{FormKey, install_form, review};

/// What the user typed into one request's card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardForm {
    /// The switch and choice answers, and the starting text of each field.
    pub values: BTreeMap<String, String>,
    /// The text of each text-like field.
    pub edits: BTreeMap<String, TextEdit>,
    pub errors: BTreeMap<String, String>,
    pub choice_open: Option<String>,
    /// Sign in was pressed before the registry listed the installed server: a re-read is
    /// running and the sign-in finishes when it answers.
    sign_in_after_read: bool,
    /// The launch the host planned and the plain answers it was planned from: Install shows
    /// only while the answers still match what was reviewed.
    baseline: Option<(String, String)>,
}

/// Which answer the card sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Decline,
    Preview,
    Approve,
}

impl Decision {
    fn wire(self) -> &'static str {
        match self {
            Self::Decline => "decline",
            Self::Preview => "preview",
            Self::Approve => "approve",
        }
    }
}

fn fields_of(install: &Value) -> Vec<Field> {
    serde_json::from_value(install.pointer("/form/fields").cloned().unwrap_or(json!([]))).unwrap_or_default()
}

fn digest_of(install: &Value) -> Option<String> {
    install.get("launchDigest").and_then(Value::as_str).filter(|d| !d.is_empty()).map(str::to_owned)
}

impl CardForm {
    fn new(fields: &[Field]) -> Self {
        let values = initial_values(fields);
        let edits = values.iter().map(|(id, v)| (id.clone(), TextEdit::new(v))).collect();
        Self { values, edits, ..Self::default() }
    }

    /// Every answer, the typed text over the starting values.
    fn answers(&self, fields: &[Field]) -> BTreeMap<String, String> {
        let mut values = self.values.clone();
        for f in fields {
            if !matches!(f.control(), Control::Boolean | Control::Choice)
                && let Some(edit) = self.edits.get(&f.id)
            {
                values.insert(f.id.clone(), edit.text.clone());
            }
        }
        values
    }

    fn inputs_json(&self, fields: &[Field]) -> String {
        serde_json::to_string(&split_values(fields, &self.answers(fields)).0).unwrap_or_default()
    }

    /// The answers still match the reviewed launch.
    fn reviewed(&self, fields: &[Field]) -> bool {
        self.baseline.as_ref().is_some_and(|(_, inputs)| *inputs == self.inputs_json(fields))
    }
}

impl State {
    /// The chat's oldest install request waiting (`pendingMcpInstall`).
    pub(crate) fn pending_mcp_install(&self, session_id: &str) -> Option<&Value> {
        self.session.chat.acp.pending_mcp_installs.values().find(|v| v.get("sessionId").and_then(Value::as_str) == Some(session_id))
    }

    /// Keeps a form per waiting request, and its reviewed baseline: a newly planned launch
    /// takes the answers it was planned from; a request without one has none.
    pub(crate) fn mcp_cards_sync(&mut self) {
        let pending = &self.session.chat.acp.pending_mcp_installs;
        let cards = &mut self.session.chat.mcp_cards;
        cards.retain(|id, _| pending.contains_key(id));
        for (id, install) in pending {
            let fields = fields_of(install);
            let card = cards.entry(id.clone()).or_insert_with(|| CardForm::new(&fields));
            match digest_of(install) {
                None => card.baseline = None,
                Some(digest) if card.baseline.as_ref().is_none_or(|(seen, _)| *seen != digest) => {
                    card.baseline = Some((digest, card.inputs_json(&fields)));
                }
                Some(_) => {}
            }
        }
        // A Sign in that found the installed server missing asked for a registry re-read. Once
        // the read (or the re-read queued behind the one in flight) answers, finish the sign-in.
        if !self.session.chat.acp.mcp_read_pending {
            let waiting: Vec<String> = self
                .session.chat
                .mcp_cards
                .iter()
                .filter(|(_, card)| card.sign_in_after_read)
                .map(|(id, _)| id.clone())
                .collect();
            // Every flag goes before the first settlement: settling one connects, which steps
            // the model and re-enters this sync, and the rest must not be settled twice.
            for id in &waiting {
                if let Some(card) = self.session.chat.mcp_cards.get_mut(id) {
                    card.sign_in_after_read = false;
                }
            }
            for id in waiting {
                self.mcp_card_sign_in_settled(&id);
            }
        }
    }

    /// `send`: required blanks say so; otherwise the decision goes with the answers it needs.
    pub(crate) fn mcp_card_send(&mut self, request_id: &str, decision: Decision) {
        let Some(install) = self.session.chat.acp.pending_mcp_installs.get(request_id).cloned() else { return };
        let fields = fields_of(&install);
        let Some(card) = self.session.chat.mcp_cards.get_mut(request_id) else { return };
        let answers = card.answers(&fields);
        let required: Vec<Field> = match decision {
            Decision::Decline => Vec::new(),
            Decision::Preview => fields.iter().filter(|f| !f.is_secret).cloned().collect(),
            Decision::Approve => fields.clone(),
        };
        let blanks = missing(&required, &answers);
        if !blanks.is_empty() {
            card.errors = blanks;
            return;
        }
        let (inputs, secrets) = split_values(&fields, &answers);
        let approve = decision == Decision::Approve;
        let field = |key: &str| if approve { install.get(key).cloned() } else { Some(Value::Null) };
        self.acp_step(Event::AnswerMcpInstall(
            request_id.to_owned(),
            decision.wire().to_owned(),
            Some(Value::Object(inputs)),
            approve.then_some(Value::Object(secrets)),
            field("planId"),
            field("launchDigest"),
        ));
    }

    /// `signIn`: connect the installed server; one the registry does not list yet is asked
    /// for again first, as React awaits `loadMcpServers`.
    pub(crate) fn mcp_card_sign_in(&mut self, request_id: &str) {
        let Some(install) = self.session.chat.acp.pending_mcp_installs.get(request_id).cloned() else { return };
        let Some(server_id) = install.pointer("/result/serverId").and_then(Value::as_str).map(str::to_owned) else { return };
        if self.mcp_flag(&self.session.chat.acp.mcp_oauth_connecting, &server_id) {
            return;
        }
        if !self.session.chat.acp.mcp_servers.iter().any(|s| s.get("id").and_then(Value::as_str) == Some(server_id.as_str())) {
            log::warn!("[chat.McpInstallCard] mcp install sign-in waits for the registry to list the installed server");
            if let Some(card) = self.session.chat.mcp_cards.get_mut(request_id) {
                card.sign_in_after_read = true;
            }
            // A read in flight leaves this to run after it (`mcp_reread`), and the card's sync
            // finishes the sign-in once the list answers.
            self.acp_step(Event::LoadMcpServers(Vec::new()));
            return;
        }
        // A list that picked the server up while the read was out settles this press here; the
        // re-read must not connect a second time (or after a cancelled OAuth).
        if let Some(card) = self.session.chat.mcp_cards.get_mut(request_id) {
            card.sign_in_after_read = false;
        }
        self.mcp_card_connect(&install, &server_id);
    }

    /// `connect(targetProjectId, serverId)` for the card's installed server.
    fn mcp_card_connect(&mut self, install: &Value, server_id: &str) {
        let session = install.get("sessionId").and_then(Value::as_str).unwrap_or_default();
        let project = self.session.chat.acp.session_project_id(session).map(str::to_owned).unwrap_or_else(|| self.mcp_project());
        self.acp_step(Event::ConnectMcpOAuth(project, server_id.to_owned()));
    }

    /// The re-read a Sign in asked for has answered: connect when the registry lists the server
    /// now, else say so with React's wording.
    fn mcp_card_sign_in_settled(&mut self, request_id: &str) {
        let Some(install) = self.session.chat.acp.pending_mcp_installs.get(request_id).cloned() else { return };
        let Some(server_id) = install.pointer("/result/serverId").and_then(Value::as_str).map(str::to_owned) else { return };
        if self.mcp_flag(&self.session.chat.acp.mcp_oauth_connecting, &server_id) {
            return;
        }
        if self.session.chat.acp.mcp_servers.iter().any(|s| s.get("id").and_then(Value::as_str) == Some(server_id.as_str())) {
            self.mcp_card_connect(&install, &server_id);
            return;
        }
        log::warn!("[chat.McpInstallCard] mcp install sign-in aborted: installed server not yet in registry");
        self.toasts.push(self.now, ui::overlay::ToastKind::Error, "Could not find the installed server yet. Open Settings to connect.", None);
    }

    fn mcp_card(&mut self, request_id: &str) -> &mut CardForm {
        self.session.chat.mcp_cards.entry(request_id.to_owned()).or_default()
    }

    // The install form's field state, for the catalog dialog or a card.

    pub(crate) fn form_edit(&mut self, form: &FormKey, id: &str) -> &mut TextEdit {
        match form {
            FormKey::Catalog => self.mcp_ui.install.edits.entry(id.to_owned()).or_default(),
            FormKey::Card(request) => self.mcp_card(request).edits.entry(id.to_owned()).or_default(),
        }
    }

    pub(crate) fn form_edit_ref(&self, form: &FormKey, id: &str) -> Option<&TextEdit> {
        match form {
            FormKey::Catalog => self.mcp_ui.install.edits.get(id),
            FormKey::Card(request) => self.session.chat.mcp_cards.get(request)?.edits.get(id),
        }
    }

    pub(crate) fn form_pick(&mut self, form: &FormKey, id: &str, value: &str) {
        match form {
            FormKey::Catalog => self.install_pick(id, value),
            FormKey::Card(request) => {
                let card = self.mcp_card(request);
                card.values.insert(id.to_owned(), value.to_owned());
                card.errors.remove(id);
                if let Some(edit) = card.edits.get_mut(id) {
                    edit.replace_text(value);
                }
            }
        }
    }

    pub(crate) fn form_typed(&mut self, form: &FormKey, id: &str) {
        match form {
            FormKey::Catalog => self.install_typed(id),
            FormKey::Card(request) => {
                self.mcp_card(request).errors.remove(id);
            }
        }
    }

    pub(crate) fn form_choice(&mut self, form: &FormKey, open: Option<String>) {
        match form {
            FormKey::Catalog => self.mcp_ui.install.choice_open = open,
            FormKey::Card(request) => self.mcp_card(request).choice_open = open,
        }
    }

    pub(crate) fn form_choice_open(&self, form: &FormKey) -> Option<&str> {
        match form {
            FormKey::Catalog => self.mcp_ui.install.choice_open.as_deref(),
            FormKey::Card(request) => self.session.chat.mcp_cards.get(request)?.choice_open.as_deref(),
        }
    }
}

fn card_button(t: &Tokens, key: String, label: &str, outline: bool, disabled: bool, phone: bool, press: impl Fn(&mut State) + 'static) -> El {
    let b = Button::new(label).size(if phone { ButtonSize::Touch } else { ButtonSize::Sm }).disabled(disabled);
    let b = if outline { b.variant(ButtonVariant::Outline) } else { b };
    b.build(t).key(key).on_press(press)
}

/// The install card for `install`, docked where the chat's composer was; choice menus go to
/// `menus`.
pub(crate) fn card(s: &State, t: &'static Tokens, install: &Value, phone: bool, menus: &mut Vec<El>) -> El {
    let c = &t.colors;
    let str_of = |key: &str| install.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let request = str_of("requestId");
    let name = str_of("name");
    let title = str_of("title");
    let fields = fields_of(install);
    let empty = CardForm::default();
    let form = s.session.chat.mcp_cards.get(&request).unwrap_or(&empty);
    let saving = install.get("saving").and_then(Value::as_bool).unwrap_or(false);
    let consent = install.get("consent").filter(|v| v.is_object());
    let result = install.get("result").filter(|v| v.is_object());
    // The phone floor: 12 and 14 px text read at 15/24 (`docs/design/typography.md`).
    let body_font = if phone { TEXT_TOUCH } else { TEXT_XS };

    let heading = col()
        .key("mcp-install-heading")
        .w_full()
        .gap(2.0)
        .child(
            text(if !title.is_empty() && title != name { title.clone() } else { "Install MCP server".to_owned() })
                .font(body_font)
                .color(c.muted_foreground),
        )
        .child(text(name.clone()).font(if phone { TEXT_TOUCH_MEDIUM } else { TEXT_SM_MEDIUM }).color(c.foreground).role("heading"));
    let mut body = col().key("mcp-install-body").w_full().gap(12.0).px(16.0).py(16.0).items_stretch().child(heading);
    if let Some(consent) = consent {
        body = body.child(review(t, consent, install.get("launchDigest").and_then(Value::as_str).unwrap_or_default()));
    }
    if !fields.is_empty() && result.is_none() {
        let answers = form.answers(&fields);
        body = body.child(install_form(s, t, &FormKey::Card(request.clone()), &fields, &answers, &form.errors, saving, menus));
    }
    if let Some(error) = install.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
        body = body.child(text(error.to_owned()).font(body_font).color(c.destructive).wrap().key("mcp-install-error"));
    }
    if let Some(result) = result {
        let outcome = result.get("outcome").and_then(Value::as_str).unwrap_or_default();
        let said = match outcome {
            "installed" => format!("{name} is installed."),
            "already_exists" => format!("{} is already installed.", result.get("name").and_then(Value::as_str).unwrap_or(&name)),
            _ => "Nothing was saved.".to_owned(),
        };
        let mut steps = col().key("mcp-install-steps").w_full().gap(4.0);
        for step in result.get("nextSteps").and_then(Value::as_array).into_iter().flatten() {
            let message = step.get("message").and_then(Value::as_str).unwrap_or_default().to_owned();
            steps = steps.child(text(message).font(body_font).color(c.muted_foreground).wrap());
        }
        body = body.child(
            col()
                .key("mcp-install-result")
                .w_full()
                .gap(8.0)
                .child(text(said).font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground).wrap())
                .child(steps),
        );
    }

    let mut footer = row()
        .key("mcp-install-actions")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .items_center()
        .flex_wrap()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.6))
        .child(rune::el().grow(1.0));
    match result {
        Some(result) => {
            let server = result.get("serverId").and_then(Value::as_str).filter(|id| !id.is_empty());
            let oauth = result.get("oauth").is_some_and(|v| v.as_bool() == Some(true) || v.is_object());
            if let (true, Some(server)) = (oauth, server) {
                let acp = &s.session.chat.acp;
                let connecting = s.mcp_flag(&acp.mcp_oauth_connecting, server);
                let signed_in = s.mcp_flag(&acp.mcp_oauth_connected, server)
                    && acp.mcp_probe_status.get(server).and_then(Value::as_str) != Some("authRequired");
                if signed_in {
                    footer = footer.child(text("Signed in").font(if phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM }).color(c.muted_foreground));
                } else {
                    let id = request.clone();
                    footer = footer.child(card_button(t, format!("mcp-install-sign-in-{request}"), if connecting { "Signing in…" } else { "Sign in" }, false, connecting, phone, move |s: &mut State| s.mcp_card_sign_in(&id)));
                }
            }
            let id = request.clone();
            footer = footer.child(card_button(t, format!("mcp-install-dismiss-{request}"), "Dismiss", true, false, phone, move |s: &mut State| s.acp_step(Event::DismissMcpInstall(id.clone()))));
        }
        None => {
            let decline = request.clone();
            footer = footer.child(card_button(t, format!("mcp-install-decline-{request}"), "Decline", true, saving, phone, move |s: &mut State| s.mcp_card_send(&decline, Decision::Decline)));
            let id = request.clone();
            footer = if consent.is_some() && form.reviewed(&fields) {
                footer.child(card_button(t, format!("mcp-install-approve-{request}"), if saving { "Installing…" } else { "Install" }, false, saving, phone, move |s: &mut State| s.mcp_card_send(&id, Decision::Approve)))
            } else {
                footer.child(card_button(t, format!("mcp-install-review-{request}"), "Review command", false, saving, phone, move |s: &mut State| s.mcp_card_send(&id, Decision::Preview)))
            };
        }
    }
    let panel = col()
        .key(format!("mcp-install-card-{request}"))
        .role("dialog")
        .label(name)
        .w_full()
        .child(col().w_full().max_h(480.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body))
        .child(footer)
        .radius(16.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.card);
    ui::paint::shadows(panel, &t.shadows.prompt_panel_shadow)
}
