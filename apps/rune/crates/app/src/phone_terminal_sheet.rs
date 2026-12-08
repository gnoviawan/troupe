//! The phone terminal's ⋯ sheet (`MobileTerminalActionsSheet`): over a terminal the header's ⋯
//! reads "Terminal actions" and opens this sheet instead of the header More sheet. Its title is
//! the terminal's name, with "Last exit code N" under it once a command has exited; then Rename
//! terminal (an inline field in the row's place), Restart terminal, Command history, the shell
//! navigation rows the More sheet offers (Git changes, Files, Command palette, Project settings,
//! Report a bug; no New terminal, the header ✎ already is one), and Close terminal set apart
//! below a divider.

use model::workspace::{Query, Reply, Tab};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, text_input};
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::sans;

use crate::State;

/// The terminal's ⋯ sheet.
pub const TERMINAL_SHEET: &str = "phone-terminal-actions";
/// The sheet's rename field.
pub const RENAME_FIELD: &str = "terminal-sheet-rename";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The terminal tab the phone shows: its tab id and its PTY. None under a quick chat view or
/// the launcher, which cover the workspace.
pub(crate) fn shown_terminal(s: &State) -> Option<(String, String)> {
    if s.new_chat.quick.is_some() || s.workspace.tree().agent_launcher_pane_id.is_some() {
        return None;
    }
    match model::workspace::query(&s.workspace.store, Query::GetActiveTab) {
        Reply::Tab(Some(Tab::Terminal { id, terminal_id })) => Some((id, terminal_id)),
        _ => None,
    }
}

/// The header's ⋯ (`MobileShellHeader`): "Terminal actions" over a terminal, else "More".
pub(crate) fn more_button(s: &State, t: &'static Tokens) -> El {
    let button = |label: &str| {
        mobile::icon_button(t, glyph("MoreHorizontal"), label).key("phone-more-button")
    };
    if shown_terminal(s).is_some() {
        return button("Terminal actions").on_press(|s: &mut State| s.open_terminal_actions());
    }
    button("More").on_press(|s: &mut State| s.overlays.open(crate::phone::MORE))
}

/// `terminalName`: the terminal's name, else "Terminal".
fn terminal_name(s: &State, terminal: &str) -> String {
    s.terms
        .names
        .get(terminal)
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| "Terminal".to_owned())
}

/// The sheet, while a terminal shows (React renders it only over a terminal tab).
pub(crate) fn actions_sheet(
    s: &State,
    t: &'static Tokens,
    window: (f32, f32),
    layer: &mut Vec<El>,
) {
    let Some((tab, terminal)) = shown_terminal(s) else {
        return;
    };
    let c = &t.colors;
    let name = terminal_name(s, &terminal);
    let mut rows: Vec<El> = Vec::new();
    // Only once a command has exited: before that there is nothing to say.
    if let Some(code) = s
        .terms
        .sessions
        .get(&terminal)
        .and_then(|x| x.last_exit_code)
    {
        // `SHEET_SUBTITLE_CLASS_NAME` (`text-xs`) is 15/24 on a touch phone (the phone text floor).
        rows.push(
            rune::row()
                .key("terminal-sheet-exit-code")
                .w_full()
                .justify_center()
                .pb(8.0)
                .child(
                    rune::text(format!("Last exit code {code}"))
                        .font(sans(15.0, 400.0, 24.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        );
    }
    rows.push(
        match s
            .phone
            .terminal_rename
            .as_ref()
            .filter(|(id, _)| *id == terminal)
        {
            Some((_, edit)) => rename_field(t, edit, &name),
            None => {
                let (id, current) = (terminal.clone(), name.clone());
                mobile::sheet_row(t, glyph("Edit"), "Rename terminal", false)
                    .key("terminal-sheet-rename-row")
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        s.terminal_sheet_start_rename(&id, &current, tx)
                    })
            }
        },
    );
    let restart = terminal.clone();
    rows.push(choose(
        t,
        "RotateCcw",
        "Restart terminal",
        "terminal-sheet-restart",
        move |s| s.restart_terminal(&restart),
    ));
    rows.push(choose(
        t,
        "History",
        "Command history",
        "terminal-sheet-history",
        State::open_command_history,
    ));
    // The More sheet's navigation rows, in its order, without New terminal.
    let project = s.active_project().is_some();
    if project {
        rows.push(choose(
            t,
            "GitBranch",
            "Git changes",
            "terminal-sheet-git",
            |s| s.open_git_sheet(None),
        ));
        rows.push(choose(
            t,
            "Folder2",
            "Files",
            "terminal-sheet-files",
            State::open_files,
        ));
    }
    rows.push(choose(
        t,
        "Search",
        "Command palette",
        "terminal-sheet-palette",
        |s| s.open_palette(true),
    ));
    if project {
        rows.push(choose(
            t,
            "Settings",
            "Project settings",
            "terminal-sheet-project-settings",
            |s| s.open_project_settings(None, None),
        ));
    }
    rows.push(choose(
        t,
        "Bug",
        "Report a bug",
        "terminal-sheet-bug",
        State::open_bug_report,
    ));
    let close = mobile::sheet_row(t, glyph("X"), "Close terminal", true)
        .key("terminal-sheet-close")
        .on_press(move |s: &mut State| {
            s.close(TERMINAL_SHEET);
            s.close_terminal_tab(&tab);
        });
    crate::phone::sheet(TERMINAL_SHEET, name, s)
        .child(col().w_full().gap(0.0).items_stretch().children(rows))
        .child(
            el().key("terminal-sheet-divider")
                .w_full()
                .h(0.5)
                .fill(c.border)
                .my(4.0),
        )
        .child(close)
        .build(t, window, layer);
}

/// A row that closes the sheet, then acts (`choose`): a rename still open is kept first, as
/// the field's blur would.
fn choose(
    t: &'static Tokens,
    icon: &str,
    label: &str,
    key: &'static str,
    run: impl Fn(&mut State) + 'static,
) -> El {
    mobile::sheet_row(t, glyph(icon), label, false)
        .key(key)
        .on_press(move |s: &mut State| {
            s.close(TERMINAL_SHEET);
            run(s);
        })
}

/// The inline rename field, exactly as tall as a row: Return saves (a real new name closes
/// the sheet, a blank one keeps it open), Escape drops the edit and closes the sheet.
fn rename_field(t: &Tokens, edit: &TextEdit, name: &str) -> El {
    let c = &t.colors;
    el().w_full().px(8.0).child(
        text_input(edit, sans(16.0, 400.0, 24.0))
            .single_line()
            .key(RENAME_FIELD)
            .label(format!("Rename {name}"))
            .color(c.foreground)
            .w_full()
            .min_h(TOUCH)
            .px(12.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .on_edit(|s: &mut State| {
                if s.phone.terminal_rename.is_none() {
                    s.phone.terminal_rename = Some((String::new(), TextEdit::default()));
                }
                s.phone
                    .terminal_rename
                    .as_mut()
                    .map(|(_, edit)| edit)
                    .expect("set above")
            })
            .on_submit(|s: &mut State, _tx: &mut Tx| {
                if s.terminal_sheet_end_rename(true) {
                    s.close(TERMINAL_SHEET);
                }
            })
            .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
                if matches!(key.key, Key::Escape) {
                    s.terminal_sheet_end_rename(false);
                    s.close(TERMINAL_SHEET);
                    return true;
                }
                false
            }),
    )
}

