//! Settings → Agents' "Add Custom ACP Agent" dialog and its icon picker
//! (`CustomAcpAgentDialog.tsx`, `IconPicker.tsx`). The paste/import rules are
//! `model::settings::custom_agents`; this module owns the in-dialog two-step arbitrary-command
//! confirmation, icon selection and upload, and the optimistic save.

use std::cell::RefCell;
use std::rc::Rc;

use model::settings::custom_agents::{self as rules, ParsedAgent};
use rune::{El, TextEdit, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::agent_icon::{AgentIconData, sanitize_svg};
use ui::overlay::Dialog;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Textarea};

use crate::State;
use crate::settings_agents::Save;

pub const ADD_DIALOG: &str = "custom-agent-add";
pub const ICON_PICKER: &str = "custom-agent-icon-picker";

/// An icon SVG the browser picker read, or the picker/upload failure text.
pub type IconInbox = Rc<RefCell<Vec<Result<String, String>>>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Confirm,
    ConfirmTerminal,
}

/// The dialog's fields and picked icon. `pending` is the exact stored config shown in the
/// confirmation step and written after the final confirm.
pub struct CustomAgentUi {
    pub json: TextEdit,
    pub error: Option<String>,
    pub saving: bool,
    step: Step,
    pending: Option<Value>,
    pub icon: String,
    pub icon_touched: bool,
    pub icon_error: Option<String>,
    /// Uploaded SVG text the web input finished reading.
    pub inbox: IconInbox,
}

impl Default for CustomAgentUi {
    fn default() -> Self {
        Self {
            json: TextEdit::new(""),
            error: None,
            saving: false,
            step: Step::Idle,
            pending: None,
            icon: String::new(),
            icon_touched: false,
            icon_error: None,
            inbox: Rc::default(),
        }
    }
}

impl CustomAgentUi {
    fn reset(&mut self) {
        let inbox = self.inbox.clone();
        *self = Self::default();
        self.inbox = inbox;
    }
}

