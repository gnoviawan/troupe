//! The keyboard: the 25 default shortcuts (`use-keyboard-shortcuts.ts`) dispatched from keys no
//! control claimed, and the shortcut menu (`TitleBarShortcutsPopover`) whose rows rebind one by
//! recording the next chord (`ShortcutRecorder`). Bindings persist in the shared
//! `settings/keyboard-shortcuts` record, so a rebinding survives a reload and reaches the React
//! client too.

use ui::ThinBar as _;
use ui::overlay::ModalSurface;
use model::shortcuts::{
    self, Event, KeyEvent as Chord, Platform, Shortcuts, find_conflicting_shortcut,
    format_key_for_display,
};
use rune::{El, Key, KeyEvent, Tx, col, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::type_::{MONO_XS, TEXT_SM_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM};

use crate::State;
use crate::sync::Shared;

pub const MENU: &str = "shortcut-menu";

/// The rows the shortcut menu lists, in its order (`QUICK_SHORTCUT_IDS`); `newBrowserTab` is
/// desktop-only.
const QUICK: [&str; 10] = [
    "commandPalette",
    "commandHistory",
    "newTerminal",
    "newBrowserTab",
    "sidebarToggle",
    "toggleFileExplorer",
    "settings",
    "zoomIn",
    "zoomOut",
    "zoomReset",
];

/// What a key or palette dispatch did: reached an action, or fell through with a warning in the
/// log and nothing on screen. The handler-coverage test in `handlers_tests.rs` asserts every
/// keymap id and palette row is `Handled`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Handled,
    Unhandled,
}

#[derive(Default)]
pub struct KeysUi {
    /// The shortcut whose row is recording the next chord.
    pub recording: Option<String>,
    /// A recorded chord another shortcut already holds: `(id, key, holder label)`.
    pub conflict: Option<(String, String, String)>,
    /// Every shortcut that fired, oldest first (the live check reads it).
    pub fired: Vec<&'static str>,
}

/// This build's shortcut platform: the desktop app takes the Ctrl defaults, the web client
/// the Alt ones that leave the browser's own Ctrl bindings alone.
pub fn platform() -> Platform {
    Platform {
        desktop: cfg!(not(target_arch = "wasm32")),
        mac: rune::KeyPlatform::current() == rune::KeyPlatform::Mac,
    }
}

/// A Rune key event as the browser's `KeyboardEvent` would report it, or None for a key no
/// shortcut can name.
pub fn chord(key: &KeyEvent, platform: Platform) -> Option<Chord> {
    let named = |s: &str| Some(s.to_owned());
    let (name, letter) = match &key.key {
        Key::Text(t) => (
            Some(t.clone()),
            t.chars()
                .next()
                .filter(|c| t.len() == 1 && c.is_ascii_alphabetic()),
        ),
        Key::Command(c) => (
            Some(c.to_string()),
            Some(*c).filter(char::is_ascii_alphabetic),
        ),
        Key::Enter => (named("Enter"), None),
        Key::Backspace => (named("Backspace"), None),
        Key::Delete => (named("Delete"), None),
        Key::Left => (named("ArrowLeft"), None),
        Key::Right => (named("ArrowRight"), None),
        Key::Up => (named("ArrowUp"), None),
        Key::Down => (named("ArrowDown"), None),
        Key::Home => (named("Home"), None),
        Key::End => (named("End"), None),
        Key::PageUp => (named("PageUp"), None),
        Key::PageDown => (named("PageDown"), None),
        Key::Escape => (named("Escape"), None),
        Key::Tab => (named("Tab"), None),
        Key::Function(n) => (Some(format!("F{n}")), None),
        _ => (None, None),
    };
    let m = key.mods;
    let (ctrl, meta) = if platform.mac {
        (m.ctrl, m.cmd)
    } else {
        (m.ctrl || m.cmd, m.logo && !m.ctrl)
    };
    Some(Chord {
        key: name?,
        code: letter
            .map(|c| format!("Key{}", c.to_ascii_uppercase()))
            .unwrap_or_default(),
        ctrl_key: ctrl,
        meta_key: meta,
        shift_key: m.shift,
        alt_key: m.alt,
    })
}

