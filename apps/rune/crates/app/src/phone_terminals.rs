//! The phone drawer's Terminals section (`MobileDrawerSectionList`'s terminals list): the open
//! terminal tabs of the project's panes, each a row that shows its tab, with an inline Rename
//! and a Close. The workspace tab bar is hidden on a phone, so these rows are how a terminal is
//! reached, renamed and closed. The footer's primary pill becomes New terminal.

use model::workspace::Tab;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::{DRAWER, State};

/// The rename field's key.
pub const RENAME_FIELD: &str = "drawer-terminal-rename";

/// The section the drawer's list shows (`MobileSection`; GitHub opens its own sheet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Chats,
    Terminals,
    Editors,
}

/// One terminal row: its pane, its tab and its PTY.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalRow {
    pub pane: String,
    pub tab: String,
    pub terminal: String,
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The terminal tabs of every pane, in pane then tab order (`paneTabs`).
pub fn rows(s: &State) -> Vec<TerminalRow> {
    model::workspace::leaves(s.workspace.root())
        .into_iter()
        .flat_map(|leaf| {
            leaf.tabs.iter().filter_map(move |tab| match tab {
                Tab::Terminal { terminal_id, .. } => Some(TerminalRow {
                    pane: leaf.id.clone(),
                    tab: tab.id().to_owned(),
                    terminal: terminal_id.clone(),
                }),
                _ => None,
            })
        })
        .collect()
}

/// The active pane's active tab (`activeTabId`).
fn active_tab(s: &State) -> Option<String> {
    let pane = &s.workspace.tree().active_pane_id;
    model::workspace::leaves(s.workspace.root())
        .into_iter()
        .find(|leaf| leaf.id == *pane)
        .and_then(|leaf| leaf.active_tab_id.clone())
}

/// The list under the section tabs.
pub fn list(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let rows = rows(s);
    let mut list = col()
        .key("drawer-terminals")
        .w_full()
        .px(8.0)
        .pt(8.0)
        .pb(8.0)
        .gap(2.0);
    if rows.is_empty() {
        // `my-auto … text-center text-sm`, at the phone's 15 px floor.
        return list.grow(1.0).center().child(
            text("No open terminals")
                .font(sans(15.0, 400.0, 22.0))
                .color(c.muted_foreground)
                .px(16.0)
                .py(24.0),
        );
    }
    list = list.role("group").label("Terminals");
    let active = active_tab(s);
    for r in rows {
        list = list.child(terminal_row(
            s,
            t,
            &r,
            active.as_deref() == Some(r.tab.as_str()),
        ));
    }
    list
}

fn terminal_row(s: &State, t: &'static Tokens, r: &TerminalRow, active: bool) -> El {
    let c = &t.colors;
    let name = s.terms.names.get(&r.terminal).cloned();
    let spoken = name.clone().unwrap_or_else(|| "terminal".to_owned());
    let shown = name.unwrap_or_else(|| "Terminal".to_owned());
    let (pane, tab) = (r.pane.clone(), r.tab.clone());
    let mut select = row()
        .key(format!("drawer-terminal-{}", r.tab))
        .role("button")
        .label(shown.clone())
        .grow(1.0)
        .min_w(0.0)
        .min_h(TOUCH)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .radius(TOUCH / 2.0)
        .child(
            icon(glyph("TerminalSquare"), 16.0)
                .color(c.foreground)
                .a11y_hidden(),
        )
        .child(
            text(shown.clone())
                .font(sans(16.0, 400.0, 24.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .on_press(move |s: &mut State| s.drawer_select_terminal(&pane, &tab));
    if active {
        select = select.fill(c.secondary).focus_selected(true);
    }
    let renaming = s.phone.rename.as_ref().filter(|(id, _)| *id == r.terminal);
    let rename = match renaming {
        Some((_, edit)) => rename_field(t, edit, &spoken),
        None => {
            let (terminal, current) = (r.terminal.clone(), shown);
            mobile::icon_button(t, glyph("Edit"), &format!("Rename {spoken}"))
                .key(format!("drawer-terminal-rename-{}", r.terminal))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    s.drawer_start_rename(&terminal, &current, tx)
                })
        }
    };
    let tab = r.tab.clone();
    let close = mobile::icon_button(t, glyph("X"), &format!("Close {spoken}"))
        .key(format!("drawer-terminal-close-{}", r.tab))
        .on_press(move |s: &mut State| s.drawer_close_terminal(&tab));
    row()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(select)
        .child(rename)
        .child(close)
}

/// The inline rename field (`min-h-11 w-28 … text-base`): Return saves, Escape cancels.
fn rename_field(t: &Tokens, edit: &TextEdit, spoken: &str) -> El {
    let c = &t.colors;
    text_input(edit, sans(16.0, 400.0, 24.0))
        .single_line()
        .key(RENAME_FIELD)
        .label(format!("Rename {spoken}"))
        .color(c.foreground)
        .w(112.0)
        .h(TOUCH)
        .px(8.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.border)
        .on_edit(|s: &mut State| {
            if let Some((_, edit)) = &mut s.phone.rename {
                edit
            } else {
                &mut s.terms.spare_edit
            }
        })
        .on_submit(|s: &mut State, _tx: &mut Tx| s.drawer_end_rename(true))
        .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            if matches!(key.key, Key::Escape) {
                s.drawer_end_rename(false);
                return true;
            }
            false
        })
}

