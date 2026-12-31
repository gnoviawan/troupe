//! The rail's forms: the new group modal (`NewGroupModal`; the new project modal is
//! `new_project_view`) and the inline rename field a project or group row turns into.

use ui::overlay::FieldMenu as _;
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, text, text_input};
use theme::Tokens;
use ui::overlay::Modal;
use ui::type_::{TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::rail::*;

/// The key of the inline rename field.
pub const RENAME_FIELD: &str = "rail-rename-field";

/// The modals' text field (`bg-secondary border rounded px-3 py-1.5 text-sm`).
fn field(t: &Tokens, edit: &TextEdit, placeholder: &str, label: &str) -> El {
    let c = &t.colors;
    text_input(edit, TEXT_SM)
        .single_line()
        .align_y(rune::Align::Center)
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .px(12.0)
        .py(7.0)
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, c.border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

/// A field's caption (`block text-xs font-medium text-muted-foreground mb-1`).
fn caption(t: &Tokens, label: &str) -> El {
    text(label.to_owned())
        .font(TEXT_XS_MEDIUM)
        .color(t.colors.muted_foreground)
        .mb(4.0)
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, window_h: f32, layer: &mut Vec<El>) {
    crate::new_project_view::build(s, t, phone, window_h, layer);
    new_group(s, t, layer);
}

fn new_group(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.overlays.is_open(NEW_GROUP) {
        return;
    }
    let can_create = !s.rail.group_name.text.trim().is_empty();
    let name = field(
        t,
        &s.rail.group_name,
        "Enter group name…",
        "Group folder name",
    )
    .key("group-name")
    .autofocus()
    .on_edit_menu(|s: &mut State| &mut s.rail.group_name)
    .on_submit(|s: &mut State, _tx: &mut Tx| s.create_group());
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("cancel")
        .on_press(|s: &mut State| s.close(NEW_GROUP));
    let create = Button::new("Create")
        .size(ButtonSize::Sm)
        .disabled(!can_create)
        .build(t)
        .key("create")
        .on_press(|s: &mut State| s.create_group());
    Modal::new(NEW_GROUP, "Create new group")
        .child(
            col()
                .w_full()
                .child(caption(t, "Group folder name"))
                .child(name),
        )
        .footer(cancel)
        .footer(create)
        .open(true)
        .keep_typed(ui::overlay::typed([&s.rail.group_name]))
        .on_close(|s: &mut State| s.close(NEW_GROUP))
        .build(t, layer);
}

/// The inline rename field a row shows in place of its name: Return saves, Escape cancels.
pub fn rename_field(t: &Tokens, edit: &TextEdit) -> El {
    let c = &t.colors;
    text_input(edit, TEXT_XS)
        .single_line()
        .align_y(rune::Align::Center)
        .key(RENAME_FIELD)
        .label("Rename")
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(24.0)
        .px(6.0)
        .radius(4.0)
        .fill(c.card)
        .border(1.0, c.border)
        .on_edit_menu(|s: &mut State| {
            &mut s
                .rail
                .rename
                .get_or_insert_with(|| Rename {
                    target: Paint::Project(String::new()),
                    edit: TextEdit::new(""),
                })
                .edit
        })
        .on_submit(|s: &mut State, _tx: &mut Tx| s.save_rename())
        .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            if matches!(key.key, Key::Escape) {
                s.rail.rename = None;
                return true;
            }
            false
        })
}

/// A chat row's rename field (`RailChatRenameField`), for project and quick chats: 30 px
/// tall, inset 8 px, Return or focus leaving it saves, and Escape cancels.
pub fn chat_rename_field(t: &Tokens, edit: &TextEdit, title: &str) -> El {
    let c = &t.colors;
    rune::el().w_full().px(8.0).child(
        rename_field(t, edit)
            .label(format!("Rename {title}"))
            .w_full()
            .h(30.0)
            .px(8.0)
            .radius(6.0)
            .fill(c.background),
    )
}

/// A chat folder's rename field (`RailChatFolderRenameField`): 30 px tall, from the chat rows'
/// fill (22 px in) to 8 px from the end; Return or focus leaving it saves, Escape cancels.
pub fn folder_rename_field(t: &Tokens, edit: &TextEdit, name: &str) -> El {
    let c = &t.colors;
    rune::el().w_full().pl(22.0).pr(8.0).child(
        rename_field(t, edit)
            .label(format!("Rename folder {name}"))
            .w_full()
            .h(30.0)
            .px(8.0)
            .radius(6.0)
            .fill(c.background),
    )
}