/// `AppSpec::on_key`: a recording row takes the key first, then Escape closes the top overlay,
/// then a shortcut fires. The theme picker's search field takes its own arrows and Return.
pub fn on_key(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    s.crew_ui.rooms.looks.person_is_here();
    if s.keys.recording.is_some() {
        record(s, key);
        return true;
    }
    if matches!(key.key, Key::Escape) && s.close_top() {
        return true;
    }
    if matches!(key.key, Key::Escape) && s.close_peek() {
        return true;
    }
    if matches!(key.key, Key::Escape) && s.close_launcher_overlay() {
        return true;
    }
    if matches!(key.key, Key::Escape) && s.close_focused_find(tx) {
        return true;
    }
    if matches!(key.key, Key::Escape) && s.close_terminal_assist() {
        return true;
    }
    if matches!(key.key, Key::Escape) && s.collapse_focused_tray(tx) {
        return true;
    }
    if s.question_key(key, tx) {
        return true;
    }
    let back_to = s.subagent_return_focus().filter(|_| matches!(key.key, Key::Escape));
    if s.subagent_key(key, tx.focused()) {
        // Escape from the chat's own surface leaves the detail for the row it ended on.
        if let Some(target) = back_to {
            tx.focus_when_shown(target, tx.focus_visible());
        }
        return true;
    }
    if matches!(key.key, Key::Escape) {
        return s.escape_hire() || s.escape_member_apps() || s.escape_chat_over_code();
    }
    let id = chord(key, s.shortcuts.platform).and_then(|chord| shortcuts::find_match(&s.shortcuts, &chord).map(|sc| sc.id.clone()));
    if let Some(id) = id {
        s.fire(&id, tx);
        return true;
    }
    // A thread window hides the workspace: its switch to Crew, projects and browser tabs take no key.
    let workspace = !matches!(s.route, crate::Route::ThreadWindow(_));
    if workspace && crate::keys_route::workspace_digit(s, key) {
        return true;
    }
    if workspace && crate::keys_route::project_digit(s, key) {
        return true;
    }
    // Cmd/Ctrl+L focuses the address bar when the active tab is a browser tab
    // (`BrowserControls`). A chat selection keeps the key on every other tab.
    if workspace && s.browser_address_key(key, tx) {
        return true;
    }
    // Cmd+L (Ctrl+L) adds a transcript selection to the chat's composer, when no app
    // shortcut has the key (`SelectionContextLayer`).
    if ui::chat::selection::is_add_shortcut(key, s.shortcuts.platform.mac) && s.can_add_selection(tx.focused()) {
        return s.add_selection_context(tx);
    }
    if ui::chat::selection::is_save_shortcut(key, s.shortcuts.platform.mac) && s.can_add_selection(tx.focused()) {
        return s.save_selection_note(tx);
    }
    if s.ssh_search_slash(key, tx) {
        return true;
    }
    false
}

fn record(s: &mut State, key: &KeyEvent) {
    let Some(id) = s.keys.recording.clone() else {
        return;
    };
    if matches!(key.key, Key::Escape) {
        s.keys.recording = None;
        s.keys.conflict = None;
        return;
    }
    let Some(chord) = chord(key, s.shortcuts.platform) else {
        return;
    };
    let normalized = shortcuts::normalize_key_event(&chord, s.shortcuts.platform);
    let only_modifiers = normalized
        .split('+')
        .all(|p| ["ctrl", "cmd", "meta", "alt", "shift"].contains(&p));
    if normalized.is_empty() || only_modifiers {
        return;
    }
    match find_conflicting_shortcut(&s.shortcuts.shortcuts, &normalized, &id) {
        Some(holder) => s.keys.conflict = Some((id, normalized, holder.label.clone())),
        None => s.rebind(&id, normalized),
    }
}