impl State {
    /// The ☰ button: the drawer opens on the active tab's section (`sectionForTab`): a
    /// terminal's is Terminals, an editor, diff, browser or canvas tab's is Editors.
    pub(crate) fn open_drawer(&mut self) {
        let active =
            model::workspace::query(&self.workspace.store, model::workspace::Query::GetActiveTab);
        self.phone.section = match active {
            model::workspace::Reply::Tab(Some(Tab::Terminal { .. })) => Section::Terminals,
            model::workspace::Reply::Tab(Some(ref tab))
                if crate::phone_editors::is_editor_kind(tab) =>
            {
                Section::Editors
            }
            _ => Section::Chats,
        };
        self.drawer_end_rename(true);
        self.overlays.open(DRAWER);
    }

    /// A row's press: its tab shows and the drawer closes.
    pub(crate) fn drawer_select_terminal(&mut self, pane: &str, tab: &str) {
        self.drawer_end_rename(true);
        // A quick chat over the workspace would keep hiding the tab.
        self.leave_quick_view("drawer-terminal");
        // Snapshots over the workspace would keep hiding it too.
        self.route = crate::Route::Workspace;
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
        self.workspace.select(pane, tab);
        self.close(DRAWER);
    }

    /// The row's Close (`closePaneTab`): the tab goes as its tab bar ✕ would, through "Close
    /// Terminal" while `confirmTerminalClose` is on. The active pane and tab stay where they
    /// are. A confirm makes the drawer get out of its way (`onConfirmOpened`).
    pub(crate) fn drawer_close_terminal(&mut self, tab: &str) {
        self.drawer_end_rename(true);
        log::info!("[phone] closing a terminal from the drawer");
        self.sync_terminal_close_setting();
        self.workspace.close(tab);
        if self.workspace.confirm_terminal.is_some() {
            // Before the confirm takes its place on the stack: closing the drawer closes what
            // opened above it.
            self.close(DRAWER);
        }
        self.sync_terminal_close_setting();
    }

    /// The drawer's section tabs: a rename still open is kept, as on blur.
    pub(crate) fn drawer_section(&mut self, section: Section) {
        self.drawer_end_rename(true);
        self.phone.section = section;
    }

    /// Rename: the field opens holding the current name.
    pub(crate) fn drawer_start_rename(&mut self, terminal: &str, current: &str, tx: &mut Tx) {
        // Another row's rename open: that field loses focus first, which keeps its text.
        self.drawer_end_rename(true);
        let mut edit = TextEdit::new(current);
        edit.anchor = 0;
        edit.focus = current.len();
        self.phone.rename = Some((terminal.to_owned(), edit));
        tx.focus_when_shown(RENAME_FIELD, false);
    }

    /// Return, or any other drawer action (React's field commits on blur, `endRename('commit',
    /// 'leave')`), saves a non-blank name (`renameTerminal`); Escape keeps the old one.
    pub(crate) fn drawer_end_rename(&mut self, commit: bool) {
        let Some((terminal, edit)) = self.phone.rename.take() else {
            return;
        };
        let name = edit.text.trim();
        if commit && !name.is_empty() && !terminal.is_empty() {
            self.terms.names.insert(terminal, name.to_owned());
        }
    }

    /// New terminal, from the Terminals section's footer pill.
    pub(crate) fn drawer_new_terminal(&mut self) {
        self.drawer_end_rename(true);
        self.close(DRAWER);
        self.leave_quick_view("drawer-new-terminal");
        self.route = crate::Route::Workspace;
        self.new_terminal(None);
    }

    /// The drawer's Git history button: the project's Git History tab, the same one a repeat
    /// press activates again. The main project folder, not the worktree the switcher picked.
    /// A quick chat or Snapshots would hide the tab, so both get out of the way.
    pub(crate) fn drawer_open_git_history(&mut self) {
        let Some(cwd) = self
            .active_project()
            .and_then(|p| p.path.clone())
            .filter(|path| !path.trim().is_empty())
        else {
            return;
        };
        self.drawer_end_rename(true);
        self.close(DRAWER);
        self.leave_ssh_workspace_if_open();
        self.leave_quick_view("drawer-git-history");
        // A fullscreen pane would keep the active pane on itself, as a terminal row avoids.
        if self.workspace.tree().fullscreen_pane_id.is_some() {
            self.workspace
                .step(model::workspace::Event::ClearFullscreenPane);
        }
        log::info!("[phone] opening git history");
        self.workspace
            .step(model::workspace::Event::AddGitHistoryTab(cwd, None));
        self.route = crate::Route::Workspace;
    }
}

#[cfg(test)]
#[path = "phone_terminals_tests.rs"]
mod tests;
