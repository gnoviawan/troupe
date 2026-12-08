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
use ui::type_::sans;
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
    serde_json::from_value(
        install
            .pointer("/form/fields")
            .cloned()
            .unwrap_or(json!([])),
    )
    .unwrap_or_default()
}

fn digest_of(install: &Value) -> Option<String> {
    install
        .get("launchDigest")
        .and_then(Value::as_str)
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
}

impl CardForm {
    fn new(fields: &[Field]) -> Self {
        let values = initial_values(fields);
        let edits = values
            .iter()
            .map(|(id, v)| (id.clone(), TextEdit::new(v)))
            .collect();
        Self {
            values,
            edits,
            ..Self::default()
        }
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
        self.baseline
            .as_ref()
            .is_some_and(|(_, inputs)| *inputs == self.inputs_json(fields))
    }
}

impl State {
    /// The chat's oldest install request waiting (`pendingMcpInstall`).
    pub(crate) fn pending_mcp_install(&self, session_id: &str) -> Option<&Value> {
        self.chat
            .acp
            .pending_mcp_installs
            .values()
            .find(|v| v.get("sessionId").and_then(Value::as_str) == Some(session_id))
    }

    /// Keeps a form per waiting request, and its reviewed baseline: a newly planned launch
    /// takes the answers it was planned from; a request without one has none.
    pub(crate) fn mcp_cards_sync(&mut self) {
        let pending = &self.chat.acp.pending_mcp_installs;
        let cards = &mut self.chat.mcp_cards;
        cards.retain(|id, _| pending.contains_key(id));
        for (id, install) in pending {
            let fields = fields_of(install);
            let card = cards
                .entry(id.clone())
                .or_insert_with(|| CardForm::new(&fields));
            match digest_of(install) {
                None => card.baseline = None,
                Some(digest)
                    if card
                        .baseline
                        .as_ref()
                        .is_none_or(|(seen, _)| *seen != digest) =>
                {
                    card.baseline = Some((digest, card.inputs_json(&fields)));
                }
                Some(_) => {}
            }
        }
    }

