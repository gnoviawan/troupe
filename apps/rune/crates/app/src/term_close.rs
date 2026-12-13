//! "Close Terminal" (`WorkspaceCloseDialogs`' terminal confirm, `useTerminalClose`): while the
//! `confirmTerminalClose` setting is on, closing a terminal tab from its tab bar ✕, the
//! `closeTab` key or the phone drawer asks first, with "Don't ask again when closing
//! terminals". The workspace holds the waiting tab; this draws the dialog and runs its answer.

use model::workspace::Tab;
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::type_::sans;

use crate::State;

/// The dialog's key.
pub const KEY: &str = "close-terminal";

/// The "Don't ask again" box.
fn remember(t: &Tokens, checked: bool, phone: bool) -> El {
    // A phone's 44 px touch floor and 15 px text; the desktop's compact row.
    let (min_h, size, line) = if phone { (44.0, 15.0, 22.0) } else { (24.0, 12.0, 16.0) };
    row()
        .key("close-terminal-remember")
        .role("checkbox")
        .label("Don't ask again when closing terminals")
        .checked(checked)
        .focusable(true)
        .gap(8.0)
        .min_h(min_h)
        .items_center()
        .child(ui::git::checkbox(t, checked, false))
        .child(text("Don't ask again when closing terminals").font(sans(size, 400.0, line)).color(t.colors.muted_foreground))
        .on_press(|s: &mut State| s.session.terms.close_remember = !s.session.terms.close_remember)
}

/// The open confirm, pushed onto `layer`.
pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(tab) = s.session.workspace.confirm_terminal.as_deref() else { return };
    let terminal = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find_map(|t| match t {
            Tab::Terminal { terminal_id, .. } if t.id() == tab => Some(terminal_id.clone()),
            _ => None,
        });
    let name = terminal.and_then(|id| s.session.terms.names.get(&id).cloned()).unwrap_or_else(|| "this terminal".to_owned());
    ConfirmDialog::new(
        KEY,
        "Close Terminal",
        format!("Are you sure you want to close \"{name}\"? Any running processes will be terminated."),
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Close")
    .cancel_label("Cancel")
    .extra(remember(t, s.session.terms.close_remember, phone))
    .open(true)
    .on_cancel(|s: &mut State| s.cancel_terminal_close())
    .on_confirm(|s: &mut State| s.confirm_terminal_close())
    .build(t, layer);
}

impl State {
    /// Keeps the workspace's terminal confirm in step with `confirmTerminalClose` (on unless
    /// the record says `false`, as its default is `true`).
    pub(crate) fn sync_terminal_close_setting(&mut self) {
        self.session.workspace.confirm_terminal_close = self.settings.get("confirmTerminalClose") != &Value::Bool(false);
        // The confirm is an overlay, so the phone's Back (`close_top`) and the back stack
        // cancel it; a confirm that went away unanswered (a project switch) takes its box
        // and its overlay with it.
        let open = self.overlays.is_open(KEY);
        if self.session.workspace.confirm_terminal.is_some() {
            if !open {
                self.overlays.open(KEY);
            }
        } else {
            self.session.terms.close_remember = false;
            if open {
                self.close(KEY);
            }
        }
    }

    /// Close: "Don't ask again" turns the setting off, then the tab closes.
    pub(crate) fn confirm_terminal_close(&mut self) {
        if std::mem::take(&mut self.session.terms.close_remember) {
            self.set_setting("confirmTerminalClose", json!(false));
        }
        log::info!("[term] closing a terminal after its confirm");
        self.session.workspace.close_terminal_confirmed();
        self.close(KEY);
    }

    pub(crate) fn cancel_terminal_close(&mut self) {
        self.session.terms.close_remember = false;
        self.session.workspace.cancel_terminal_close();
        self.close(KEY);
    }
}