fn glyphs(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

fn fresh_custom_id() -> String {
    format!("custom-{}", &crate::ids::uuid()[..8])
}

impl State {
    pub(crate) fn custom_agent_open(&mut self) {
        self.settings_ui.custom_agent.reset();
        self.overlays.open(ADD_DIALOG);
    }

    fn custom_agent_close(&mut self) {
        // A save in flight owns the dialog: closing now would reset the state its answer needs.
        if self.settings_ui.custom_agent.saving {
            return;
        }
        self.settings_ui.custom_agent.reset();
        self.close(ICON_PICKER);
        self.close(ADD_DIALOG);
    }

    /// Save Agent: validate first, build the exact stored config (including the configId
    /// update rules), then move into the in-dialog arbitrary-command confirmation.
    fn custom_agent_save_click(&mut self) {
        if self.settings_ui.custom_agent.saving || self.settings_ui.custom_agent.step != Step::Idle
        {
            return;
        }
        self.settings_ui.custom_agent.error = None;
        let parsed =
            match rules::parse_pasted_agent_config(&self.settings_ui.custom_agent.json.text) {
                Ok(parsed) => parsed,
                Err(error) => {
                    self.settings_ui.custom_agent.error = Some(error);
                    return;
                }
            };
        let stored = self.custom_agent_stored(&parsed);
        // Sync the picker from a pasted icon when the user has not touched it, so the grid's
        // selected state is the value about to be saved.
        if !self.settings_ui.custom_agent.icon_touched
            && let Some(icon) = parsed.icon.as_deref().and_then(sanitize_svg)
        {
            self.settings_ui.custom_agent.icon = icon;
        }
        self.settings_ui.custom_agent.pending = Some(stored);
        self.settings_ui.custom_agent.step = Step::Confirm;
    }

    /// The stored config of `saveAgentConfig`: a pasted configId updates its existing agent;
    /// otherwise a fresh `custom-<uuid8>` identity is minted by the React dialog's rules.
    fn custom_agent_stored(&self, parsed: &ParsedAgent) -> Value {
        let fresh = fresh_custom_id();
        let had_config_id = parsed.config_id.is_some();
        let config_id = parsed.config_id.clone().unwrap_or_else(|| fresh.clone());
        let existing = self.composer.agents.iter().find(|agent| {
            let key = agent
                .raw
                .get("configId")
                .and_then(Value::as_str)
                .unwrap_or(&agent.id);
            key == config_id
        });
        let id = existing.map(|agent| agent.id.clone()).unwrap_or_else(|| {
            if had_config_id {
                fresh_custom_id()
            } else {
                config_id.clone()
            }
        });
        let existing_icon =
            existing.and_then(|agent| agent.raw.get("icon").and_then(Value::as_str));
        let ui = &self.settings_ui.custom_agent;
        let icon = if ui.icon_touched {
            sanitize_svg(&ui.icon)
        } else {
            parsed
                .icon
                .as_deref()
                .and_then(sanitize_svg)
                .or_else(|| existing_icon.map(str::to_owned))
        };
        parsed.save_value(&id, &config_id, icon.as_deref())
    }

    fn custom_agent_confirm(&mut self) {
        if self.settings_ui.custom_agent.pending.is_none() || self.settings_ui.custom_agent.saving {
            return;
        }
        let terminal = self
            .settings_ui
            .custom_agent
            .pending
            .as_ref()
            .and_then(|p| p.get("allowTerminal"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match self.settings_ui.custom_agent.step {
            Step::Confirm if terminal => self.settings_ui.custom_agent.step = Step::ConfirmTerminal,
            Step::Confirm | Step::ConfirmTerminal => self.custom_agent_perform_save(),
            Step::Idle => {}
        }
    }

    fn custom_agent_cancel_confirm(&mut self) {
        if self.settings_ui.custom_agent.saving {
            return;
        }
        self.settings_ui.custom_agent.step = Step::Idle;
        self.settings_ui.custom_agent.pending = None;
        self.settings_ui.custom_agent.error = None;
    }

    /// `performSave`: write optimistically, keep the dialog in its Saving state, and close it
    /// only when the host write answers successfully.
    fn custom_agent_perform_save(&mut self) {
        let Some(stored) = self.settings_ui.custom_agent.pending.clone() else {
            return;
        };
        if self.settings_ui.custom_agent.saving {
            return;
        }
        self.settings_ui.custom_agent.saving = true;
        let name = stored
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let next = crate::settings_agents::upsert_for_dialog(&self.raw_agents(), stored);
        self.agents_save(Save::Custom { name }, next);
    }

    /// The custom-agent write settled. Success resets and closes; failure rolls back (the
    /// shared writer already did) and returns to the edit step with the host's error text.
    pub(crate) fn custom_agent_saved(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.settings_ui.custom_agent.reset();
                self.close(ICON_PICKER);
                self.close(ADD_DIALOG);
            }
            Err(message) => {
                let ui = &mut self.settings_ui.custom_agent;
                ui.error = Some(message);
                ui.step = Step::Idle;
                ui.pending = None;
                ui.saving = false;
            }
        }
    }

    /// A catalog tile, the custom tile, or No icon.
    fn custom_agent_icon_pick(&mut self, svg: String) {
        self.settings_ui.custom_agent.icon = svg;
        self.settings_ui.custom_agent.icon_touched = true;
        self.settings_ui.custom_agent.icon_error = None;
        self.close(ICON_PICKER);
    }

    /// Upload custom SVG: native asks the system picker; the web input reads into the inbox.
    fn custom_agent_icon_upload(&mut self, tx: &mut rune::Tx) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            let Some(wake) = self.waker.clone() else {
                return;
            };
            if !crate::settings_agent_icon_web::pick_icon(
                self.settings_ui.custom_agent.inbox.clone(),
                wake,
            ) {
                self.settings_ui.custom_agent.icon_error = Some("Failed to read the file.".into());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions {
                title: "Upload custom SVG".into(),
                ..Default::default()
            }
            .filter("SVG images", &["svg"]);
            tx.open_file(options, |s: &mut State, answer, _tx| match answer {
                Ok(Some(path)) => s.custom_agent_icon_file(
                    std::fs::read(&path)
                        .map_err(|_| "Failed to read the file.".to_owned())
                        .and_then(|bytes| {
                            String::from_utf8(bytes).map_err(|_| {
                                "Invalid SVG: must be a single `<svg>` with a `viewBox`.".to_owned()
                            })
                        }),
                ),
                Ok(None) => {}
                Err(_) => {
                    s.settings_ui.custom_agent.icon_error = Some("Failed to read the file.".into())
                }
            });
        }
    }

    /// One uploaded SVG text (or an upload error) from either picker.
    pub(crate) fn custom_agent_icon_file(&mut self, result: Result<String, String>) {
        let ui = &mut self.settings_ui.custom_agent;
        let svg = match result {
            Ok(svg) => svg,
            Err(error) => {
                ui.icon_error = Some(error);
                return;
            }
        };
        if svg.len() > rules::MAX_ICON_BYTES {
            ui.icon_error = Some("Icon file too large (max 64KB).".into());
        } else if let Some(sanitized) = sanitize_svg(&svg) {
            ui.icon = sanitized;
            ui.icon_touched = true;
            ui.icon_error = None;
            self.close(ICON_PICKER);
        } else {
            ui.icon_error = Some("Invalid SVG: must be a single `<svg>` with a `viewBox`.".into());
        }
    }

    /// The web input's finished uploads. Nothing reads the inbox unless the picker is open.
    pub(crate) fn custom_agent_icon_tick(&mut self) {
        let uploads = std::mem::take(&mut *self.settings_ui.custom_agent.inbox.borrow_mut());
        if let Some(result) = uploads.into_iter().next() {
            self.custom_agent_icon_file(result);
        }
    }
}

