//! The canvas editor's draft driver (`canvas/draft/use-draft.ts`, `AutomationEditor.tsx`):
//! gestures apply to `model::automations::draft` at once, a dry run (`preview_ops`) 250 ms
//! after the last one brings the host's issues, and Save sends every pending op as one
//! `apply_ops` on the draft's base revision, then the moved positions through `set_layout`.
//! A Save or a dry run that meets a newer head replays the draft on it.

use std::collections::BTreeMap;

mod add_menu;
mod add_step;
mod canvas_keys;
pub(crate) mod toolbar;

pub(crate) use add_menu::add_menu;
pub use add_step::AddRequest;

use client::http::HttpError;
use model::automations::draft::{self, Action, Draft, LayoutPatch};
use model::automations::gestures::{move_patch, remove_gesture};
use model::automations::ops::refuse_connect;
use model::automations::routes::Call;
use model::automations::{
    ApplyOpsResult, Automation, Detail, Edge, NodePosition, NodeSpec, Op, Port, Schedule, TRIGGER,
    Trigger,
};
use serde_json::Value;
use troupe_flow::canvas::{FlowEvent, FlowState, Selection};

use crate::State;
use crate::automation_fields::{Fields, fields_of, spec_from};
use crate::automations::{AutoFetch, decode};

/// A dry run waits for the gesture burst to settle (`PREVIEW_DELAY_MS`).
const PREVIEW_DELAY: f64 = 0.25;
pub const DISCARD_CONFIRM: &str = "automation-discard-confirm";
/// What to tell the user when an edit arrives while Save runs (`SAVING_MESSAGE`).
const SAVING: &str = "Saving. Try that again once it finishes.";

#[derive(Clone, Debug, PartialEq)]
pub enum EditFetch {
    Preview {
        pending_rev: u64,
    },
    Save,
    /// The head read before positions are written, or for a rebase.
    Head {
        then: AfterHead,
    },
    /// `saved` is the automation `apply_ops` returned: a refused position write still
    /// leaves the draft on it, as `use-draft.ts` does.
    Layout {
        changed: LayoutPatch,
        saved: Box<Automation>,
    },
    Approve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterHead {
    Rebase,
    /// Positions alone save only onto the head they were moved on.
    SaveLayout,
}

#[derive(Debug)]
pub struct EditorUi {
    pub draft: Draft,
    pub saving: bool,
    pub approving: bool,
    /// The host refused the pending ops in its dry run.
    pub refusal: Option<(u64, String)>,
    /// Who changed the head while the draft was open (`proposed_by`).
    pub by: Option<String>,
    preview_due: Option<(u64, f64)>,
    pub flow: FlowState,
    pub inspected: Option<String>,
    pub fields: Fields,
    /// Agent timeout and attempts, and MCP argument rows.
    pub step: crate::automation_step_fields::StepFields,
    /// The trigger inspector's Next runs preview.
    pub runs_preview: crate::automation_schedule::Preview,
    /// The open Runs select, Schedule select, Run at picker, or schema kind select.
    pub menu: Option<&'static str>,
    /// The agent Output schema section is expanded.
    pub schema_open: bool,
    /// The open add menu's request (`adding`).
    pub adding: Option<AddRequest>,
    /// The add menu's "Search steps".
    pub add_query: rune::TextEdit,
    pub dock_open: bool,
}

impl EditorUi {
    pub fn new(detail: &Detail) -> EditorUi {
        EditorUi {
            draft: draft::open(&detail.automation, &detail.issues),
            saving: false,
            approving: false,
            refusal: None,
            by: None,
            preview_due: None,
            flow: FlowState::default(),
            inspected: None,
            fields: Fields::default(),
            step: crate::automation_step_fields::StepFields::default(),
            runs_preview: crate::automation_schedule::Preview::default(),
            menu: None,
            schema_open: false,
            adding: None,
            add_query: rune::TextEdit::default(),
            dock_open: false,
        }
    }

    /// The host head changed (`automation_changed`).
    pub fn head(&mut self, detail: Detail) {
        self.draft = draft::reduce(
            &self.draft,
            Action::Head {
                automation: detail.automation,
                issues: detail.issues,
            },
        );
    }