impl State {
    /// `onBlur={() => onSave(id)}` on the chat rename field: once the field has
    /// held focus, focus anywhere else saves like Return. Escape and Return already closed the
    /// field, so they never reach here. True when it saved.
    pub(crate) fn chat_rename_blur_tick(&mut self, focused: Option<&str>) -> bool {
        if !self.rail.rename.as_ref().is_some_and(|r| matches!(r.target, Paint::Chat(_) | Paint::Folder(_))) {
            self.rail.rename_focused = false;
            return false;
        }
        if focused == Some(RENAME_FIELD) {
            self.rail.rename_focused = true;
            return false;
        }
        if !self.rail.rename_focused {
            return false;
        }
        self.rail.rename_focused = false;
        log::info!("[rail] the rename field lost focus; saving");
        self.save_rename();
        true
    }

    fn create_group(&mut self) {
        let name = self.rail.group_name.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let project = self.rail.group_for.take();
        let out = model::projects::step(
            &mut self.session.projects,
            ProjectEvent::AddGroup(name),
            &mut crate::sync::Uuid,
        );
        if let (Some(project), Some(id)) = (project, out.reply.as_ref().and_then(|v| v.as_str())) {
            self.projects_step(ProjectEvent::MoveProjectToGroup(
                project,
                Some(id.to_owned()),
                None,
            ));
        }
        self.projects_step(ProjectEvent::PersistProjectPrefs);
        self.close(NEW_GROUP);
    }

    /// Opens a chat row's rename field holding `shown`, the title the row shows (a folded
    /// chain shows its root's title, not its newest session's).
    pub fn start_chat_rename(&mut self, session_id: &str, shown: &str, tx: &mut Tx) {
        if self.session.chats.get(session_id).is_none() {
            return;
        }
        log::info!("[chat-rename] rename field opened");
        let mut edit = TextEdit::new(shown);
        edit.anchor = 0;
        edit.focus = shown.len();
        self.rail.rename = Some(Rename { target: Paint::Chat(session_id.to_owned()), edit });
        self.rail.rename_shown = Some(shown.to_owned());
        self.rail.rename_focused = false;
        // A collapsed rail draws the field in its chat peek.
        self.open_peek_for_chat(session_id);
        tx.focus_when_shown(RENAME_FIELD, false);
    }

    /// Turns a row's name into the rename field, holding the current name.
    pub fn start_rename(&mut self, target: Paint, tx: &mut Tx) {
        let name = match &target {
            Paint::Project(id) => self
                .session.projects
                .store
                .projects
                .iter()
                .find(|p| p.id == *id)
                .map(|p| p.name.clone()),
            Paint::Group(id) => self
                .session.projects
                .store
                .groups
                .iter()
                .find(|g| g.id == *id)
                .map(|g| g.name.clone()),
            Paint::Chat(id) => self.session.chats.get(id).map(|c| c.title.clone()),
            Paint::Folder(id) => self
                .session
                .sidebar
                .shown()
                .and_then(|l| l.folders.get(id))
                .map(|f| f.name.clone()),
        };
        let Some(name) = name else { return };
        let mut edit = TextEdit::new(&name);
        edit.anchor = 0;
        edit.focus = name.len();
        self.rail.rename = Some(Rename { target, edit });
        self.rail.rename_shown = None;
        self.rail.rename_focused = false;
        tx.focus_when_shown(RENAME_FIELD, false);
    }

    fn save_rename(&mut self) {
        let Some(Rename { target, edit }) = self.rail.rename.take() else {
            return;
        };
        let shown = self.rail.rename_shown.take();
        if let Paint::Chat(id) = &target {
            // `renameChat`: trims, and a blank or unchanged title does nothing. `onSave`: a
            // refusal goes back to the title stored on this session (`storedTitleOf`); an
            // unchanged edit compares with the title the row showed.
            let previous = self.session.chats.get(id).map(|c| c.title.clone()).unwrap_or_default();
            let shown = shown.unwrap_or_else(|| previous.clone());
            self.rename_chat(id, &edit.text, &previous, &shown);
            return;
        }
        if let Paint::Folder(id) = &target {
            self.rename_chat_folder(id, &edit.text);
            return;
        }
        let name = edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        match target {
            Paint::Project(id) => self.projects_step(ProjectEvent::UpdateProject(
                id,
                ProjectUpdates {
                    name: Some(name),
                    ..Default::default()
                },
            )),
            Paint::Group(id) => self.group_step(ProjectEvent::RenameGroup(id, name)),
            Paint::Chat(_) | Paint::Folder(_) => {}
        }
    }
}