/// The Add custom agent dialog and, while open, its icon picker.
pub(crate) fn build(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    add_dialog(s, t, layer);
    icon_picker(s, t, layer);
}

fn add_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let ui = &s.settings_ui.custom_agent;
    let confirming = ui.step != Step::Idle;
    let body = if confirming {
        confirm_body(s, t)
    } else {
        edit_body(s, t)
    };
    let (cancel_label, cancel): (&str, fn(&mut State)) = if ui.step == Step::ConfirmTerminal {
        ("Back", |s: &mut State| s.custom_agent_cancel_confirm())
    } else if confirming {
        ("Cancel", |s: &mut State| s.custom_agent_cancel_confirm())
    } else {
        ("Cancel", |s: &mut State| s.custom_agent_close())
    };
    let cancel_button = Button::new(cancel_label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .disabled(ui.saving)
        .build(t)
        .key("cancel")
        .on_press(cancel);
    let action_label = if ui.saving {
        "Saving…"
    } else if ui.step == Step::ConfirmTerminal {
        "Confirm — Allow Terminal"
    } else if confirming {
        "Confirm — Execute Command"
    } else {
        "Save Agent"
    };
    let action = Button::new(action_label)
        .variant(if ui.step == Step::ConfirmTerminal {
            ButtonVariant::Destructive
        } else {
            ButtonVariant::Default
        })
        .size(ButtonSize::Sm)
        .disabled(ui.saving || (!confirming && ui.json.text.trim().is_empty()))
        .build(t)
        .key("save")
        .on_press(if confirming {
            |s: &mut State| s.custom_agent_confirm()
        } else {
            |s: &mut State| s.custom_agent_save_click()
        });
    Dialog::new(ADD_DIALOG, if confirming { "Confirm arbitrary command" } else { "Add Custom ACP Agent" })
        .description(if confirming {
            "Persisting this agent will let it execute the configured command. Review it before confirming."
        } else {
            "Paste an ACP agent config as JSON (flat or Zed agent_servers format). Env values must be $VAR placeholders."
        })
        .width(560.0)
        .child(col().key("body-scroll").w_full().max_h(620.0).child(body).scroll(rune::ScrollSpec { stick_bottom: false }))
        .footer(cancel_button)
        .footer(action)
        .open(s.overlays.is_open(ADD_DIALOG))
        .on_close(|s: &mut State| s.custom_agent_close())
        .build(t, layer);
}