    pub fn refusal(&self) -> Option<&str> {
        self.refusal
            .as_ref()
            .filter(|(rev, _)| *rev == self.draft.pending_rev)
            .map(|(_, m)| m.as_str())
    }
}

fn message(error: &HttpError) -> (String, Option<String>) {
    match error {
        HttpError::Refused { code, message, .. } => (message.clone(), Some(code.to_lowercase())),
        HttpError::Network(detail) => (detail.clone(), None),
        HttpError::InProgress => (
            "the first run of this command is still going".to_owned(),
            None,
        ),
    }
}

impl State {
    pub fn automation_edit(&mut self) {
        let Some(detail) = self.automations.detail.data.clone() else {
            return;
        };
        log::info!("[automations] editing {}", detail.automation.id);
        self.automations.chosen = Some(detail.automation.id.clone());
        self.automations.editing = Some(detail.automation.id.clone());
        self.automations.editor = Some(EditorUi::new(&detail));
    }

    /// Close; with unsaved edits, after the discard confirm.
    pub fn automation_close_editor(&mut self) {
        let Some(editor) = &self.automations.editor else {
            return;
        };
        if editor.saving {
            return;
        }
        if editor.draft.dirty() {
            self.overlays.open(DISCARD_CONFIRM);
        } else {
            self.automations.editing = None;
            self.automations.editor = None;
        }
    }

    pub fn automation_discard_and_close(&mut self) {
        self.close(DISCARD_CONFIRM);
        self.automations.editing = None;
        self.automations.editor = None;
    }

    /// Applies a gesture; says why when it cannot.
    fn edit_apply(&mut self, ops: Vec<Op>, layout: LayoutPatch) -> bool {
        let Some(editor) = self.automations.editor.as_mut() else {
            return false;
        };
        if editor.saving {
            self.toast_later_text(SAVING);
            return false;
        }
        match draft::plan_gesture(&editor.draft, ops, layout) {
            Ok(gesture) => {
                editor.draft = draft::reduce(&editor.draft, Action::Gesture(gesture));
                editor.preview_due = Some((editor.draft.pending_rev, self.now + PREVIEW_DELAY));
                true
            }
            Err(rejection) => {
                self.toast_error(
                    &format!("The host would refuse that edit: {}", rejection.code()),
                    "",
                );
                false
            }
        }
    }

    fn toast_later_text(&mut self, words: &str) {
        self.toasts
            .push(self.now, ui::overlay::ToastKind::Info, words, None);
    }

    pub fn automation_undo(&mut self) {
        self.edit_history(Action::Undo);
    }

    pub fn automation_redo(&mut self) {
        self.edit_history(Action::Redo);
    }

    pub fn automation_discard(&mut self) {
        self.edit_history(Action::Discard);
    }

    fn edit_history(&mut self, action: Action) {
        let now = self.now;
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        editor.draft = draft::reduce(&editor.draft, action);
        editor.preview_due = Some((editor.draft.pending_rev, now + PREVIEW_DELAY));
        if let Some(id) = editor.inspected.clone() {
            editor.fields = fields_of(&editor.draft, &id);
            if let Some(spec) = editor
                .draft
                .doc
                .graph
                .node(&id)
                .map(|node| node.spec.clone())
            {
                crate::automation_step_fields::sync_schema_json(&mut editor.step, &spec);
            }
        }
    }

    /// The canvas in edit mode.
    pub fn automation_flow_event(&mut self, event: FlowEvent) {
        let Some(editor) = self.automations.editor.as_ref() else {
            return;
        };
        let (graph, layout) = (editor.draft.doc.graph.clone(), editor.draft.layout.clone());
        match event {
            // A box selects cards without opening one (`selectionOnDrag`).
            FlowEvent::Select(Some(Selection::Cards(_))) => {}
            FlowEvent::Select(selection) => {
                self.automation_commit_fields();
                let card = match selection {
                    Some(Selection::Card(id)) => Some(id),
                    _ => None,
                };
                self.automation_inspect(card);
            }
            FlowEvent::Moved { id, at } => {
                let moved = BTreeMap::from([(
                    id,
                    NodePosition {
                        x: f64::from(at[0]),
                        y: f64::from(at[1]),
                    },
                )]);
                if let Some(patch) = move_patch(&graph, &layout, &moved) {
                    self.edit_apply(Vec::new(), patch);
                }
            }
            FlowEvent::Connect { from, port, to } => {
                let Ok(port) = serde_json::from_value::<Port>(Value::String(port)) else {
                    return;
                };
                let edge = Edge { from, port, to };
                if let Some(refusal) = refuse_connect(&graph, &edge) {
                    self.toast_later_text(refusal.message());
                    return;
                }
                self.edit_apply(vec![Op::Connect { edge }], LayoutPatch::new());
            }
        }
    }

