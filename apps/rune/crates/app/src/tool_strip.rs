//! The shell's right-edge tool strip (`ShellToolStrip`).
//!
//! The bottom group opens a terminal (right-click: pick the shell). New browser
//! tab is desktop only, as in React. The connection lamp is the web client's,
//! as in React.

use model::settings::project::Shell;
use model::shell_layout::{Event as LayoutEvent, Tab};
use rune::{El, PointerPress, col, el};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};
use ui::shell::{self, TOOL_STRIP, TOP_ROW};

use crate::State;
#[cfg(target_arch = "wasm32")]
use crate::connection::{self, Channel};

pub const SHELL_MENU: &str = "tool-strip-shells";

/// `handleView`: a strip button opens its view, or hides the panel when that view is open.
fn toggle_view(s: &mut State, tab: Tab) {
    let Some(project) = s.active_project().map(|p| p.id.clone()) else {
        return;
    };
    let visible = s.layout.record.side_panel_visible;
    let open = visible && s.layout.tab(&project) == tab;
    if !open {
        s.layout_step(LayoutEvent::SetLastColumnTab(project, json!(tab)));
    }
    if open || !visible {
        s.layout_step(LayoutEvent::SetSidePanelVisible(json!(!open)));
    }
}

/// The Changes button's count of changed files (`ToolStrip`'s git badge), and the Notes
/// button's count of the shown chat's notes (`ShellToolStrip`'s Notes badge). React draws no
/// badge while the SSH workspace is open: its views are off.
fn views_badge(s: &State, tab: Tab) -> Option<u64> {
    if s.ssh.model.workspace_open {
        return None;
    }
    match tab {
        Tab::Changes => {
            let cwd = s.git_cwd()?;
            let count = model::git::changed_file_count(&s.session.git.cache, &cwd) as u64;
            (count > 0).then_some(count)
        }
        Tab::Notes => {
            let chat = crate::view::active_chat_session(s)?;
            let count = s.notes_of(&chat).len() as u64;
            (count > 0).then_some(count)
        }
        Tab::Explorer | Tab::Github => None,
    }
}

fn tip(label: &str, shortcut: Option<&str>, hint: Option<&str>) -> String {
    let mut text = match shortcut {
        Some(shortcut) if !shortcut.is_empty() => format!("{label} {shortcut}"),
        _ => label.to_owned(),
    };
    if let Some(hint) = hint {
        text = format!("{text}. {hint}");
    }
    text
}

/// Shells for the terminal button's menu. The preferred shell (the project's,
/// else the app's) is Default and listed first; the rest follow by name.
pub(crate) fn shell_rows(s: &State) -> ShellRows {
    if s.settings_ui.shells_failed {
        return ShellRows::Failed;
    }
    if s.settings_ui.shells_loading || s.settings_ui.shells.is_none() {
        return ShellRows::Detecting;
    }
    let list = s.settings_ui.shells.clone().unwrap_or_default();
    if list.is_empty() {
        return ShellRows::Empty;
    }
    let preferred = saved_shell_path(s);
    let host_default = s.settings_ui.shells_default.clone();
    let default_path = list
        .iter()
        .find(|shell| {
            preferred
                .as_deref()
                .is_some_and(|want| same_shell(shell, want))
        })
        .or_else(|| {
            list.iter()
                .find(|shell| host_default.as_deref() == Some(shell.path.as_str()))
        })
        .map(|shell| shell.path.clone());
    let mut rows: Vec<Shell> = list;
    rows.sort_by(|a, b| {
        let (ad, bd) = (
            default_path.as_deref() == Some(a.path.as_str()),
            default_path.as_deref() == Some(b.path.as_str()),
        );
        bd.cmp(&ad).then_with(|| display(a).cmp(&display(b)))
    });
    ShellRows::Found { rows, default_path }
}

fn display(shell: &Shell) -> String {
    if shell.display_name.is_empty() {
        shell.name.clone()
    } else {
        shell.display_name.clone()
    }
}