fn edit_body(s: &State, t: &'static Tokens) -> El {
    let ui = &s.settings_ui.custom_agent;
    let current = ui.icon.clone();
    let selected = s
        .agent_icons
        .catalog()
        .by_svg(&current)
        .map(|entry| entry.svg.clone())
        .unwrap_or(current.clone());
    let data = AgentIconData {
        name: Some("Custom agent".into()),
        icon: (!selected.is_empty()).then_some(selected),
        ..Default::default()
    };
    let trigger_icon = if current.is_empty() {
        row()
            .size(36.0, 36.0)
            .center()
            .child(rune::icon(glyphs("Edit"), 14.0).color(t.colors.muted_foreground))
    } else {
        row()
            .size(36.0, 36.0)
            .center()
            .child(crate::agent_icons::view(s, t, &data, 22.0))
    };
    let trigger = col()
        .key("icon-trigger")
        .role("button")
        .label("Choose icon")
        .size(36.0, 36.0)
        .radius(6.0)
        .border(
            1.0,
            if current.is_empty() {
                t.colors.muted_foreground.alpha(0.4)
            } else {
                t.colors.border
            },
        )
        .fill(t.colors.secondary)
        .child(trigger_icon)
        .on_press(|s: &mut State| {
            s.settings_ui.custom_agent.icon_error = None;
            s.overlays.open(ICON_PICKER);
        });
    let area = Textarea::new(&ui.json)
        .rows(8)
        .placeholder("{\n  \"name\": \"Internal Helper\",\n  \"command\": \"node\",\n  \"args\": [\"/path/to/agent.js\"],\n  \"env\": { \"API_KEY\": \"$INTERNAL_API_KEY\" }\n}")
        .label("Agent config JSON")
        .disabled(ui.saving)
        .build(t)
        .key("json-input")
        .on_edit(|s: &mut State| {
            s.settings_ui.custom_agent.error = None;
            &mut s.settings_ui.custom_agent.json
        });
    let paste = theme::icons::named("ClipboardPaste").expect("bundled icon");
    let footnote = row()
        .key("note")
        .w_full()
        .gap(4.0)
        .items_center()
        .child(rune::icon(paste, 12.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(
            text("Saved agents appear in the ACP launcher and reattach to their session on restart. Use Copy JSON on a saved agent to share it.")
                .font(sans(11.0, 400.0, 15.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        );
    let mut body = col()
        .key("custom-agent-body")
        .w_full()
        .gap(12.0)
        .items_stretch()
        .child(
            col()
                .key("icon-row")
                .gap(6.0)
                .items_start()
                .child(
                    text("Icon")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.foreground),
                )
                .child(trigger),
        )
        .child(area);
    if let Some(error) = &ui.error {
        body = body.child(
            text(error.clone())
                .key("error")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    body.child(footnote)
}

fn confirm_body(s: &State, t: &'static Tokens) -> El {
    let ui = &s.settings_ui.custom_agent;
    let terminal = ui.step == Step::ConfirmTerminal;
    let pending = ui.pending.clone().unwrap_or_default();
    let prompt = text(rules::confirm_prompt(terminal))
        .key("prompt")
        .font(sans(14.0, 400.0, 20.0))
        .color(t.colors.destructive)
        .wrap();
    let mut details = col()
        .key("config-details")
        .w_full()
        .gap(4.0)
        .padding(8.0)
        .radius(6.0)
        .fill(t.colors.muted.alpha(0.4))
        .border(1.0, t.colors.border.alpha(0.6));
    for (label, key) in [
        ("name", "name"),
        ("command", "command"),
        ("args", "args"),
        ("configId", "configId"),
    ] {
        let value = if key == "args" {
            pending.get("args").and_then(Value::as_array).map(|args| {
                let words: Vec<_> = args.iter().filter_map(Value::as_str).collect();
                if words.is_empty() {
                    "—".to_owned()
                } else {
                    words.join(" ")
                }
            })
        } else {
            pending.get(key).and_then(Value::as_str).map(str::to_owned)
        }
        .unwrap_or_default();
        details = details.child(
            row()
                .key(format!("detail-{key}"))
                .w_full()
                .gap(12.0)
                .child(
                    text(label)
                        .w(96.0)
                        .font(mono(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                )
                .child(
                    text(value)
                        .font(mono(12.0, 400.0, 16.0))
                        .color(t.colors.foreground)
                        .single_line()
                        .truncate()
                        .min_w(0.0),
                ),
        );
    }
    if pending.get("allowTerminal").and_then(Value::as_bool) == Some(true) {
        details = details.child(
            row()
                .key("detail-terminal")
                .w_full()
                .gap(12.0)
                .child(
                    text("allowTerminal")
                        .w(96.0)
                        .font(mono(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                )
                .child(
                    text("true")
                        .font(mono(12.0, 400.0, 16.0))
                        .color(t.colors.warning),
                ),
        );
    }
    let mut body = col()
        .key("confirm-body")
        .w_full()
        .gap(12.0)
        .items_stretch()
        .child(prompt)
        .child(details);
    if terminal {
        body = body.child(
            text("This is the second confirmation: terminal capability lets the agent run arbitrary commands on your machine.")
                .key("second-warning")
                .font(sans(11.0, 400.0, 15.0))
                .color(t.colors.warning)
                .wrap(),
        );
    }
    body
}

fn icon_picker(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let ui = &s.settings_ui.custom_agent;
    if !s.overlays.is_open(ICON_PICKER) {
        return;
    }
    let current = ui.icon.as_str();
    let mut tiles = Vec::new();
    tiles.push(
        icon_tile(
            t,
            "icon-none".into(),
            "No icon",
            text("—")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground),
            current.is_empty(),
        )
        .on_press(|s: &mut State| {
            s.custom_agent_icon_pick(String::new());
        }),
    );
    let custom = (!current.is_empty() && s.agent_icons.catalog().by_svg(current).is_none())
        .then(|| current.to_owned());
    if let Some(svg) = custom {
        let data = AgentIconData {
            name: Some("Custom uploaded icon".into()),
            icon: Some(svg.clone()),
            ..Default::default()
        };
        tiles.push(
            icon_tile(
                t,
                "icon-custom".into(),
                "Custom uploaded icon",
                crate::agent_icons::view(s, t, &data, 22.0),
                true,
            )
            .on_press(move |s: &mut State| {
                s.custom_agent_icon_pick(svg.clone());
            }),
        );
    }
    for entry in s.agent_icons.catalog().entries() {
        let svg = entry.svg.clone();
        let data = AgentIconData {
            name: Some(entry.label.clone()),
            icon: Some(entry.svg.clone()),
            ..Default::default()
        };
        let tile = icon_tile(
            t,
            format!("icon-choice-{}", entry.id),
            &entry.label,
            crate::agent_icons::view(s, t, &data, 22.0),
            current == entry.svg,
        )
        .on_press(move |s: &mut State| {
            s.custom_agent_icon_pick(svg.clone());
        });
        tiles.push(tile);
    }
    let mut grid = col().key("icon-grid").w_full().gap(8.0);
    for (n, chunk) in tiles.chunks(6).enumerate() {
        grid = grid.child(
            row()
                .key(format!("row{n}"))
                .w_full()
                .gap(8.0)
                .children(chunk.to_vec()),
        );
    }
    let upload = Button::new("Upload custom SVG")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .icon(glyphs("Upload"))
        .build(t)
        .key("upload-svg")
        .on_press_tx(|s: &mut State, tx| s.custom_agent_icon_upload(tx));
    let mut upload_box = col()
        .key("upload")
        .w_full()
        .pt(8.0)
        .gap(6.0)
        .items_stretch()
        .child(upload);
    if let Some(error) = &ui.icon_error {
        upload_box = upload_box.child(
            text(error.clone())
                .key("upload-error")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    Dialog::new(ICON_PICKER, "Choose icon")
        .width(400.0)
        .child(
            col()
                .key("icon-picker-body")
                .w_full()
                .gap(8.0)
                .child(
                    col()
                        .key("icon-scroll")
                        .w_full()
                        .max_h(320.0)
                        .child(grid)
                        .scroll(rune::ScrollSpec {
                            stick_bottom: false,
                        }),
                )
                .child(upload_box),
        )
        .open(true)
        .on_close(|s: &mut State| s.close(ICON_PICKER))
        .build(t, layer);
}

fn icon_tile(t: &Tokens, key: String, label: &str, child: El, selected: bool) -> El {
    col()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .size(36.0, 36.0)
        .radius(6.0)
        .center()
        .fill(if selected {
            t.colors.primary.alpha(0.1)
        } else {
            t.colors.muted
        })
        .border(
            1.0,
            if selected {
                t.colors.primary.alpha(0.6)
            } else {
                t.colors.border
            },
        )
        .child(child)
}