impl State {
    /// Binds `id` to `key`, saves the bindings and stops recording.
    pub fn rebind(&mut self, id: &str, key: String) {
        shortcuts::step(
            &mut self.shortcuts,
            Event::UpdateShortcut(id.to_owned(), key),
        );
        self.keys.recording = None;
        self.keys.conflict = None;
        self.save_shortcuts();
    }

    /// Ends the recording and drops its pending conflict, as the recorder's blur does.
    pub(crate) fn stop_recording(&mut self) {
        self.keys.recording = None;
        self.keys.conflict = None;
    }

    pub(crate) fn reset_shortcut(&mut self, id: &str) {
        // The reset button takes focus from a recording recorder in React, whose blur ends it.
        if self.keys.recording.as_deref() == Some(id) {
            self.stop_recording();
        }
        shortcuts::step(&mut self.shortcuts, Event::ResetShortcut(id.to_owned()));
        self.save_shortcuts();
    }

    pub(crate) fn save_shortcuts(&mut self) {
        let data = serde_json::to_value(&self.shortcuts.shortcuts).unwrap_or(Value::Null);
        self.write_shared(Shared::Shortcuts, data);
    }

    pub(crate) fn shortcuts_loaded(&mut self, saved: Option<Value>) {
        let saved = saved.unwrap_or_else(|| json!({}));
        let merged = Shortcuts::merged(&saved, self.shortcuts.platform);
        shortcuts::step(&mut self.shortcuts, Event::SetShortcuts(merged));
    }

    /// Runs one shortcut's action; an id with no handler logs a warning and reports `Unhandled`.
    pub fn fire(&mut self, id: &str, tx: &mut Tx) -> Dispatch {
        use model::shell_layout::Event as Layout;
        if !shortcuts::defaults(self.shortcuts.platform)
            .0
            .into_iter()
            .any(|(slot, _)| slot == id)
        {
            log::warn!("[keys] shortcut {id} is not in the keymap");
            return Dispatch::Unhandled;
        }
        log::info!("[keys] shortcut {id}");
        if let Some(fixed) = QUICK.iter().chain(OTHER.iter()).find(|q| **q == id) {
            self.keys.fired.push(fixed);
        }
        if matches!(self.route, crate::Route::ThreadWindow(_)) {
            return self.thread_window_shortcut(id, tx);
        }
        if self.ssh_workspace_shortcut(id) {
            return Dispatch::Handled;
        }
        match id {
            // A shortcut moves the shell at once; only a pointer toggle animates.
            "sidebarToggle" => {
                tx.instant();
                let expanded = self.layout.record.rail_expanded;
                self.layout_step(Layout::SetRailExpanded(json!(!expanded)));
            }
            "toggleFileExplorer" => {
                tx.instant();
                let visible = self.layout.record.side_panel_visible;
                self.layout_step(Layout::SetSidePanelVisible(json!(!visible)));
            }
            "commandPalette" | "commandPaletteAlt" => self.open_palette(false),
            "colorThemePicker" => self.open_theme_picker(),
            "settings" => self.open_settings(None),
            "commandHistory" => self.open_command_history(),
            "terminalSearch" => self.terminal_search_shortcut(tx),
            "newProject" => self.overlays.open(crate::rail::NEW_PROJECT),
            // React's Ctrl+T is the agent launcher, not a terminal.
            "newTerminal" => self.launcher_shortcut(),
            "worktreeOpenTerminal" => self.new_terminal(None),
            "nextTerminal" => self.cycle_tab(1),
            "prevTerminal" => self.cycle_tab(-1),
            "closeTab" => self.close_active_tab(),
            "newBrowserTab" if self.shortcuts.platform.desktop => self.open_browser_tab(None, None),
            "newBrowserTab" => log::info!("[keys] browser tabs are desktop-app only"),
            "zoomIn" | "zoomOut" | "zoomReset" => self.zoom_shortcut(id, tx),
            "saveFile" => self.save_file_shortcut(),
            "worktreeCreate" => self.worktree_create_shortcut(),
            // F2 and Delete act on the explorer's selection while the tree has focus; elsewhere
            // they do nothing, as React's explorer keyboard hook checks the panel holds focus.
            "fileExplorerRename" | "fileExplorerDelete" => {
                if ui::explorer::has_focus(tx.focused()) {
                    let lens = crate::explorer_host::lens;
                    if id == "fileExplorerRename" {
                        ui::explorer::rename_key(self, lens, tx);
                    } else {
                        ui::explorer::delete_key(self, lens, tx);
                    }
                    self.run_explorer_effects();
                }
            }
            "worktreeSwitchRoot" | "worktreeSwitchNext" | "worktreeSwitchPrev" => self.worktree_switch_shortcut(id),
            _ => {
                let _ = tx;
                log::warn!("[keys] shortcut {id} has no handler");
                return Dispatch::Unhandled;
            }
        }
        Dispatch::Handled
    }

