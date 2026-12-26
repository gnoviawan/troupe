//! The text field menu (`GlobalContextMenu`): a right-click, the Menu key or Shift+F10 on a
//! text field opens Copy and Cut, then Paste and Select All, with their shortcuts, drawn by the
//! app as React draws it (a `w-48` context menu) instead of the platform's own field menu.
//!
//! Copy needs a selection; Cut needs a selection too. A password field copies and cuts nothing,
//! as a browser's does. The row acts on the field that was right-clicked and hands it the
//! keyboard again, as `runAction` re-focuses the saved element.
//!
//! A field takes the menu with [`FieldMenu::on_edit_menu`] in place of `on_edit`. Its handler
//! is typed by the field's own state, which can be a part of the app's this crate does not know,
//! so the request waits in this thread until the app's overlay layer draws it with [`build`].
//! A row focuses the field again and sends it the Edit command as typed, so the field's own key,
//! change and paste hooks run as they do for the shortcut.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, Key, KeyEvent, Mods, PointerPress, TextEdit, Tx};
use theme::Tokens;

use super::{Menu, MenuItem};

/// The menu's key: its surface is `text-field-menu-menu`.
pub const MENU: &str = "text-field-menu";

/// One open menu: where it opened and what its field allowed then.
#[derive(Clone)]
struct Request {
    /// The window it opened in, which alone draws and closes it.
    window: String,
    at: PointerPress,
    selected: bool,
    /// The field's key, to give it the keyboard back after a row runs.
    field: Option<String>,
}

impl Request {
    fn is_here(&self) -> bool {
        crate::window::is_current(&self.window)
    }
}

thread_local! {
    static OPEN: RefCell<Option<Request>> = const { RefCell::new(None) };
}

/// Whether a text field menu is open.
pub fn is_open() -> bool {
    OPEN.with(|o| o.borrow().as_ref().is_some_and(Request::is_here))
}

/// Closes the menu without running a row.
pub fn close() {
    OPEN.with(|o| {
        o.borrow_mut().take_if(|r| r.is_here());
    });
}

/// Closes the menu, without running a row, only when it was opened on a field whose key
/// starts with `prefix`: a list that rebuilds its positional keys closes only its own menu.
pub fn close_on(prefix: &str) {
    OPEN.with(|o| {
        let mut open = o.borrow_mut();
        if open.as_ref().filter(|r| r.is_here()).and_then(|r| r.field.as_deref()).is_some_and(|f| f.starts_with(prefix)) {
            *open = None;
        }
    });
}

fn pin<S, F: for<'a> Fn(&'a mut S) -> &'a mut TextEdit>(f: F) -> F {
    f
}

/// `on_edit` plus the text field menu on a secondary press.
pub trait FieldMenu {
    /// [`El::on_edit`], and a right-click (or the Menu key) opens the text field menu.
    fn on_edit_menu<S: 'static>(self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> El;
}

impl FieldMenu for El {
    fn on_edit_menu<S: 'static>(self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> El {
        let f = Rc::new(f);
        let edit = f.clone();
        self.on_edit(pin(move |s: &mut S| edit(s))).on_secondary_press_local(move |s: &mut S, p, tx: &mut Tx| {
            let at = p.window();
            // The Menu key and Shift+F10 press at the field's bottom-left, on its edge, where a
            // hit test finds what lies below it. They are the only presses at local x 0; those
            // test the field's left edge halfway down instead, and the menu still opens below.
            let hit = if p.x <= 0.0 { (p.window_x + 2.0, p.window_y - p.y / 2.0) } else { (at.x, at.y) };
            let e = f(s);
            let (a, b) = e.range();
            let selected = a != b && !e.is_secure();
            log::debug!("text field menu: open (selection: {selected})");
            OPEN.with(|o| *o.borrow_mut() = Some(Request { window: tx.window_key().unwrap_or_default().to_owned(), at, selected, field: None }));
            // The field takes the keyboard, as a browser's right-click focuses it, so the menu
            // hands focus back to it when it closes; a row focuses it again by its key.
            // Interactive targets only: a passive decoration drawn over the field, such as a
            // search icon, is not the field the press went to.
            tx.element_at_with(hit.0, hit.1, rune::Pick::new().interactive(true), |_: &mut S, picked, tx| {
                let key = picked.and_then(|p| p.key().map(str::to_owned));
                let Some(k) = key else {
                    // A row acts through the field's key; without one it could not act, so no
                    // menu is better than one whose rows do nothing.
                    log::warn!("text field menu: the field has no key, so no menu opens");
                    OPEN.with(|o| *o.borrow_mut() = None);
                    return;
                };
                tx.focus(k.clone(), false);
                let key = Some(k);
                OPEN.with(|o| {
                    if let Some(r) = o.borrow_mut().as_mut() {
                        r.field = key;
                    }
                });
            });
        })
    }
}