    /// `send`: required blanks say so; otherwise the decision goes with the answers it needs.
    pub(crate) fn mcp_card_send(&mut self, request_id: &str, decision: Decision) {
        let Some(install) = self.chat.acp.pending_mcp_installs.get(request_id).cloned() else {
            return;
        };
        let fields = fields_of(&install);
        let Some(card) = self.chat.mcp_cards.get_mut(request_id) else {
            return;
        };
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
        let field = |key: &str| {
            if approve {
                install.get(key).cloned()
            } else {
                Some(Value::Null)
            }
        };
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
    /// for again first.
    pub(crate) fn mcp_card_sign_in(&mut self, request_id: &str) {
        let Some(install) = self.chat.acp.pending_mcp_installs.get(request_id) else {
            return;
        };
        let Some(server_id) = install
            .pointer("/result/serverId")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        if self.mcp_flag(&self.chat.acp.mcp_oauth_connecting, &server_id) {
            return;
        }
        let session = install
            .get("sessionId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let project = self
            .chat
            .acp
            .session_project_id(session)
            .map(str::to_owned)
            .unwrap_or_else(|| self.mcp_project());
        if !self
            .chat
            .acp
            .mcp_servers
            .iter()
            .any(|s| s.get("id").and_then(Value::as_str) == Some(server_id.as_str()))
        {
            log::warn!(
                "[chat.McpInstallCard] mcp install sign-in aborted: installed server not yet in registry"
            );
            self.acp_step(Event::LoadMcpServers(Vec::new()));
            self.toasts.push(
                self.now,
                ui::overlay::ToastKind::Error,
                "Could not find the installed server yet. Open Settings to connect.",
                None,
            );
            return;
        }
        self.acp_step(Event::ConnectMcpOAuth(project, server_id));
    }

    fn mcp_card(&mut self, request_id: &str) -> &mut CardForm {
        self.chat
            .mcp_cards
            .entry(request_id.to_owned())
            .or_default()
    }

    // The install form's field state, for the catalog dialog or a card.

    pub(crate) fn form_edit(&mut self, form: &FormKey, id: &str) -> &mut TextEdit {
        match form {
            FormKey::Catalog => self.mcp_ui.install.edits.entry(id.to_owned()).or_default(),
            FormKey::Card(request) => self
                .mcp_card(request)
                .edits
                .entry(id.to_owned())
                .or_default(),
        }
    }

    pub(crate) fn form_edit_ref(&self, form: &FormKey, id: &str) -> Option<&TextEdit> {
        match form {
            FormKey::Catalog => self.mcp_ui.install.edits.get(id),
            FormKey::Card(request) => self.chat.mcp_cards.get(request)?.edits.get(id),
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
            FormKey::Card(request) => self.chat.mcp_cards.get(request)?.choice_open.as_deref(),
        }
    }
}

fn card_button(
    t: &Tokens,
    key: String,
    label: &str,
    outline: bool,
    disabled: bool,
    phone: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let b = Button::new(label).size(ButtonSize::Sm).disabled(disabled);
    let b = if outline {
        b.variant(ButtonVariant::Outline)
    } else {
        b
    };
    let b = b.build(t).key(key).on_press(press);
    if phone { b.h(44.0) } else { b }
}

/// The install card for `install`, docked where the chat's composer was; choice menus go to
/// `menus`.
pub(crate) fn card(
    s: &State,
    t: &'static Tokens,
    install: &Value,
    phone: bool,
    menus: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let str_of = |key: &str| {
        install
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let request = str_of("requestId");
    let name = str_of("name");
    let title = str_of("title");
    let fields = fields_of(install);
    let empty = CardForm::default();
    let form = s.chat.mcp_cards.get(&request).unwrap_or(&empty);
    let saving = install
        .get("saving")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let consent = install.get("consent").filter(|v| v.is_object());
    let result = install.get("result").filter(|v| v.is_object());
    let size = |px: f32| if phone { px + 3.0 } else { px };

    let heading = col()
        .key("mcp-install-heading")
        .w_full()
        .gap(2.0)
        .child(
            text(if !title.is_empty() && title != name {
                title.clone()
            } else {
                "Install MCP server".to_owned()
            })
            .font(sans(size(12.0), 400.0, size(16.0)))
            .color(c.muted_foreground),
        )
        .child(
            text(name.clone())
                .font(sans(size(14.0), 500.0, size(20.0)))
                .color(c.foreground)
                .role("heading"),
        );
    let mut body = col()
        .key("mcp-install-body")
        .w_full()
        .gap(12.0)
        .px(16.0)
        .py(16.0)
        .items_stretch()
        .child(heading);
    if let Some(consent) = consent {
        body = body.child(review(
            t,
            consent,
            install
                .get("launchDigest")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ));
    }
    if !fields.is_empty() && result.is_none() {
        let answers = form.answers(&fields);
        body = body.child(install_form(
            s,
            t,
            &FormKey::Card(request.clone()),
            &fields,
            &answers,
            &form.errors,
            saving,
            menus,
        ));
    }
    if let Some(error) = install
        .get("error")
        .and_then(Value::as_str)
        .filter(|e| !e.is_empty())
    {
        body = body.child(
            text(error.to_owned())
                .font(sans(size(12.0), 400.0, size(16.0)))
                .color(c.destructive)
                .wrap()
                .key("mcp-install-error"),
        );
    }
    if let Some(result) = result {
        let outcome = result
            .get("outcome")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let said = match outcome {
            "installed" => format!("{name} is installed."),
            "already_exists" => format!(
                "{} is already installed.",
                result.get("name").and_then(Value::as_str).unwrap_or(&name)
            ),
            _ => "Nothing was saved.".to_owned(),
        };
        let mut steps = col().key("mcp-install-steps").w_full().gap(4.0);
        for step in result
            .get("nextSteps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let message = step
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            steps = steps.child(
                text(message)
                    .font(sans(size(12.0), 400.0, size(16.0)))
                    .color(c.muted_foreground)
                    .wrap(),
            );
        }
        body = body.child(
            col()
                .key("mcp-install-result")
                .w_full()
                .gap(8.0)
                .child(
                    text(said)
                        .font(sans(size(14.0), 400.0, size(20.0)))
                        .color(c.foreground)
                        .wrap(),
                )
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
            let server = result
                .get("serverId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty());
            let oauth = result
                .get("oauth")
                .is_some_and(|v| v.as_bool() == Some(true) || v.is_object());
            if let (true, Some(server)) = (oauth, server) {
                let acp = &s.chat.acp;
                let connecting = s.mcp_flag(&acp.mcp_oauth_connecting, server);
                let signed_in = s.mcp_flag(&acp.mcp_oauth_connected, server)
                    && acp.mcp_probe_status.get(server).and_then(Value::as_str)
                        != Some("authRequired");
                if signed_in {
                    footer = footer.child(
                        text("Signed in")
                            .font(sans(size(12.0), 500.0, size(16.0)))
                            .color(c.muted_foreground),
                    );
                } else {
                    let id = request.clone();
                    footer = footer.child(card_button(
                        t,
                        format!("mcp-install-sign-in-{request}"),
                        if connecting {
                            "Signing in…"
                        } else {
                            "Sign in"
                        },
                        false,
                        connecting,
                        phone,
                        move |s: &mut State| s.mcp_card_sign_in(&id),
                    ));
                }
            }
            let id = request.clone();
            footer = footer.child(card_button(
                t,
                format!("mcp-install-dismiss-{request}"),
                "Dismiss",
                true,
                false,
                phone,
                move |s: &mut State| s.acp_step(Event::DismissMcpInstall(id.clone())),
            ));
        }
        None => {
            let decline = request.clone();
            footer = footer.child(card_button(
                t,
                format!("mcp-install-decline-{request}"),
                "Decline",
                true,
                saving,
                phone,
                move |s: &mut State| s.mcp_card_send(&decline, Decision::Decline),
            ));
            let id = request.clone();
            footer = if consent.is_some() && form.reviewed(&fields) {
                footer.child(card_button(
                    t,
                    format!("mcp-install-approve-{request}"),
                    if saving { "Installing…" } else { "Install" },
                    false,
                    saving,
                    phone,
                    move |s: &mut State| s.mcp_card_send(&id, Decision::Approve),
                ))
            } else {
                footer.child(card_button(
                    t,
                    format!("mcp-install-review-{request}"),
                    "Review command",
                    false,
                    saving,
                    phone,
                    move |s: &mut State| s.mcp_card_send(&id, Decision::Preview),
                ))
            };
        }
    }
    let panel = col()
        .key(format!("mcp-install-card-{request}"))
        .role("dialog")
        .label(name)
        .w_full()
        .child(
            col()
                .w_full()
                .max_h(480.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
        .child(footer)
        .radius(16.0)
        .border(1.0, c.border.alpha(0.6))
        .fill(c.card);
    ui::paint::shadows(panel, &t.shadows.prompt_panel_shadow)
}
