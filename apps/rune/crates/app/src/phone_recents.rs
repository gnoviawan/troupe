//! The drawer's Recents (`MobileRecentsList`): the open chats under Active, the rest grouped
//! Today, Yesterday and Earlier by when each was created, every row showing that time; and a
//! row's actions sheet (`MobileRecentsActionsSheet`): Rename for a quick chat, Copy chat
//! reference, Close chat for an open chat, and Delete chat.

use model::chats::Chat;
use model::phone_shell::{self, Group};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text, text_input};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsRequestType;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::phone::{RECENTS, glyph, sheet};
use crate::{DRAWER, State, ids, rail, rail_menus};

/// The actions sheet's rename field.
pub const RENAME_FIELD: &str = "recents-rename-field";

/// The open chat tabs of the workspace on screen: (tab id, session id), in tree order. The
/// quick chat view's chat has no tab, so it is not one (`paneTabs`).
pub(crate) fn open_chat_tabs(s: &State) -> Vec<(String, String)> {
    model::workspace::leaves(s.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } => {
                Some((id.clone(), session_id.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The project's Recents, grouped; empty when the project has no chat matching the search.
pub(crate) fn project_groups(s: &State, t: &'static Tokens, chats: Vec<&Chat>) -> Vec<El> {
    let open = open_chat_tabs(s);
    let items: Vec<(&Chat, f64)> = chats.into_iter().map(|c| (c, c.created_at)).collect();
    let is_open = |c: &&Chat| open.iter().any(|(_, id)| *id == c.session_id);
    let now = ids::now_ms();
    let days = ids::days(now);
    let mut out = Vec::new();
    for (i, (group, members)) in phone_shell::group_recents(&items, is_open, days)
        .into_iter()
        .enumerate()
    {
        let heading = mobile::section(t, group.label(), None)
            .key(format!("recents-group-{}", group.label().to_lowercase()));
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
    let id = chat.session_id.clone();
    let target = chat.session_id.clone();
    let facts = crate::rail_live_view::chat_facts(s, chat);
    let now = ids::now_ms();
    let at = chat.created_at;
    let time = phone_shell::created_label(
        at,
        ids::days(now),
        &ids::clock_time(at),
        &ids::short_date(at, now),
    );
    let status = ui::shell::phone_chat_status(t, facts.state).map(|e| e.key("recent-status"));
    let on_screen = crate::phone::header_chat(s).as_deref() == Some(chat.session_id.as_str());
    let mut line = row()
        .key(format!("recent-{}", chat.session_id))
        .w_full()
        .h(TOUCH)
        .pl(24.0)
        .pr(8.0)
        .gap(12.0)
        .items_center()
        .radius(22.0)
        .child(crate::rail_live_view::chat_icon(
            s,
            t,
            chat,
            c.background,
            14.0,
            true,
        ))
        .child(
            text(chat.label().to_owned())
                .font(sans(16.0, 400.0, 24.0))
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
        line = line.child(
            text(time)
                .font(sans(15.0, 400.0, 20.0))
                .color(c.muted_foreground),
        );
    }
    if on_screen {
        line = line.fill(c.secondary);
    }
    line.child(
        mobile::icon_button(
            t,
            glyph("MoreHorizontal"),
            &format!("More actions for {}", chat.label()),
        )
        .key("actions")
        .on_press(move |s: &mut State| {
            s.recents_end_rename(true);
            s.phone.chat = Some(id.clone());
            s.overlays.open(RECENTS);
        }),
    )
}

/// The row actions sheet.
pub(crate) fn actions_sheet(
    s: &State,
    t: &'static Tokens,
    window: (f32, f32),
    layer: &mut Vec<El>,
) {
    let Some(chat) = s.phone.chat.as_ref().and_then(|id| s.chats.get(id)) else {
        return;
    };
    let c = &t.colors;
    let id = chat.session_id.clone();
    let mut rows: Vec<El> = Vec::new();
    // Rename: quick chats only (the host stores a quick chat's local alias).
    if chat.is_quick() {
        rows.push(match &s.phone.chat_rename {
            Some(edit) => rename_field(t, edit, chat.label()),
            None => {
                let current = chat.label().to_owned();
                mobile::sheet_row(t, glyph("Edit"), "Rename chat", false)
                    .key("recents-rename")
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        s.recents_start_rename(&current, tx)
                    })
            }
        });
    }
    let reference = rail_menus::chat_reference(s, &id);
    let copied = id.clone();
    rows.push(
        mobile::sheet_row(t, glyph("Copy"), "Copy chat reference", false)
            .key("recents-copy")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                tx.copy(reference.clone());
                s.close(RECENTS);
                s.toasts.push(
                    s.now,
                    ui::overlay::ToastKind::Success,
                    "Chat reference copied",
                    Some(&copied),
                );
            }),
    );
    if let Some((tab, _)) = open_chat_tabs(s)
        .into_iter()
        .find(|(_, session)| *session == id)
    {
        rows.push(
            mobile::sheet_row(t, glyph("X"), "Close chat", false)
                .key("recents-close")
                .on_press(move |s: &mut State| {
                    s.close(RECENTS);
                    s.recents_close_chat(&tab);
                }),
        );
    }
    let delete_id = id.clone();
    sheet(RECENTS, chat.label().to_owned(), s)
        .child(col().w_full().gap(0.0).items_stretch().children(rows))
        .child(el().w_full().h(0.5).fill(c.border).my(4.0))
        .child(
            mobile::sheet_row(t, glyph("Trash2"), "Delete chat", true)
                .key("recents-delete")
                .on_press(move |s: &mut State| {
                    s.close(RECENTS);
                    s.rail.chat = Some(delete_id.clone());
                    s.overlays.open(rail::DELETE_CHAT);
                    s.rail.delete_from_recents = true;
                }),
        )
        .build(t, window, layer);
}

/// The inline rename field, as tall as a row: Return saves, Escape cancels.
fn rename_field(t: &Tokens, edit: &TextEdit, title: &str) -> El {
    let c = &t.colors;
    el().w_full().px(8.0).child(
        text_input(edit, sans(16.0, 400.0, 24.0))
            .single_line()
            .key(RENAME_FIELD)
            .label(format!("Rename {title}"))
            .color(c.foreground)
            .w_full()
            .min_h(TOUCH)
            .px(12.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .on_edit(|s: &mut State| s.phone.chat_rename.get_or_insert_with(TextEdit::default))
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

impl State {
    /// A row's press: an open chat's tab shows, any other chat opens; the drawer closes.
    pub(crate) fn recents_open(&mut self, session_id: &str, open: bool) {
        self.close(DRAWER);
        if open
            && let Some((tab, _)) = open_chat_tabs(self)
                .into_iter()
                .find(|(_, s)| s == session_id)
        {
            self.leave_quick_view("mobile-recents");
            self.route = crate::Route::Workspace;
            if let Some(leaf) =
                model::workspace::find_pane_containing_tab(self.workspace.root(), &tab)
            {
                let pane = leaf.id.clone();
                // A fullscreen pane would keep the active pane on itself.
                if self
                    .workspace
                    .tree()
                    .fullscreen_pane_id
                    .as_deref()
                    .is_some_and(|full| full != pane)
                {
                    self.workspace
                        .step(model::workspace::Event::ClearFullscreenPane);
                }
                self.workspace.select(&pane, &tab);
            }
            return;
        }
        self.open_chat(session_id);
    }

    /// Close chat (`closePaneTab`): the tab goes as its ✕ would; the host stops the idle agent
    /// on its own schedule.
    pub(crate) fn recents_close_chat(&mut self, tab: &str) {
        log::info!("[phone] closing a chat from Recents");
        self.workspace.close(tab);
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
        let Some(edit) = self.phone.chat_rename.take() else {
            return false;
        };
        let Some(id) = self.phone.chat.clone() else {
            return false;
        };
        commit && self.rename_quick_chat(&id, &edit.text)
    }

    /// `renameQuickChat`: the new title shows at once and goes to the host (`rename_session`,
    /// the quick chat's local alias). A blank or unchanged title does nothing.
    pub(crate) fn rename_quick_chat(&mut self, session_id: &str, next: &str) -> bool {
        // `String.trim`, so a title of U+FEFF alone is blank and U+0085 is kept.
        let title = model::js_trim(next);
        let Some(previous) = self.chats.get(session_id).map(|c| c.title.clone()) else {
            return false;
        };
        if title.is_empty() || title == previous {
            return false;
        }
        self.phone.rename_seq += 1;
        let seq = self.phone.rename_seq;
        // Only the first request in a run remembers the title the host last stored.
        let confirmed = self
            .phone
            .renaming
            .get(session_id)
            .map_or(previous, |(_, c)| c.clone());
        self.phone
            .renaming
            .insert(session_id.to_owned(), (seq, confirmed));
        self.set_chat_title(session_id, title);
        log::info!("[phone] renaming a quick chat");
        self.call(
            WsRequestType::RenameSession,
            json!({ "sessionId": session_id, "title": title }),
            crate::sync::Pending::RenameChat(session_id.to_owned(), seq, title.to_owned()),
        );
        true
    }

    /// The host's answer to a rename of `title`. A stored title becomes the one a later
    /// refusal goes back to; a refusal puts back the title the host last stored, but only for
    /// the newest request, so an older failure never undoes a newer title.
    pub(crate) fn chat_renamed(
        &mut self,
        session_id: &str,
        seq: u64,
        title: &str,
        ok: Result<(), String>,
    ) {
        let newest = self
            .phone
            .renaming
            .get(session_id)
            .is_some_and(|(n, _)| *n == seq);
        match ok {
            Ok(()) => {
                if newest {
                    self.phone.renaming.remove(session_id);
                } else if let Some((_, confirmed)) = self.phone.renaming.get_mut(session_id) {
                    title.clone_into(confirmed);
                }
            }
            Err(message) => {
                log::warn!("[phone] renaming a quick chat failed: {message}");
                self.toast_error("Could not rename the chat. Try again.", "");
                if newest && let Some((_, confirmed)) = self.phone.renaming.remove(session_id) {
                    self.set_chat_title(session_id, &confirmed);
                }
            }
        }
    }

    /// The title in the chat list, the session index and the open session record
    /// (`setChatTitle`), so an open tab's label follows a rename and its rollback.
    fn set_chat_title(&mut self, session_id: &str, title: &str) {
        if let Some(session) = self.chat.acp.sessions.get_mut(session_id) {
            session.title = Some(title.to_owned());
        }
        if let Some(chat) = self
            .chats
            .list
            .iter_mut()
            .find(|c| c.session_id == session_id)
        {
            chat.title = title.to_owned();
        }
        for entry in &mut self.chat.acp.session_index {
            if entry.get("id").and_then(Value::as_str) == Some(session_id) {
                entry.insert("title".to_owned(), Value::String(title.to_owned()));
            }
        }
    }
}

#[cfg(test)]
#[path = "phone_recents_tests.rs"]
mod tests;