    pub fn automation_inspect(&mut self, card: Option<String>) {
        let id = card.as_deref().unwrap_or("");
        let mcp = self.automations.editor.as_ref().and_then(|editor| {
            match &editor.draft.doc.graph.node(id)?.spec {
                NodeSpec::McpTool {
                    server_id, tool, ..
                } => Some((server_id.clone(), tool.clone())),
                _ => None,
            }
        });
        let schema = mcp.as_ref().and_then(|(server_id, tool)| {
            crate::automation_step_fields::tool_input_schema(
                &self.chat.acp.mcp_tools,
                server_id,
                tool,
            )
        });
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.inspected != card {
            editor.menu = None;
            editor.schema_open = false;
        }
        editor.step = crate::automation_step_fields::load(&editor.draft, id);
        if let Some(schema) = schema {
            crate::automation_step_fields::ensure_schema_args(&mut editor.step, &schema);
        }
        editor.fields = if id.is_empty() {
            Fields::default()
        } else {
            fields_of(&editor.draft, id)
        };
        editor.inspected = card;
    }

    /// The inspector's text into the draft, as one `update_node` or `set_trigger`.
    pub fn automation_commit_fields(&mut self) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        let id = editor.fields.card.clone();
        if id.is_empty() || id == TRIGGER {
            if id == TRIGGER {
                let trigger = match &editor.draft.doc.trigger {
                    Trigger::Schedule {
                        schedule:
                            Schedule::Every {
                                anchor_ms,
                                every_ms,
                            },
                    } => {
                        let minutes = editor.fields.a.text.trim().parse::<f64>().ok();
                        Trigger::Schedule {
                            schedule: Schedule::Every {
                                every_ms: minutes
                                    .map_or(*every_ms, |m| (m * 60_000.0).round() as u64),
                                anchor_ms: *anchor_ms,
                            },
                        }
                    }
                    Trigger::Schedule {
                        schedule: Schedule::Cron { .. },
                    } => Trigger::Schedule {
                        schedule: Schedule::Cron {
                            expr: editor.fields.a.text.clone(),
                            timezone: editor.fields.b.text.clone(),
                        },
                    },
                    Trigger::Schedule {
                        schedule: Schedule::At { at },
                    } => {
                        let offset = crate::automations_view::offset_min();
                        let shown = model::automations::format::local_input(*at, offset);
                        let next = if editor.fields.a.text.trim() == shown {
                            *at
                        } else {
                            model::automations::format::parse_local_input(
                                editor.fields.a.text.trim(),
                                offset,
                            )
                            .unwrap_or(*at)
                        };
                        Trigger::Schedule {
                            schedule: Schedule::At { at: next },
                        }
                    }
                    other => other.clone(),
                };
                if trigger != editor.draft.doc.trigger {
                    self.edit_apply(vec![Op::SetTrigger { trigger }], LayoutPatch::new());
                }
            }
            return;
        }
        let Some(node) = editor.draft.doc.graph.node(&id) else {
            return;
        };
        let mut spec = spec_from(&node.spec, &editor.fields);
        let schema = match &spec {
            NodeSpec::McpTool {
                server_id, tool, ..
            } => crate::automation_step_fields::tool_input_schema(
                &self.chat.acp.mcp_tools,
                server_id,
                tool,
            ),
            _ => None,
        };
        if let Some(schema) = &schema {
            crate::automation_step_fields::ensure_schema_args(&mut editor.step, schema);
        }
        crate::automation_step_fields::apply(&mut spec, &editor.step, schema.as_ref());
        let label = editor.fields.label.text.trim().to_owned();
        let label = (!label.is_empty() && label != node.label).then_some(label);
        let changed = spec != node.spec;
        let spec = changed.then_some(spec);
        if label.is_some() || spec.is_some() {
            self.edit_apply(vec![Op::UpdateNode { id, label, spec }], LayoutPatch::new());
        }
    }