impl State {
    /// The header's "Terminal actions".
    pub(crate) fn open_terminal_actions(&mut self) {
        self.phone.terminal_rename = None;
        self.overlays.open(TERMINAL_SHEET);
    }

    /// Each poll: the sheet leaves the back stack once no terminal shows (a notification opened
    /// a chat over it), as React's overlay registration follows `terminalSheetOpen`. Closing
    /// it keeps an open rename, as the field's blur would. True when it closed.
    pub(crate) fn terminal_sheet_tick(&mut self) -> bool {
        if !self.overlays.is_open(TERMINAL_SHEET) || shown_terminal(self).is_some() {
            return false;
        }
        log::info!("[phone] terminal actions sheet closed: no terminal shows");
        self.close(TERMINAL_SHEET);
        true
    }

    /// Rename terminal: the field takes the row's place, holding the current name.
    fn terminal_sheet_start_rename(&mut self, terminal: &str, current: &str, tx: &mut Tx) {
        let mut edit = TextEdit::new(current);
        edit.anchor = 0;
        edit.focus = current.len();
        self.phone.terminal_rename = Some((terminal.to_owned(), edit));
        tx.focus_when_shown(RENAME_FIELD, false);
    }

    /// Ends the edit; with `commit`, a non-blank name renames the terminal (`renameTerminal`).
    /// True when it did. The sheet closing commits too, as React's field does on blur.
    pub(crate) fn terminal_sheet_end_rename(&mut self, commit: bool) -> bool {
        let Some((terminal, edit)) = self.phone.terminal_rename.take() else {
            return false;
        };
        let name = edit.text.trim();
        if !commit || name.is_empty() || terminal.is_empty() {
            return false;
        }
        log::info!("[phone] renaming a terminal from its actions sheet");
        self.rename_terminal(&terminal, name);
        true
    }

    /// Close terminal (`onCloseTerminal`): the tab goes as its tab bar ✕ would, through "Close
    /// Terminal" while `confirmTerminalClose` is on.
    pub(crate) fn close_terminal_tab(&mut self, tab: &str) {
        log::info!("[phone] closing a terminal from its actions sheet");
        self.sync_terminal_close_setting();
        self.workspace.close(tab);
        self.sync_terminal_close_setting();
    }
}

#[cfg(test)]
#[path = "phone_terminal_sheet_tests.rs"]
mod tests;
