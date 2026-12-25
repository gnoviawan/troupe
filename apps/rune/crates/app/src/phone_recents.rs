//! The drawer's Recents (`MobileRecentsList`): the open chats under Active, the rest grouped
//! Today, Yesterday and Earlier by when each was created, every row showing that time; and a
//! row's actions sheet (`MobileRecentsActionsSheet`): Rename for a quick chat, Copy chat
//! reference, Close chat for an open chat, and Delete chat.

use ui::overlay::FieldMenu as _;
use model::chats::Chat;
use model::phone_shell::{self, Group};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text, text_input};
use serde_json::{Value, json};
use std::borrow::Cow;
use theme::Tokens;
use troupe_protocol::ws::WsRequestType;
use ui::mobile::{self, TOUCH};
use ui::type_::{TEXT_BASE, TEXT_TOUCH};

use crate::phone::{RECENTS, glyph, sheet};
use crate::{DRAWER, State, ids, rail, rail_menus};

/// The actions sheet's rename field.
pub const RENAME_FIELD: &str = "recents-rename-field";

/// The open chat tabs of the workspace on screen: (tab id, session id), in tree order. The
/// quick chat view's chat has no tab, so it is not one (`paneTabs`).
pub(crate) fn open_chat_tabs(s: &State) -> Vec<(String, String)> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } => Some((id.clone(), session_id.clone())),
            _ => None,
        })
        .collect()
}

/// The project's Recents, grouped; empty when the project has no chat matching the search.
pub(crate) fn project_groups(s: &State, t: &'static Tokens, chats: Vec<&Chat>) -> Vec<El> {
    let open = open_chat_tabs(s);
    let items: Vec<(&Chat, f64)> = chats.into_iter().map(|c| (c, c.created_at)).collect();
    let is_open = |c: &&Chat| open.iter().any(|(_, id)| c.shows(id));
    let now = ids::now_ms();
    let days = ids::days(now);
    let mut out = Vec::new();
    for (i, (group, members)) in phone_shell::group_recents(&items, is_open, days).into_iter().enumerate() {
        let heading = mobile::section(t, group.label(), None).key(format!("recents-group-{}", group.label().to_lowercase()));
        out.push(if i == 0 { heading } else { heading.mt(8.0) });
        let mut list = col().w_full().role("group").label(group.label());
        for chat in members {
            list = list.child(row_view(s, t, chat, group == Group::Active));
        }
        out.push(list);
    }
    out
}

/// A Recents row (`RecentsRowShell`): the agent glyph (or stack), the title, the live status,
/// the created time, and ⋯. The chat on screen is a filled pill.
pub(crate) fn row_view(s: &State, t: &'static Tokens, chat: &Chat, open: bool) -> El {
    let c = &t.colors;
    let sheet_row = chat.clone();
    let target = chat.clone();
    let facts = crate::rail_live_view::chat_facts(s, chat);
    let now = ids::now_ms();
    let at = chat.created_at;
    let time = phone_shell::created_label(at, ids::days(now), &ids::clock_time(at), &ids::short_date(at, now));
    let status = ui::shell::phone_chat_status(t, facts.state).map(|e| e.key("recent-status"));
    let on_screen = crate::phone_header::header_chat(s).is_some_and(|id| chat.shows(&id));
    let mut line = row()
        .key(format!("recent-{}", chat.session_id))
        .w_full()
        .h(TOUCH)
        .pl(24.0)
        .pr(8.0)
        .gap(12.0)
        .items_center()
        .radius(22.0)
        .child(crate::rail_live_view::chat_icon(s, t, chat, c.background, 14.0, true))
        .child(
            focus_on_open(text(chat.label().to_owned()), on_screen)
                .font(TEXT_BASE)
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .grow(1.0)
                .role("button")
                .label(crate::rail_live_view::phone_label(chat, &facts, &time))
                .focus_selected(on_screen)
                .on_press(move |s: &mut State| s.recents_open(&target, open)),
        )
        .children(status);
    if !time.is_empty() {
        line = line.child(text(time).font(TEXT_TOUCH).color(c.muted_foreground));
    }
    if on_screen {
        line = line.fill(c.secondary);
    }
    line.child(
        mobile::icon_button(t, glyph("MoreHorizontal"), &format!("More actions for {}", chat.label()))
            .key("actions")
            .on_press(move |s: &mut State| {
                s.recents_end_rename(true);
                s.phone.chat = Some(sheet_row.session_id.clone());
                s.phone.chat_row = Some(sheet_row.clone());
                s.overlays.open(RECENTS);
            }),
    )
}

