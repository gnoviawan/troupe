//! Settings → About (`AboutSection`). The desktop app: its version card and the Experimental
//! group. The web client: the server's version, then Connect another device and Server
//! (`settings_server`). Both: Logs and bug reports, then the full reset.
//!
//! A desktop build whose platform has published Rune archives sets the updater
//! (`updater`), and the version card carries the update flow, followed by the Updates group
//! (`updater_view`). Without it the card names the build and says updates are not available.
//! On the web the server's release channel is the Server group's Updates row.

use std::sync::OnceLock;

use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::{Tone, card, described, notice, setting, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::first_run::Gate;
use crate::settings_view::RESET_ALL;

/// The Application log row's Export menu.
pub const EXPORT_MENU: &str = "about-log-export";

/// The desktop's "Switch back to the classic app": set by `troupe-rune` when the classic app
/// opened it (`TROUPE_CLASSIC_EXE`). Unset on the web, and About shows no Experimental group.
static SWITCH_BACK: OnceLock<fn(&mut State, &mut Tx)> = OnceLock::new();

/// Sets the switch back; call before the app runs.
pub fn set_switch_back(switch_back: fn(&mut State, &mut Tx)) {
    let _ = SWITCH_BACK.set(switch_back);
}

/// The desktop build's version (`troupe-desktop`'s, which the release stamps).
static BUILD_VERSION: OnceLock<&'static str> = OnceLock::new();

/// Sets the version About names; call before the app runs.
pub fn set_build_version(version: &'static str) {
    let _ = BUILD_VERSION.set(version);
}

/// The desktop's log file actions (the Help menu's): copy it, save it, show its folder.
#[derive(Clone, Copy)]
pub struct LogActions {
    pub copy: fn(&mut State, &mut Tx),
    pub save_as: fn(&mut State, &mut Tx),
    pub save_to_downloads: fn(&mut State, &mut Tx),
    pub reveal: fn(&mut State, &mut Tx),
}

static LOG_ACTIONS: OnceLock<LogActions> = OnceLock::new();

/// Sets the log actions; call before the app runs. Without them the log row copies the
/// server's log, as the web client does.
pub fn set_log_actions(actions: LogActions) {
    let _ = LOG_ACTIONS.set(actions);
}

/// Whether this is the web client: its first-run gate runs; the desktop app's stays off.
pub(crate) fn is_web(s: &State) -> bool {
    cfg!(target_arch = "wasm32") || s.first_run.gate != Gate::Off
}

/// The version this build names: the desktop's stamped version, or the crate's.
pub(crate) fn build_version() -> &'static str {
    BUILD_VERSION
        .get()
        .copied()
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The file manager's name (`FOLDER_LABEL`).
fn folder_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in File Explorer"
    } else {
        "Show in file manager"
    }
}

fn small(t: &'static Tokens, words: &str, key: &str) -> El {
    Button::new(words)
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key(key.to_owned())
}

/// About's Experimental group (React's `ExperimentalGroup`), on a Rune the classic app opened.
fn experimental(t: &'static Tokens) -> Option<El> {
    let switch_back = *SWITCH_BACK.get()?;
    let button = small(t, "Switch back", "switch-back-button")
        .on_press_tx(move |s: &mut State, tx: &mut Tx| switch_back(s, tx));
    let row = setting(
        t,
        "switch-back",
        "Switch back to the classic app",
        "Closes Rune and opens the classic Troupe app on this computer, with the same projects and chats. It opens from now on.",
        Some(button),
    );
    Some(described(
        t,
        "experimental",
        "Experimental",
        "Early previews. They may change or go away in a later build.",
        vec![],
        vec![card(t, "experimental-card", vec![row])],
    ))
}

/// The app mark the version card leads with.
pub(crate) fn mark(t: &Tokens) -> El {
    let c = &t.colors;
    row()
        .w(40.0)
        .h(40.0)
        .radius(8.0)
        .fill(c.foreground)
        .center()
        .child(
            icon(&ui::shell::TROUPE_MARK, 22.0)
                .color(c.background)
                .a11y_hidden(),
        )
}

/// The desktop's `VersionCard` without an updater: the mark, "Troupe" and the build's version.
fn version_card(t: &'static Tokens) -> El {
    let c = &t.colors;
    let mark = mark(t);
    let version = format!("v{}", build_version());
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            row()
                .gap(6.0)
                .items_end()
                .child(
                    text("Troupe")
                        .font(sans(14.0, 500.0, 20.0))
                        .color(c.foreground),
                )
                .child(
                    text(version.clone())
                        .key("app-version")
                        .font(mono(12.0, 400.0, 16.0))
                        .color(c.secondary_foreground),
                ),
        )
        .child(
            text("Automatic updates are not available in this build yet.")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    let row = row()
        .key("check-updates")
        .role("group")
        .label(format!("Troupe {version}"))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .items_center()
        .child(mark)
        .child(words);
    described(
        t,
        "version",
        "Version",
        "Current build and update status.",
        vec![],
        vec![card(t, "version-card", vec![row])],
    )
}