/// `SHORTCUT_MOD`: ⌘ on macOS, Ctrl elsewhere.
fn shortcut(letter: char) -> String {
    let m = if rune::KeyPlatform::current() == rune::KeyPlatform::Mac { "⌘" } else { "Ctrl" };
    format!("{m}+{letter}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

/// The Edit command a row sends, as typed: ⌘ on macOS, Ctrl elsewhere.
fn command(letter: char) -> KeyEvent {
    KeyEvent { key: Key::Command(letter), mods: Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::default() } }
}

/// Runs `action` on the field the menu opened on: the field takes the keyboard again and gets
/// the Edit command as if typed, so its own key, change and paste hooks see it (`runAction`
/// re-focuses the saved element and runs `execCommand` there).
fn run<S: 'static>(tx: &mut Tx, action: Action) {
    // Another window may have opened its menu since this row was drawn.
    let window = tx.window_key().unwrap_or_default().to_owned();
    let Some(req) = OPEN.with(|o| o.borrow_mut().take_if(|r| r.window == window)) else {
        return;
    };
    let Some(field) = req.field else {
        log::warn!("text field menu: {action:?} found no field to act on");
        return;
    };
    log::debug!("text field menu: {action:?}");
    tx.focus(field.clone(), false);
    match action {
        Action::Copy => tx.send_key(command('c')),
        Action::Cut => tx.send_key(command('x')),
        Action::SelectAll => tx.send_key(command('a')),
        // A paste lands on the field focused when it was asked for, and the menu still has
        // the keyboard in this handler. The field's own paste runs once the clipboard answers,
        // by which time it has the keyboard back, so its paste hook sees it as a typed paste.
        // The paste is for this field only: when focus left it before the clipboard answered (a
        // browser can wait seconds on its permission prompt), it is dropped, not pasted elsewhere.
        Action::Paste => tx.read_clipboard(move |_: &mut S, _, tx| {
            if tx.focused() == Some(field.as_str()) {
                tx.request_paste();
            } else {
                log::debug!("text field menu: focus left the field before the clipboard answered, so the paste is dropped");
            }
        }),
    }
}

/// Mounts the open text field menu in `layer`, at the press that opened it.
pub fn build<S: 'static>(t: &Tokens, layer: &mut Vec<El>) {
    let Some(req) = OPEN.with(|o| o.borrow().clone().filter(Request::is_here)) else {
        return;
    };
    let row = |label: &str, letter: char, enabled: bool, action: Action| {
        MenuItem::new(label)
            .shortcut(shortcut(letter))
            .disabled(!enabled)
            .on_select_tx(move |_: &mut S, tx: &mut Tx| run::<S>(tx, action))
    };
    let window = req.window.clone();
    Menu::new(MENU)
        .width(192.0)
        .at(Some(req.at))
        // Another window may have drawn since: the menu closes by the window it is in.
        .on_close(move |_: &mut S| {
            OPEN.with(|o| {
                o.borrow_mut().take_if(|r| r.window == window);
            });
        })
        .item(row("Copy", 'C', req.selected, Action::Copy))
        .item(row("Cut", 'X', req.selected, Action::Cut))
        .separator()
        .item(row("Paste", 'V', true, Action::Paste))
        .item(row("Select All", 'A', true, Action::SelectAll))
        .build(t, layer, rune::el());
}

#[cfg(test)]
#[path = "text_menu_tests.rs"]
mod tests;