/// The row actions sheet.
pub(crate) fn actions_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let (Some(listed), Some(chat)) = (s.recents_row(), s.recents_sheet_row()) else {
        return;
    };
    let c = &t.colors;
    let id = chat.session_id.clone();
    let mut rows: Vec<El> = Vec::new();
    // Rename: project and quick chats (the host stores the chat's local alias); an older chat
    // is read-only.
    if crate::rail_menus::can_rename(&chat) {
        rows.push(match &s.phone.chat_rename {
            Some(edit) => rename_field(t, edit, chat.label()),
            None => {
                let current = chat.label().to_owned();
                mobile::sheet_row(t, glyph("Edit"), "Rename chat", false)
                    .key("recents-rename")
                    .on_press(move |s: &mut State, tx: &mut Tx| s.recents_start_rename(&current, tx))
            }
        });
    }
    let reference = rail_menus::chat_reference(s, &chat);
    let copied = id.clone();
    rows.push(mobile::sheet_row(t, glyph("Copy"), "Copy chat reference", false).key("recents-copy").on_press(
        move |s: &mut State, tx: &mut Tx| {
            tx.copy(reference.clone());
            s.close(RECENTS);
            s.toasts.push(s.now, ui::overlay::ToastKind::Success, "Chat reference copied", Some(&copied));
        },
    ));
    if let Some((tab, _)) = open_chat_tabs(s).into_iter().find(|(_, session)| chat.shows(session)) {
        rows.push(mobile::sheet_row(t, glyph("X"), "Close chat", false).key("recents-close").on_press(move |s: &mut State| {
            s.close(RECENTS);
            s.recents_close_chat(&tab);
        }));
    }
    let (delete_id, delete_row) = (id.clone(), listed.into_owned());
    sheet(RECENTS, chat.label().to_owned(), s)
        .child(col().w_full().gap(0.0).items_stretch().children(rows))
        .child(el().w_full().h(0.5).fill(c.border).my(4.0))
        .child(mobile::sheet_row(t, glyph("Trash2"), "Delete chat", true).key("recents-delete").on_press(move |s: &mut State| {
            s.close(RECENTS);
            s.rail.chat = Some(delete_id.clone());
            s.rail.chat_row = Some(delete_row.clone());
            s.overlays.open(rail::DELETE_CHAT);
            s.rail.delete_from_recents = true;
        }))
        .build(t, window, layer);
}

/// The inline rename field, as tall as a row: Return saves, Escape cancels.
fn rename_field(t: &Tokens, edit: &TextEdit, title: &str) -> El {
    let c = &t.colors;
    el().w_full().px(8.0).child(
        text_input(edit, TEXT_BASE)
            .single_line()
            .align_y(rune::Align::Center)
            .key(RENAME_FIELD)
            .label(format!("Rename {title}"))
            .color(c.foreground)
            .w_full()
            .min_h(TOUCH)
            .px(12.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .on_edit_menu(|s: &mut State| s.phone.chat_rename.get_or_insert_with(TextEdit::default))
            .on_submit(|s: &mut State, _tx: &mut Tx| {
                if s.recents_end_rename(true) {
                    s.close(RECENTS);
                }
            })
            .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
                if matches!(key.key, Key::Escape) {
                    s.recents_end_rename(false);
                    return true;
                }
                false
            }),
    )
}

/// The title the host last stored for a chat being renamed, and where it came from
/// (`titleSource`, `local_alias` for the user's own): what a refused rename puts back.
#[derive(Clone, Debug)]
pub(crate) struct Confirmed {
    pub title: String,
    pub source: Option<String>,
}