/// The project shell, else the app shell. Empty strings count as unset.
fn saved_shell_path(s: &State) -> Option<String> {
    s.active_project()
        .and_then(|p| p.client.default_shell.clone())
        .filter(|shell| !shell.is_empty())
        .or_else(|| {
            let stored = s.settings.get("defaultShell").as_str().unwrap_or("");
            (!stored.is_empty()).then(|| stored.to_owned())
        })
}

/// The shell a new terminal uses. A pending or failed `/shells` read still
/// keeps the saved preference. An empty detected list does not.
pub(crate) fn preferred_shell(s: &State) -> Option<String> {
    match shell_rows(s) {
        ShellRows::Found { default_path, .. } => default_path,
        ShellRows::Detecting | ShellRows::Failed => saved_shell_path(s),
        ShellRows::Empty => None,
    }
}

fn same_shell(shell: &Shell, stored: &str) -> bool {
    stored == shell.path || stored == shell.name || stored == file_name(&shell.path)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// What the terminal button's menu lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ShellRows {
    Detecting,
    Failed,
    Empty,
    Found {
        rows: Vec<Shell>,
        default_path: Option<String>,
    },
}

impl State {
    fn tabs_ready(&self) -> bool {
        self.active_project().is_some_and(|p| p.path.is_some()) && !self.ssh.model.workspace_open
    }

    /// The strip's terminal button. A click uses the default shell. A right-click
    /// lists the others (`TerminalStripButton`).
    pub(crate) fn open_strip_shell_menu(&mut self, at: PointerPress) {
        if !self.tabs_ready() || self.session.terms.host.is_none() {
            return;
        }
        self.strip_menu = Some(at);
        self.overlays.open(SHELL_MENU);
        self.detect_shells();
    }

    fn strip_default_shell(&self) -> Option<String> {
        preferred_shell(self)
    }
}