    /// A choice the inspector makes at once (a method, an operator, a trigger kind).
    pub fn automation_set_spec(&mut self, id: &str, change: impl FnOnce(&mut NodeSpec)) {
        self.automation_commit_fields();
        let Some(node) = self
            .automations
            .editor
            .as_ref()
            .and_then(|e| e.draft.doc.graph.node(id))
        else {
            return;
        };
        let mut spec = node.spec.clone();
        change(&mut spec);
        if spec != node.spec {
            let id = id.to_owned();
            self.edit_apply(
                vec![Op::UpdateNode {
                    id: id.clone(),
                    label: None,
                    spec: Some(spec),
                }],
                LayoutPatch::new(),
            );
            self.sync_inspected_schema_json(&id);
        }
    }

    /// The schema JSON box shows the spec after a kind change, Add field, or undo.
    fn sync_inspected_schema_json(&mut self, id: &str) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.inspected.as_deref() != Some(id) {
            return;
        }
        let Some(spec) = editor
            .draft
            .doc
            .graph
            .node(id)
            .map(|node| node.spec.clone())
        else {
            return;
        };
        crate::automation_step_fields::sync_schema_json(&mut editor.step, &spec);
    }

    pub fn automation_toggle_menu(&mut self, id: &'static str) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        editor.menu = if editor.menu == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    pub fn automation_close_menu(&mut self) {
        if let Some(editor) = self.automations.editor.as_mut() {
            editor.menu = None;
        }
    }

    pub fn automation_set_trigger(&mut self, trigger: Trigger) {
        let same = self
            .automations
            .editor
            .as_ref()
            .is_none_or(|e| e.draft.doc.trigger == trigger);
        if !same && self.edit_apply(vec![Op::SetTrigger { trigger }], LayoutPatch::new()) {
            self.automation_inspect(Some(TRIGGER.to_owned()));
        }
    }

    /// Deletes the selected cards or edge (`removeSelected`); React's editor asks nothing
    /// (Undo brings it back), and the trigger stays.
    pub fn automation_delete_selected(&mut self) {
        let Some(editor) = self.automations.editor.as_ref() else {
            return;
        };
        if editor.saving {
            return;
        }
        let (graph, layout) = (editor.draft.doc.graph.clone(), editor.draft.layout.clone());
        let (nodes, edges): (Vec<String>, Vec<Edge>) = match &editor.flow.selection {
            Some(Selection::Card(id)) if id != TRIGGER => (vec![id.clone()], Vec::new()),
            Some(Selection::Cards(ids)) => (
                ids.iter().filter(|id| *id != TRIGGER).cloned().collect(),
                Vec::new(),
            ),
            Some(Selection::Wire(key)) => (
                Vec::new(),
                graph
                    .edges
                    .iter()
                    .filter(|e| e.key() == *key)
                    .cloned()
                    .collect(),
            ),
            _ => return,
        };
        let (ops, patch) = remove_gesture(&graph, &layout, &nodes, &edges);
        if !ops.is_empty() && self.edit_apply(ops, patch) {
            if let Some(editor) = self.automations.editor.as_mut() {
                editor.flow.selection = None;
            }
            self.automation_inspect(None);
        }
    }

    /// Adds a row for each schema property of the open MCP step.
    ///
    /// The tool list can arrive after the card is open. The form then uses the
    /// schema, so the rows have to exist before the next paint.
    pub(crate) fn seed_open_mcp_schema(&mut self) -> bool {
        let Some((server_id, tool)) = self.automations.editor.as_ref().and_then(|editor| {
            let id = editor.inspected.as_deref()?;
            match &editor.draft.doc.graph.node(id)?.spec {
                NodeSpec::McpTool {
                    server_id, tool, ..
                } => Some((server_id.clone(), tool.clone())),
                _ => None,
            }
        }) else {
            return false;
        };
        let Some(schema) = crate::automation_step_fields::tool_input_schema(
            &self.chat.acp.mcp_tools,
            &server_id,
            &tool,
        ) else {
            return false;
        };
        let Some(editor) = self.automations.editor.as_mut() else {
            return false;
        };
        let before = editor.step.args.len();
        crate::automation_step_fields::ensure_schema_args(&mut editor.step, &schema);
        editor.step.args.len() != before
    }

    /// Sends the dry run once the gestures settle.
    pub(crate) fn automation_editor_tick(&mut self, now: f64) -> Option<f64> {
        let editor = self.automations.editor.as_mut()?;
        let (rev, due) = editor.preview_due?;
        if rev != editor.draft.pending_rev {
            editor.preview_due = None;
            return None;
        }
        if now < due {
            return Some(due);
        }
        editor.preview_due = None;
        let ops = editor.draft.pending_ops();
        if ops.is_empty() || editor.saving {
            return None;
        }
        let base = &editor.draft.base;
        let call = Call::PreviewOps {
            id: base.id.clone(),
            base_revision: base.revision,
            ops,
        };
        self.edit_send(call, EditFetch::Preview { pending_rev: rev });
        None
    }

    pub fn automation_save(&mut self) {
        self.automation_commit_fields();
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        if editor.saving || !editor.draft.dirty() {
            return;
        }
        editor.saving = true;
        let base = editor.draft.base.clone();
        let ops = editor.draft.pending_ops();
        if ops.is_empty() {
            self.edit_send(
                Call::Get { id: base.id },
                EditFetch::Head {
                    then: AfterHead::SaveLayout,
                },
            );
        } else {
            self.edit_send(
                Call::ApplyOps {
                    id: base.id,
                    base_revision: base.revision,
                    ops,
                },
                EditFetch::Save,
            );
        }
    }

    pub fn automation_editor_approve(&mut self) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        editor.approving = true;
        let (id, revision) = (editor.draft.base.id.clone(), editor.draft.base.revision);
        self.edit_send(Call::Approve { id, revision }, EditFetch::Approve);
    }

    /// The positions this draft moved, onto `head`'s layout.
    fn save_layout(&mut self, head: &Automation) {
        let Some(editor) = self.automations.editor.as_ref() else {
            return;
        };
        let changed = draft::changed_positions(&editor.draft.base.layout, &editor.draft.layout);
        if changed.is_empty() {
            self.edit_saved(head.clone(), None);
            return;
        }
        let layout = draft::patch_layout(&head.layout, &changed);
        self.edit_send(
            Call::SetLayout {
                id: head.id.clone(),
                layout,
            },
            EditFetch::Layout {
                changed,
                saved: Box::new(head.clone()),
            },
        );
    }

    fn edit_saved(&mut self, automation: Automation, requeue: Option<LayoutPatch>) {
        let Some(editor) = self.automations.editor.as_mut() else {
            return;
        };
        let issues = editor.draft.issues.clone();
        log::info!(
            "[automations] saved {} ops: revision {}",
            editor.draft.pending_ops().len(),
            automation.revision
        );
        editor.draft = draft::reduce(&editor.draft, Action::Saved { automation, issues });
        if let Some(layout) = requeue {
            editor.draft = draft::reduce(&editor.draft, Action::Requeue(layout));
        }
        editor.saving = false;
        self.automations_reload();
    }

    fn rebase(&mut self) {
        let Some(editor) = self.automations.editor.as_ref() else {
            return;
        };
        let id = editor.draft.base.id.clone();
        self.edit_send(
            Call::Get { id },
            EditFetch::Head {
                then: AfterHead::Rebase,
            },
        );
    }

    /// Sends a call for the open editor's automation; its reply names that automation.
    fn edit_send(&mut self, call: Call, fetch: EditFetch) {
        let Some(id) = self
            .automations
            .editor
            .as_ref()
            .map(|e| e.draft.base.id.clone())
        else {
            return;
        };
        self.automation_send(call, AutoFetch::Edit(id, fetch));
    }

    /// A reply for the editor of automation `id`; one for an editor since closed or opened on
    /// another automation is dropped, so it cannot rebase or save into that one.
    pub(crate) fn automation_edit_replied(
        &mut self,
        id: String,
        tag: EditFetch,
        result: Result<Value, HttpError>,
    ) {
        let open = self
            .automations
            .editor
            .as_ref()
            .map(|e| e.draft.base.id.as_str());
        if open != Some(id.as_str()) {
            log::info!("[automations] dropped an editor reply: its editor is gone");
            return;
        }
        match tag {
            EditFetch::Preview { pending_rev } => {
                let current = self
                    .automations
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.draft.pending_rev == pending_rev && !e.saving);
                if !current {
                    return;
                }
                match result {
                    Ok(data) => match serde_json::from_value::<Detail>(data) {
                        Ok(detail) => {
                            let editor = self.automations.editor.as_mut().expect("editor");
                            if detail.automation.graph != editor.draft.doc.graph {
                                log::warn!("[automations] local op mirror drifted from the host");
                            }
                            editor.refusal = None;
                            editor.draft = draft::reduce(
                                &editor.draft,
                                Action::Previewed {
                                    pending_rev,
                                    issues: detail.issues,
                                },
                            );
                        }
                        Err(e) => log::warn!(
                            "[automations] preview_ops returned an unexpected shape: {e}"
                        ),
                    },
                    Err(e) => {
                        let (text, code) = message(&e);
                        if code.as_deref() == Some("revision_conflict") {
                            self.rebase();
                        } else {
                            log::warn!("[automations] dry run refused: {text}");
                            let editor = self.automations.editor.as_mut().expect("editor");
                            editor.refusal = Some((pending_rev, text));
                        }
                    }
                }
            }
            EditFetch::Save => match result {
                Ok(data) => match serde_json::from_value::<ApplyOpsResult>(data) {
                    Ok(saved) => {
                        if let Some(editor) = self.automations.editor.as_mut() {
                            editor.draft.issues = saved.issues.clone();
                        }
                        self.save_layout(&saved.automation);
                    }
                    Err(e) => self.edit_failed(&format!("Could not save: unexpected reply: {e}")),
                },
                Err(e) => {
                    let (text, code) = message(&e);
                    if code.as_deref() == Some("revision_conflict") {
                        if let Some(editor) = self.automations.editor.as_mut() {
                            editor.saving = false;
                        }
                        self.rebase();
                    } else {
                        self.edit_failed(&format!("Could not save: {text}"));
                    }
                }
            },
            EditFetch::Head { then } => {
                let head: Result<Detail, String> = decode("get", result);
                match (then, head) {
                    (_, Err(e)) => {
                        self.edit_failed(&format!("Could not load the latest version: {e}"))
                    }
                    (AfterHead::Rebase, Ok(head)) => {
                        let editor = self.automations.editor.as_mut().expect("editor");
                        let by = editor.by.clone();
                        editor.saving = false;
                        editor.draft = draft::reduce(
                            &editor.draft,
                            Action::Rebased {
                                automation: head.automation,
                                issues: head.issues,
                                by,
                            },
                        );
                    }
                    (AfterHead::SaveLayout, Ok(head)) => {
                        let base = self
                            .automations
                            .editor
                            .as_ref()
                            .map(|e| e.draft.base.revision);
                        if Some(head.automation.revision) != base {
                            if let Some(editor) = self.automations.editor.as_mut() {
                                editor.saving = false;
                            }
                            self.rebase();
                        } else {
                            self.save_layout(&head.automation);
                        }
                    }
                }
            }
            EditFetch::Layout { changed, saved } => {
                match decode::<Automation>("set_layout", result) {
                    Ok(automation) => self.edit_saved(automation, None),
                    Err(e) => {
                        self.toast_error(&format!("Saved, but the positions were not: {e}"), "");
                        self.edit_saved(*saved, Some(changed));
                    }
                }
            }
            EditFetch::Approve => {
                if let Some(editor) = self.automations.editor.as_mut() {
                    editor.approving = false;
                }
                if let Err(e) = result {
                    self.toast_error(&format!("Could not approve: {}", message(&e).0), "");
                }
                self.automations_reload();
            }
        }
    }

    fn edit_failed(&mut self, text: &str) {
        if let Some(editor) = self.automations.editor.as_mut() {
            editor.saving = false;
        }
        self.toast_error(text, "");
    }
}
