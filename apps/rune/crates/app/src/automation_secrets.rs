//! The Secrets dialog (`AutomationSecretsDialog.tsx`): set, replace or delete the project's
//! automation secrets. Values go to the host keyring and are never read back: the dialog only
//! knows which names are set, the field is masked, and a typed value is dropped as soon as it
//! is sent. Nothing here logs a value or a name.

use ui::overlay::FieldMenu as _;
use std::collections::BTreeSet;

use model::automations::inspect::secret_names;
use model::automations::routes::{Call, SecretValue};
use rune::{El, TextEdit, col, icon, row, text};
use theme::Tokens;
use ui::automations::glyph;
use ui::overlay::Dialog;
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Input, READ_ONLY_SERVER_REASON, write_gate};

use crate::State;
use crate::automations::AutoFetch;

pub const SECRETS_DIALOG: &str = "automation-secrets";

/// A secrets call, and the list read it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultFetch {
    List {
        project: String,
        request: u64,
    },
    /// A write, for the project it was sent for.
    Set(String),
    Delete(String),
}

#[derive(Debug, Default)]
pub struct SecretsUi {
    /// The project whose secrets the dialog shows; none while it is closed.
    pub project: Option<String>,
    /// The names the host keeps; none until the first read lands.
    pub stored: Option<BTreeSet<String>>,
    pub error: Option<String>,
    /// The row whose value field is open.
    pub editing: Option<String>,
    /// The typed value, masked; cleared when it is sent or the row closes.
    pub draft: TextEdit,
    pub busy: bool,
    request: u64,
}

fn masked() -> TextEdit {
    TextEdit::default().secure()
}

impl State {
    /// The read-only server gate (`useServerAdmitsRemoteWrites`): the desktop app always admits
    /// writes, the web client once `/health` says the server does.
    pub(crate) fn writes_admitted(&self) -> bool {
        self.first_run.gate == crate::first_run::Gate::Off
            || self.first_run.writes == model::setup::Writes::Admitted
    }

    /// The secret names the shown automation's graph references (`policy.secrets`).
    pub(crate) fn referenced_secrets(&self) -> Vec<String> {
        let Some(detail) = self.session.automations.detail.data.as_ref() else {
            return Vec::new();
        };
        let names: BTreeSet<String> = detail
            .policy
            .secrets
            .iter()
            .flat_map(|entry| entry.names.iter().cloned())
            .collect();
        names.into_iter().collect()
    }

    pub fn automation_open_secrets(&mut self) {
        let project = self
            .session.automations
            .detail
            .data
            .as_ref()
            .map(|d| d.automation.project_id.clone())
            .or_else(|| self.session.automations.project.clone());
        let Some(project) = project else {
            return;
        };
        let secrets = &mut self.session.automations.secrets;
        if secrets.project.as_deref() != Some(project.as_str()) {
            // The request counter survives, so an old project's late read never matches.
            let request = secrets.request;
            *secrets = SecretsUi {
                request,
                ..SecretsUi::default()
            };
        }
        secrets.project = Some(project);
        secrets.editing = None;
        secrets.draft = masked();
        self.overlays.open(SECRETS_DIALOG);
        self.secrets_reload();
    }

    pub fn automation_close_secrets(&mut self) {
        let secrets = &mut self.session.automations.secrets;
        secrets.editing = None;
        secrets.draft = masked();
        self.close(SECRETS_DIALOG);
    }

    fn secrets_reload(&mut self) {
        let Some(project) = self.session.automations.secrets.project.clone() else {
            return;
        };
        self.session.automations.secrets.request += 1;
        let request = self.session.automations.secrets.request;
        self.automation_send(
            Call::ListSecrets {
                project_id: project.clone(),
            },
            AutoFetch::Vault(VaultFetch::List { project, request }),
        );
    }

    pub fn automation_edit_secret(&mut self, name: String) {
        if !self.writes_admitted() || self.session.automations.secrets.busy {
            return;
        }
        let secrets = &mut self.session.automations.secrets;
        secrets.editing = Some(name);
        secrets.draft = masked();
    }

    pub fn automation_cancel_secret(&mut self) {
        let secrets = &mut self.session.automations.secrets;
        secrets.draft = masked();
        secrets.editing = None;
    }

    /// Save: the typed value leaves the field before the call goes out.
    pub fn automation_save_secret(&mut self) {
        if !self.writes_admitted() || self.session.automations.secrets.busy {
            return;
        }
        let secrets = &mut self.session.automations.secrets;
        let (Some(project), Some(name)) = (secrets.project.clone(), secrets.editing.clone()) else {
            return;
        };
        if secrets.draft.text.is_empty() {
            return;
        }
        let value = SecretValue::new(secrets.draft.text.clone());
        // Dropping the secure edit zeroizes its buffer.
        secrets.draft = masked();
        secrets.busy = true;
        self.automation_send(
            Call::SetSecret {
                project_id: project.clone(),
                name,
                value,
            },
            AutoFetch::Vault(VaultFetch::Set(project)),
        );
    }

    pub fn automation_delete_secret(&mut self, name: String) {
        if !self.writes_admitted() || self.session.automations.secrets.busy {
            return;
        }
        let Some(project) = self.session.automations.secrets.project.clone() else {
            return;
        };
        self.session.automations.secrets.busy = true;
        self.automation_send(
            Call::DeleteSecret {
                project_id: project.clone(),
                name,
            },
            AutoFetch::Vault(VaultFetch::Delete(project)),
        );
    }