/// `titleSource` of a title the user chose.
const LOCAL_ALIAS: &str = "local_alias";

impl State {
    /// The Recents sheet's row.
    pub(crate) fn recents_row(&self) -> Option<Cow<'_, Chat>> {
        self.listed_row(self.phone.chat.as_deref()?, self.phone.chat_row.as_ref())
    }

    /// The sheet's row, a renamable chat's title read from its newest session now (React's
    /// `indexedActionsTitle`), so a rename here or on another device shows while it is open.
    /// An untitled newest session keeps the folded title the row showed.
    pub(crate) fn recents_sheet_row(&self) -> Option<Cow<'_, Chat>> {
        let row = self.recents_row()?;
        let live = crate::rail_menus::can_rename(&row)
            .then(|| self.session.chats.get(&row.session_id))
            .flatten()
            .map(|c| c.title.as_str());
        Some(match live.filter(|title| !title.is_empty() && *title != row.title) {
            Some(title) => Cow::Owned(Chat { title: title.to_owned(), ..row.into_owned() }),
            None => row,
        })
    }

    /// A row's press: the open tab on any session of the row's chat shows, any other chat
    /// opens; the drawer closes.
    pub(crate) fn recents_open(&mut self, row: &Chat, open: bool) {
        self.close(DRAWER);
        if open && let Some((tab, session)) = open_chat_tabs(self).into_iter().find(|(_, s)| row.shows(s)) {
            self.chat_open_asked(&session);
            self.leave_quick_view("mobile-recents");
            self.route = crate::Route::Workspace;
            if let Some(leaf) = model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab) {
                let pane = leaf.id.clone();
                // A fullscreen pane would keep the active pane on itself.
                if self.session.workspace.tree().fullscreen_pane_id.as_deref().is_some_and(|full| full != pane) {
                    self.session.workspace.step(model::workspace::Event::ClearFullscreenPane);
                }
                self.session.workspace.select(&pane, &tab);
            }
            return;
        }
        self.open_chat(&row.session_id);
    }

    /// Close chat (`closePaneTab`): the tab goes as its ✕ would; the host stops the idle agent
    /// on its own schedule.
    pub(crate) fn recents_close_chat(&mut self, tab: &str) {
        log::info!("[phone] closing a chat from Recents");
        self.session.workspace.close(tab);
    }

    /// Rename chat: the field opens holding the current title.
    fn recents_start_rename(&mut self, current: &str, tx: &mut Tx) {
        let mut edit = TextEdit::new(current);
        edit.anchor = 0;
        edit.focus = current.len();
        self.phone.chat_rename = Some(edit);
        tx.focus_when_shown(RENAME_FIELD, false);
    }

    /// Ends the edit; with `commit`, stores a real new title. True when it stored one. The
    /// sheet closing commits too, as React's field does on blur.
    pub(crate) fn recents_end_rename(&mut self, commit: bool) -> bool {
        let Some(edit) = self.phone.chat_rename.take() else { return false };
        let Some(row) = self.recents_sheet_row().map(Cow::into_owned) else { return false };
        let previous = self.session.chats.get(&row.session_id).map_or_else(|| row.title.clone(), |c| c.title.clone());
        commit && self.rename_chat(&row.session_id, &edit.text, &previous, &row.title)
    }

    /// `renameChat`: the new title shows at once and goes to the host (`rename_session`, the
    /// chat's local alias, for project and quick chats). A blank title, or one equal to `shown`
    /// (the title the row showed), does nothing. A refusal goes back to `previous`, the title
    /// stored on this session.
    pub(crate) fn rename_chat(&mut self, session_id: &str, next: &str, previous: &str, shown: &str) -> bool {
        // `String.trim`, so a title of U+FEFF alone is blank and U+0085 is kept.
        let title = model::js_trim(next);
        if self.session.chats.get(session_id).is_none() || title.is_empty() || title == shown {
            return false;
        }
        self.phone.rename_seq += 1;
        let seq = self.phone.rename_seq;
        // Only the first request in a run remembers the title the host last stored, and
        // whether it was the user's own.
        let confirmed = self.phone.renaming.get(session_id).map_or_else(
            || Confirmed {
                title: previous.to_owned(),
                source: self.session.chats.get(session_id).and_then(|c| c.title_source.clone()),
            },
            |(_, c)| c.clone(),
        );
        self.phone.renaming.insert(session_id.to_owned(), (seq, confirmed));
        // Provisionally the user's own, so a folded chain shows it at once (`localAlias`).
        self.set_chat_title(session_id, title);
        self.set_title_source(session_id, Some(LOCAL_ALIAS.to_owned()));
        log::info!("[chat-rename] renaming a chat");
        self.call(
            WsRequestType::RenameSession,
            json!({ "sessionId": session_id, "title": title }),
            crate::sync::Pending::RenameChat(session_id.to_owned(), seq, title.to_owned()),
        );
        true
    }

    /// The host's answer to a rename of `title`. The title the host stored (`stored`, trimmed
    /// and bounded by the host; `title` from an older host) shows for the newest request and
    /// becomes the one a later refusal goes back to; a refusal puts back the title the host last
    /// stored, but only for the newest request, so an older failure never undoes a newer title.
    pub(crate) fn chat_renamed(
        &mut self,
        session_id: &str,
        seq: u64,
        title: &str,
        ok: Result<Option<String>, String>,
    ) {
        let newest = self.phone.renaming.get(session_id).is_some_and(|(n, _)| *n == seq);
        match ok {
            Ok(stored) => {
                let canonical = stored.filter(|t| !t.is_empty()).unwrap_or_else(|| title.to_owned());
                if newest {
                    self.phone.renaming.remove(session_id);
                    // Always, even when unchanged: a list refresh may have landed in between.
                    self.set_chat_title(session_id, &canonical);
                    self.set_title_source(session_id, Some(LOCAL_ALIAS.to_owned()));
                } else if let Some((_, confirmed)) = self.phone.renaming.get_mut(session_id) {
                    // A superseded stored rename is still the user's own title.
                    *confirmed = Confirmed { title: canonical, source: Some(LOCAL_ALIAS.to_owned()) };
                }
            }
            Err(message) => {
                log::warn!("[chat-rename] renaming a chat failed: {message}");
                self.toast_error("Could not rename the chat. Try again.", "");
                if newest && let Some((_, confirmed)) = self.phone.renaming.remove(session_id) {
                    self.set_chat_title(session_id, &confirmed.title);
                    self.set_title_source(session_id, confirmed.source);
                }
            }
        }
    }

    /// Sets the listed chat's `titleSource` (`local_alias` marks the user's own title).
    fn set_title_source(&mut self, session_id: &str, source: Option<String>) {
        if let Some(chat) = self.session.chats.list_mut().iter_mut().find(|c| c.session_id == session_id) {
            chat.title_source = source;
        }
    }

    /// The title in the chat list, the session index and the open session record
    /// (`setChatTitle`), so an open tab's label follows a rename and its rollback.
    fn set_chat_title(&mut self, session_id: &str, title: &str) {
        if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) {
            session.title = Some(title.to_owned());
        }
        if let Some(chat) = self.session.chats.list_mut().iter_mut().find(|c| c.session_id == session_id) {
            chat.title = title.to_owned();
        }
        for entry in &mut self.session.chat.acp.session_index {
            if entry.get("id").and_then(Value::as_str) == Some(session_id) {
                entry.insert("title".to_owned(), Value::String(title.to_owned()));
            }
        }
    }
}

#[cfg(test)]
#[path = "phone_recents_tests.rs"]
mod tests;

/// `onOpenAutoFocus` of the drawer: the open drawer lands on the row on screen
/// (`aria-current`), never on the chat search, so the phone keeps its keyboard down (#2525).
pub(crate) fn focus_on_open(e: El, current: bool) -> El {
    if current { e.focusable(true).autofocus() } else { e }
}