    pub(crate) fn set_zoom(&mut self, zoom: ui::Zoom) {
        self.zoom = zoom;
        // Two decimals as the web client stores them, not the f32's widened digits.
        let level = (f64::from(zoom.factor()) * 100.0).round() / 100.0;
        self.set_setting("uiZoomLevel", json!(level));
    }
}

/// The shortcuts outside the menu, for the fired log's `&'static` names.
const OTHER: [&str; 15] = [
    "commandPaletteAlt",
    "terminalSearch",
    "newProject",
    "nextTerminal",
    "prevTerminal",
    "closeTab",
    "saveFile",
    "fileExplorerRename",
    "fileExplorerDelete",
    "worktreeCreate",
    "worktreeSwitchNext",
    "worktreeSwitchPrev",
    "worktreeOpenTerminal",
    "worktreeSwitchRoot",
    "colorThemePicker",
];

/// The shortcut menu: a card 512 px wide at most, 7 % of the window from the top, over a 40 %
/// wash. Each row shows the label, the description and the binding; a press on the binding
/// records the next chord.
pub fn build(s: &State, t: &'static Tokens, height: f32, layer: &mut Vec<El>) {
    if !s.overlays.is_open(MENU) {
        return;
    }
    let c = &t.colors;
    let platform = s.shortcuts.platform;
    let keyboard = theme::icons::named("Keyboard").expect("bundled icon");
    let reset = theme::icons::named("RotateCcw").expect("bundled icon");
    let header = row()
        .key("shortcut-header")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_start()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            col()
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(icon(keyboard, 15.0).color(c.foreground).a11y_hidden())
                        .child(
                            text("Shortcut menu")
                                .font(TEXT_SM_SEMIBOLD)
                                .color(c.foreground)
                                .role("heading"),
                        ),
                )
                .child(
                    text("View and edit common workspace shortcuts.")
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .mt(4.0),
                ),
        )
        .child(
            // A real ✕ the pointer can hit, with the Esc key it stands for beside it.
            row()
                .gap(8.0)
                .items_center()
                .child(ui::kbd(t, "Esc").a11y_hidden())
                .child(
                    ui::quiet_icon_button(t, &theme::icons::X, "Close shortcut menu", 28.0, 14.0)
                        .key("shortcut-close")
                        .help("Close (Esc)")
                        .on_press(|s: &mut State| s.close(MENU)),
                ),
        );
    let mut list = col().key("shortcut-list").w_full().px(8.0).py(8.0).gap(4.0);
    for id in QUICK
        .iter()
        .filter(|id| platform.desktop || **id != "newBrowserTab")
    {
        let Some(sc) = s.shortcuts.shortcuts.get(id) else {
            continue;
        };
        let recording = s.keys.recording.as_deref() == Some(*id);
        let conflict = s.keys.conflict.as_ref().filter(|(cid, _, _)| cid == id);
        let customized = sc.custom_key.is_some();
        let shown = match (recording, conflict) {
            (_, Some((_, key, _))) => format_key_for_display(key, platform),
            (true, None) => String::new(),
            _ => format_key_for_display(sc.active_key(), platform),
        };
        // A shortcut with no binding shows "Not set" as plain text, not an empty keycap.
        let unbound = shown.is_empty() && !recording;
        let mut cell = row()
            .key(format!("record-{id}"))
            .role("button")
            .label(format!("Record {} shortcut", sc.label))
            .min_h(26.0)
            .px(if unbound { 4.0 } else { 8.0 })
            .py(4.0)
            .justify_center()
            .items_center()
            .radius(6.0);
        if !unbound {
            cell = cell
                .min_w(88.0)
                .border(
                    1.0,
                    if conflict.is_some() {
                        c.destructive
                    } else if recording {
                        c.primary
                    } else {
                        c.border
                    },
                )
                .fill(if recording {
                    c.primary.alpha(0.1)
                } else {
                    c.secondary.alpha(0.5)
                });
        }
        cell = if unbound {
            cell.child(
                text("Not set")
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            )
        } else if recording && conflict.is_none() {
            cell.child(
                text("Press keys…")
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            )
        } else {
            cell.child(
                text(shown)
                    .font(MONO_XS)
                    .color(if customized { c.primary } else { c.foreground }),
            )
        };
        let rec_id = (*id).to_owned();
        let cell = cell.on_press(move |s: &mut State| {
            s.keys.conflict = None;
            s.keys.recording = Some(rec_id.clone());
        });
        let mut line = row().w_full().gap(8.0).items_center().child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(sc.label.clone())
                        .font(TEXT_XS_MEDIUM)
                        .color(c.secondary_foreground)
                        .truncate(),
                )
                .child(
                    text(sc.description.clone())
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .truncate(),
                ),
        );
        if customized {
            let reset_id = (*id).to_owned();
            line = line.child(
                ui::Button::icon_only(reset, format!("Reset {} shortcut to default", sc.label), ui::ButtonSize::IconXs)
                    .variant(ui::ButtonVariant::Ghost)
                    .rest_ink(c.muted_foreground)
                    .glyph(13.0)
                    .build(t)
                    .key(format!("reset-{id}"))
                    .on_press(move |s: &mut State| s.reset_shortcut(&reset_id)),
            );
        }
        let mut entry = col()
            .key(format!("shortcut-{id}"))
            .w_full()
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .child(line.child(cell));
        if let Some((cid, key, holder)) = conflict {
            let (cid, key) = (cid.clone(), key.clone());
            entry = entry.child(
                row()
                    .mt(4.0)
                    .gap(4.0)
                    .child(
                        text(format!("Conflicts with \"{holder}\"."))
                            .font(TEXT_XS)
                            .color(c.destructive),
                    )
                    .child(
                        rune::rich(
                            "Use anyway",
                            vec![rune::Span::new(0, 10).underline(c.destructive)],
                        )
                        .font(TEXT_XS)
                        .color(c.destructive)
                        .role("button")
                        .label("Use anyway")
                        .on_press(move |s: &mut State| s.rebind(&cid, key.clone())),
                    ),
            );
        }
        list = list.child(entry);
    }
    let card = col()
        .key("shortcut-menu-panel")
        .role("dialog")
        .label("Shortcut menu")
        .w_full()
        .max_w(512.0)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(header)
        .child(
            col()
                .w_full()
                .max_h(height * 0.52)
                .child(list)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }).thin_bar(t),
        )
        .modal_surface(true, |s: &mut State| s.close(MENU));
    layer.push(ui::overlay::top_scrim("shortcut-menu-scrim", t));
    let card = ui::paint::shadows(card, &t.shadows.elevation_2xl);
    layer.push(ui::overlay::top_layer("shortcut-menu-layer", (height * 0.07).max(16.0), card, t));
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