    pub(crate) fn secret_replied(
        &mut self,
        fetch: VaultFetch,
        result: Result<serde_json::Value, client::http::HttpError>,
    ) {
        let secrets = &mut self.session.automations.secrets;
        match fetch {
            VaultFetch::List { project, request } => {
                if secrets.project.as_deref() != Some(project.as_str())
                    || request != secrets.request
                {
                    return;
                }
                match crate::automations::decode::<Vec<String>>("list_secrets", result) {
                    Ok(names) => {
                        secrets.stored = Some(names.into_iter().collect());
                        secrets.error = None;
                    }
                    Err(error) => secrets.error = Some(error),
                }
            }
            VaultFetch::Set(project) | VaultFetch::Delete(project)
                if secrets.project.as_deref() != Some(project.as_str()) => {}
            VaultFetch::Set(_) | VaultFetch::Delete(_) => {
                secrets.busy = false;
                let set = matches!(fetch, VaultFetch::Set(_));
                let operation = if set { "set_secret" } else { "delete_secret" };
                match crate::automations::decode::<serde_json::Value>(operation, result) {
                    Ok(_) => {
                        secrets.error = None;
                        if set {
                            secrets.editing = None;
                        }
                        self.secrets_reload();
                    }
                    Err(error) => secrets.error = Some(error),
                }
            }
        }
    }
}

fn secret_row(s: &State, t: &'static Tokens, name: &str, referenced: bool, gated: bool) -> El {
    let c = &t.colors;
    let ui = &s.session.automations.secrets;
    let is_set = ui
        .stored
        .as_ref()
        .is_some_and(|stored| stored.contains(name));
    let editing = ui.editing.as_deref() == Some(name);
    let mut line = row()
        .w_full()
        .min_h(36.0)
        .gap(8.0)
        .items_center()
        .child(icon(glyph("KeyRound"), 14.0).color(c.muted_foreground))
        .child(
            text(name.to_owned())
                .font(MONO_XS)
                .color(c.foreground)
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(
            text(if is_set { "Saved" } else { "Missing" })
                .font(TEXT_XS)
                .color(if is_set { c.success } else { c.warning }),
        );
    if !referenced {
        line = line.child(text("Unused").font(TEXT_XS).color(c.muted_foreground));
    }
    if !editing {
        let edit_name = name.to_owned();
        line = line.child(write_gate(
            t,
            gated,
            Button::new(if is_set { "Replace" } else { "Set" })
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .disabled(gated || ui.busy)
                .build(t)
                .key(format!("automation-secret-edit-{name}"))
                .on_press(move |s: &mut State| s.automation_edit_secret(edit_name.clone())),
        ));
        if is_set {
            let delete_name = name.to_owned();
            line = line.child(write_gate(
                t,
                gated,
                Button::new("Delete")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .ink(t.colors.destructive)
                    .disabled(gated || ui.busy)
                    .build(t)
                    .key(format!("automation-secret-delete-{name}"))
                    .on_press(move |s: &mut State| s.automation_delete_secret(delete_name.clone())),
            ));
        }
    }
    let mut item = col()
        .key(format!("automation-secret-{name}"))
        .role("listitem")
        .w_full()
        .py(12.0)
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(line);
    if editing {
        let label = format!("Value for {name}");
        item = item.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(label.clone())
                                .font(TEXT_XS_MEDIUM)
                                .color(c.foreground),
                        )
                        .child(
                            Input::new(&ui.draft)
                                .label(label)
                                .build(t)
                                .secure()
                                .key("automation-secret-value")
                                .on_edit_menu(|s: &mut State| &mut s.session.automations.secrets.draft)
                                .on_submit(|s: &mut State, _tx: &mut rune::Tx| {
                                    s.automation_save_secret()
                                }),
                        ),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key("automation-secret-cancel")
                        .on_press(|s: &mut State| s.automation_cancel_secret()),
                )
                .child(
                    Button::new("Save")
                        .size(ButtonSize::Sm)
                        .disabled(ui.draft.text.is_empty() || ui.busy)
                        .build(t)
                        .key("automation-secret-save")
                        .on_press(|s: &mut State| s.automation_save_secret()),
                ),
        );
    }
    item
}

pub(crate) fn dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.overlays.is_open(SECRETS_DIALOG) {
        return;
    }
    let c = &t.colors;
    let ui = &s.session.automations.secrets;
    let gated = !s.writes_admitted();
    let referenced = s.referenced_secrets();
    let names = secret_names(&referenced, ui.stored.as_ref());
    let mut body = col()
        .key("automation-secrets-body")
        .w_full()
        .gap(8.0)
        .items_stretch();
    if gated {
        body = body.child(
            text(READ_ONLY_SERVER_REASON)
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    if let Some(error) = &ui.error {
        body = body.child(text(error.clone()).font(TEXT_XS).color(c.destructive));
    }
    body = if names.is_empty() {
        body.child(
            text("This automation uses no secrets.")
                .font(TEXT_SM)
                .color(c.muted_foreground),
        )
    } else {
        body.child(
            col()
                .key("automation-secrets-list")
                .role("list")
                .label("Secrets")
                .w_full()
                .children(
                    names
                        .iter()
                        .map(|name| secret_row(s, t, name, referenced.contains(name), gated)),
                ),
        )
    };
    Dialog::new(SECRETS_DIALOG, "Secrets")
        .description(
            "Kept on the machine that runs this project, in its keychain or, without one, an \
             owner-only file. Only HTTP steps can use them, and a saved value is never shown again.",
        )
        .width(448.0)
        .child(body)
        .open(true)
        .on_close(|s: &mut State| s.automation_close_secrets())
        .build(t, layer);
}