/// The web client's Version group: the server's build.
fn server_version(s: &State, t: &'static Tokens) -> El {
    let server = match s.server_version() {
        Some(v) => format!("termul-server {v}"),
        None => "termul-server".to_owned(),
    };
    let version = setting(
        t,
        "server-version",
        &server,
        "The web client is served by the termul-server and updates together with it. Reload the page after the server updates.",
        None,
    );
    described(
        t,
        "version",
        "Version",
        "Current server build.",
        vec![],
        vec![card(t, "version-card", vec![version])],
    )
}

/// `LogsGroup`: Report a bug, and the application log.
fn logs(s: &State, t: &'static Tokens, web: bool, layer: &mut Vec<El>) -> El {
    let report = setting(
        t,
        "report-bug",
        "Report a bug",
        "File an issue with a redacted diagnostics bundle.",
        Some(
            small(t, "Report", "report-bug-button")
                .label("Report a bug")
                .on_press(|s: &mut State| s.open_bug_report()),
        ),
    );
    let desktop = LOG_ACTIONS.get().copied().filter(|_| !web);
    let copy = small(t, "Copy", "copy-log-button")
        .label("Copy log contents")
        .on_press_tx(move |s: &mut State, tx: &mut Tx| match desktop {
            Some(actions) => (actions.copy)(s, tx),
            None => s.copy_server_log(),
        });
    let mut controls = row().gap(8.0).items_center().child(copy);
    if let Some(actions) = desktop {
        let trigger = Button::new("Export")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(theme::icons::named("ChevronDown").expect("bundled icon"))
            .build(t)
            .key("export-log-button")
            .label("Export log")
            .on_press(|s: &mut State| s.overlays.open(EXPORT_MENU));
        let export = Menu::new(EXPORT_MENU)
            .width(176.0)
            .placement(Placement::BottomEnd)
            .open(s.overlays.is_open(EXPORT_MENU))
            .on_close(|s: &mut State| s.close(EXPORT_MENU))
            .item(
                MenuItem::new("Save as…").on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    s.close(EXPORT_MENU);
                    (actions.save_as)(s, tx);
                }),
            )
            .item(MenuItem::new("Save to Downloads").on_select_tx(
                move |s: &mut State, tx: &mut Tx| {
                    s.close(EXPORT_MENU);
                    (actions.save_to_downloads)(s, tx);
                },
            ))
            .build(t, layer, trigger);
        let reveal = Button::new(folder_label())
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(theme::icons::named("Folder").expect("bundled icon"))
            .build(t)
            .key("reveal-log-button")
            .label("Show log folder")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| (actions.reveal)(s, tx));
        controls = controls.child(export).child(reveal);
    }
    let description = if web {
        "Copy the log. It lives on the server host."
    } else {
        "Copy the log, save a copy, or open the folder that holds it."
    };
    let log = setting(
        t,
        "application-log",
        "Application log",
        description,
        Some(controls),
    );
    let mut content = vec![card(t, "logs-card", vec![report, log])];
    if web {
        content.push(notice(t, "logs-notice", "Logs live on the server host. Export and the log folder are available in the desktop app."));
    }
    described(
        t,
        "logs",
        "Logs and bug reports",
        "Diagnostics for troubleshooting issues.",
        vec![],
        content,
    )
}

fn reset(t: &'static Tokens) -> El {
    let c = &t.colors;
    let reset = row()
        .key("reset-all")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(24.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Reset all settings").font(sans(12.0, 500.0, 16.0)).color(c.foreground))
                .child(
                    text("Every setting goes back to its default, including keyboard shortcuts. Terminal profiles stay.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(
            Button::new("Reset settings")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .ink(c.destructive)
                .build(t)
                .key("reset-settings")
                .on_press(|s: &mut State| s.overlays.open(RESET_ALL)),
        );
    described(
        t,
        "reset",
        "Reset",
        "Restore all preferences and shortcuts to defaults.",
        vec![],
        vec![card(t, "reset-card", vec![reset])],
    )
}

pub fn about(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let web = is_web(s);
    let mut out = Vec::new();
    if web {
        // One Experimental group: the web client's way back to the classic client.
        out.extend(crate::client_switch::OFFERED.then(|| crate::client_switch::about_group(s, t)));
        out.push(server_version(s, t));
        out.extend(crate::settings_server::groups(s, t, phone, layer));
    } else {
        match crate::updater::hooks() {
            Some(hooks) => {
                out.push(crate::updater_view::version_card(s, t, &hooks));
                out.push(crate::updater_view::updates_group(s, t));
            }
            None => {
                out.push(version_card(t));
                out.push(crate::updater_view::automatic_group(s, t));
            }
        }
        // The classic app's way back when it opened this Rune, otherwise the client switch's.
        out.extend(experimental(t).or_else(|| {
            crate::client_switch::OFFERED.then(|| crate::client_switch::about_group(s, t))
        }));
    }
    if !web {
        out.push(crate::settings_tunnel::view(s, t, phone, layer));
    }
    out.push(logs(s, t, web, layer));
    out.push(reset(t));
    out
}

/// The warning the Server group opens with.
pub(crate) fn restart_warning(t: &Tokens) -> El {
    toned_notice(
        t,
        "server-restart-notice",
        Tone::Warning,
        "Saving these settings restarts the server. You're taken to the new address automatically — anyone else connected has to reload.",
    )
}