/// The tool strip; `under_caption` starts it below the caption buttons.
pub(crate) fn strip(s: &State, t: &'static Tokens, under_caption: bool) -> El {
    let project = s.active_project();
    let has_path = project.is_some_and(|p| p.path.is_some());
    let visible = s.layout.record.side_panel_visible;
    let selected = project.map(|p| s.layout.tab(&p.id));
    let glyph = |tab: Tab| match tab {
        Tab::Explorer => &i::FOLDER2,
        Tab::Changes => &i::GIT_BRANCH,
        Tab::Github => &i::GITHUB,
        Tab::Notes => &i::NOTE,
    };
    let views = Tab::ALL.map(|tab| {
        shell::tool_button_toned(
            t,
            glyph(tab),
            tab.label(),
            visible && selected == Some(tab),
            !has_path && tab != Tab::Notes,
            views_badge(s, tab),
            tab == Tab::Notes,
        )
        .key(format!("tool-strip-{}", tab.label().to_lowercase()))
        .on_press(move |s: &mut State| toggle_view(s, tab))
    });
    let tabs = s.tabs_ready();
    let term_off = !tabs || s.session.terms.host.is_none();
    let term_tip = tip(
        "New terminal",
        s.shortcut_label("worktreeOpenTerminal").as_deref(),
        Some("Right-click for other shells"),
    );
    let mut strip = col()
        .key("tool-strip")
        .role("toolbar")
        .label("Tools")
        .w(TOOL_STRIP)
        .h_full()
        .fill(t.colors.rail_ground)
        .items_center()
        .pt(if under_caption { 0.0 } else { 6.0 })
        .pb(8.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .children(under_caption.then(|| {
            el().w_full()
                .h(TOP_ROW)
                .mb(2.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        }))
        .children(views)
        .child(el().grow(1.0).w_full().window_drag())
        .child(
            shell::tool_button(t, &i::TERMINAL, "New terminal", false, term_off, None)
                .key("tool-strip-terminal")
                .help(term_tip)
                .on_press(|s: &mut State| {
                    let shell = s.strip_default_shell();
                    log::info!("[shell] strip opens a terminal tab");
                    s.open_terminal(None, shell);
                })
                .on_secondary_press(|s: &mut State, at, _| s.open_strip_shell_menu(at)),
        );
    // React draws New browser tab only in the desktop app.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let browser_tip = tip(
            "New browser tab",
            s.shortcut_label("newBrowserTab").as_deref(),
            None,
        );
        strip = strip.child(
            shell::tool_button(t, &i::GLOBE, "New browser tab", false, !tabs, None)
                .key("tool-strip-browser")
                .help(browser_tip)
                .on_press(|s: &mut State| {
                    log::info!("[shell] strip opens a browser tab");
                    s.open_browser_tab(None, None);
                }),
        );
    }
    strip = strip.child(crate::host_switcher_view::tool_strip_button(s, t));
    // React mounts the Remote access popover in the desktop app only; the web client shows the
    // server QR and the connection lamp in that slot.
    // It is about THIS computer (React reads the Tauri host's own status), so it shows only
    // while the active host is this desktop's own server, not a remote one.
    #[cfg(not(target_arch = "wasm32"))]
    if s.host_is_local() {
        strip = strip.child(crate::remote_access_popover_view::strip_button(s, t));
    }
    // React's connection lamp is the web client. The desktop app hides it.
    #[cfg(target_arch = "wasm32")]
    {
        let (control, terminal) = s.session.connection.shown(s.now);
        let tone = match connection::worst(control, terminal) {
            Channel::Connected => shell::LampTone::Connected,
            Channel::Connecting | Channel::Reconnecting => shell::LampTone::Busy,
            Channel::Disconnected => shell::LampTone::Down,
            Channel::HostOffline => shell::LampTone::Offline,
        };
        if crate::strip_qr::show_server_qr(true, s.first_run.standalone_server) {
            strip = strip.child(
                shell::tool_button(t, &i::QR_CODE, "Show server QR code", s.strip_qr.open, false, None)
                    .key(crate::strip_qr::BUTTON)
                    .help("Connect device")
                    .on_press(|s: &mut State| s.toggle_strip_qr()),
            );
        }
        strip = strip.child(
            shell::connection_lamp(
                t,
                tone,
                connection::summary(control, terminal),
                connection::tooltip(control, terminal),
                ui::base::shimmer_text::reduced_motion(),
            )
            .on_press(|s: &mut State| s.retry_host_offline()),
        );
    }
    strip
}

/// The terminal button's shell menu, when a right-click opened it.
pub(crate) fn menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(at) = s.strip_menu.filter(|_| s.overlays.is_open(SHELL_MENU)) else {
        return;
    };
    let mut menu = Menu::new(SHELL_MENU)
        .width(208.0)
        .label("New terminal with")
        .at(Some(at));
    menu = match shell_rows(s) {
        ShellRows::Failed => menu.item(
            MenuItem::new("Could not detect shells. Try again").on_select(|s: &mut State| {
                s.detect_shells();
            }),
        ),
        ShellRows::Detecting => menu.item(MenuItem::new("Detecting shells…").disabled(true)),
        ShellRows::Empty => menu.item(MenuItem::new("No shells detected").disabled(true)),
        ShellRows::Found { rows, default_path } => rows.into_iter().fold(menu, |menu, shell| {
            let path = shell.path.clone();
            let marked = default_path.as_deref() == Some(path.as_str());
            let chosen = path.clone();
            let mut item = MenuItem::new(display(&shell)).on_select(move |s: &mut State| {
                s.close(SHELL_MENU);
                s.strip_menu = None;
                log::info!("[shell] strip opens a terminal tab with a chosen shell");
                s.open_terminal(None, Some(chosen.clone()));
            });
            if marked {
                // "Default" is a status word, not a key chord. A shortcut stays out of the
                // accessibility tree, so the matrix and a reader would never hear it.
                item = item.badge("Default");
            }
            menu.item(item)
        }),
    };
    let menu = menu.on_close(|s: &mut State| {
        s.close(SHELL_MENU);
        s.strip_menu = None;
    });
    let _ = menu.build(t, layer, rune::el());
}
