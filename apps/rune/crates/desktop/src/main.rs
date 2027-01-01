//! `troupe-rune`: the Rune desktop app. One process per data dir (a second launch focuses
//! the first), a supervised local `troupe-server` on loopback (`launcher`), and the workspace
//! shell in a native window that opens hidden and shows on its first frame (`window`), with
//! the macOS app menu (`menu`), the tray, notifications and the log actions (`services`).
//!
//! It opens the Tauri app's data (`paths`), so it refuses to start while the Tauri app runs
//! (`data_lock`). `TROUPE_SERVER_URL` attaches to a server instead of managing one,
//! `TROUPE_RUNE_DATA_DIR` moves every file under one folder, and `RUNE_DRIVE_SOCK` links
//! the live driver (the `drive` feature). Headless runs (`--snap`, `--tree`) start no server.
//! Opened by the classic app (`TROUPE_CLASSIC_EXE`), it offers the way back (`switch_back`).

#![deny(unsafe_code)]
// A release build on Windows is a GUI app: a console one gets a console window of its own when
// Explorer or the classic app starts it. Its log goes to the file (`logs`) either way.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod data_lock;
mod launcher;
mod logs;
mod menu;
mod paths;
mod quit;
mod refusal;
mod services;
mod switch_back;
mod thread_window;
mod whats_new;
mod updater;
mod window;

use std::sync::Mutex;

use launcher::supervisor::Notice;
use launcher::{Control, LaunchError};
use paths::Paths;
use troupe_app::{Launch, Route, State};
use ui::overlay::ToastKind;

fn main() {
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("troupe-rune: cannot find the data directory: {e}");
            std::process::exit(1);
        }
    };
    let startup = logs::init(&paths.log_dir);
    let log_file = startup.file.clone();
    services::set_log_file(log_file.clone());
    troupe_app::set_build_version(env!("CARGO_PKG_VERSION"));
    whats_new::install(&paths.data_dir);
    troupe_app::set_log_actions(troupe_app::LogActions {
        copy: services::copy_log,
        save_as: |_, tx| services::export_log(tx),
        save_to_downloads: |s, _| services::export_log_default(s),
        reveal: |s, _| services::reveal_logs(s),
    });
    log::info!(
        "[startup] troupe-rune v{} | {} {} | pid {} | data={} | log={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id(),
        paths.data_dir.display(),
        log_file.display()
    );
    let hash = std::env::var("TROUPE_ROUTE").unwrap_or_default();
    let route = Route::from_hash(&hash);
    if rune::is_headless() {
        log::info!("[startup] headless run; no server");
        build(Launch { route, hash, ..Default::default() }, None, &paths).run();
        return;
    }
    rune::set_app_id("troupe-rune");
    set_app_icon();
    // The instance id canonicalizes the folder, which needs it to exist.
    if let Err(e) = std::fs::create_dir_all(&paths.data_dir) {
        log::warn!("[startup] cannot create {}: {e}", paths.data_dir.display());
    }
    updater::wait_for_previous();
    if !rune::single_instance(&paths.instance_id()) {
        log::info!("[instance] troupe-rune already runs on this data dir; it takes focus");
        return;
    }
    let classic = switch_back::classic_exe(|name| std::env::var(name).ok());
    updater::install(&paths.data_dir, classic.clone());
    if switch_back::install(&paths.data_dir, classic) {
        log::info!("[startup] opened by the classic app; Switch back is offered");
    }
    let started = match launcher::start(&paths) {
        Ok(started) => started,
        Err(LaunchError::Locked(holder)) => {
            refusal::show("Troupe is already running", &holder.message(&paths.data_dir));
            std::process::exit(1);
        }
        Err(LaunchError::Failed(why)) => {
            refusal::show("Troupe cannot start", &why);
            std::process::exit(1);
        }
    };
    log::info!("[startup] server {:?} at {}", started.mode, launcher::redact_url(&started.config.base_url));
    let launch = Launch {
        config: Some(started.config),
        local_host_id: started.local_host_id,
        route,
        hash,
        ..Default::default()
    };
    let app = build(launch, started.control.as_ref(), &paths);
    offer_last_crash(&app, &paths.log_dir, &log_file, startup.rotated);
    // Linux and Windows run the tray on its own thread, so it can exist before the event loop.
    // A macOS status item made before NSApplication launches aborts the app on macOS 15, so
    // there the first ready window makes it (`services::tray_on_ready`).
    let _tray = if cfg!(target_os = "macos") {
        services::defer_tray(app.handle());
        None
    } else {
        services::tray(app.handle())
    };
    *CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = started.control;
    // Rune ends the process right after the quit hooks, so the server stops in its last step.
    rune::fast_exit(stop_server);
    app.run();
    stop_server();
}

/// Hands the crash the previous run left to the shell, which opens its prompt on the next frame
/// with the crash file and the end of the application log. The file is consumed as it is read,
/// so dismissing the prompt, quitting, a re-crash or a prompt that panics can never offer the
/// same crash twice. The prompt files nothing: it only offers to open the report dialog. The shell
/// also hands the crash to the host for its error reports (`client_reports`).
fn offer_last_crash(app: &rune::App<State>, log_dir: &std::path::Path, log_file: &std::path::Path, rotated: bool) {
    let Some(summary) = logs::read_crash(log_dir) else {
        return;
    };
    // Show once. The shell never renames the file: holding the text is all it does.
    logs::clear_crash(&logs::crash_file(log_dir));
    log::info!("[startup] a crash from the previous run is waiting; the shell offers a report");
    let log = logs::tail(&logs::attached_log(log_file, rotated), logs::ATTACH_MAX_BYTES).map(|tail| tail.text);
    app.handle().update(move |s, _| s.offer_crash(summary, log));
}

/// The window's, taskbar's and Dock's icon. On Windows it is the exe's icon resource, which
/// `build.rs` embeds as id 1; a bare macOS binary has no bundle icon, so it gets the PNG.
fn set_app_icon() {
    #[cfg(target_os = "windows")]
    rune::set_app_icon_resource(1);
    #[cfg(target_os = "macos")]
    if let Err(e) = rune::set_app_icon(include_bytes!("../../../../../src-tauri/icons/icon.png").as_slice()) {
        log::warn!("[startup] no app icon: {e}");
    }
}

static CONTROL: Mutex<Option<Control>> = Mutex::new(None);

/// Stops a server the app started, once, as the app ends.
fn stop_server() {
    if let Some(control) = CONTROL.lock().unwrap_or_else(|e| e.into_inner()).take() {
        control.stop();
    }
    // After the server let go of the data dir, which the classic app locks as it starts.
    switch_back::launch_pending(switch_back::launch);
    updater::launch_pending();
    log::info!("[startup] quit");
    log::logger().flush();
}

fn build(launch: Launch, control: Option<&Control>, paths: &Paths) -> rune::App<State> {
    let saved = window::load(&paths.window_file());
    window::track(&paths.window_file());
    troupe_app::set_notifier(services::notify_notice);
    troupe_app::set_permission_reader(services::read_notification_permission);
    troupe_app::set_panic_recovered_hook(logs::recovered_panic);
    troupe_app::set_explorer_openers(troupe_app::ExplorerOpeners { open_external: services::open_external, reveal: services::reveal_path });
    troupe_app::install_remote_hosts_dir(&paths.launcher_dir);
    thread_window::install(&paths.thread_window_file());
    let mut spec = troupe_app::spec(launch);
    spec.size = window::DEFAULT_SIZE;
    spec.min_size = Some(window::MIN_SIZE);
    let mut app = troupe_app::app_with(spec)
        .window_options(window::options(saved.as_ref()))
        .chrome(window::chrome())
        .maximized(saved.as_ref().is_some_and(|f| f.maximized))
        .on_window(window::created)
        .on_ready(|w| {
            window::keep_on_screen(w);
            w.show();
            w.focus();
            log::info!("[window] first frame ready; shown");
            services::tray_on_ready();
        })
        .on_close(|_, _| {
            window::save();
            // Closing the main window ends the app on Windows; a thread window left open would
            // keep it running with no way back to the workspace.
            if cfg!(target_os = "windows") {
                troupe_app::thread_window::native::close_all();
            }
        })
        .on_quit(|_, _| window::save())
        .on_quit_request_with_reason(|s, reason, tx| {
            if reason == rune::QuitReason::SessionEnd {
                // The system does not wait: what can still go out goes out.
                s.flush_saves();
                return rune::QuitResponse::Quit;
            }
            quit::requested(s, tx);
            rune::QuitResponse::Defer
        })
        // Rune shows a hidden window on a second launch but leaves a showing one where it is;
        // the Tauri app shows, unminimizes and focuses it either way.
        .on_reopen(|_, _, _| {
            log::info!("[instance] a second launch asked for the window");
            launcher::retry();
            let Some(window) = window::handle() else { return false };
            window.open();
            window.focus();
            true
        });
    // Close hides the window on Linux and macOS, as the Tauri app hides to its tray there;
    // the tray's Quit, or the app menu's on macOS, ends the app. Windows closes for good.
    if cfg!(target_os = "windows") {
        // Before `on_close`, which closes the thread windows too.
        app = app.on_close_request(|s, tx| {
            quit::requested(s, tx);
            rune::CloseResponse::Defer
        });
    } else {
        app = app.keep_running();
    }
    if paths::Os::CURRENT == paths::Os::Mac {
        app = app.standard_menus();
        for item in menu::native_items() {
            app = app.menu_item(item);
        }
        // A titlebar only so the view can hide the traffic lights while the rail is collapsed
        // (`Cx::set_titlebar`); the window keeps its full-size content and drag regions.
        app = app.titlebar(ui::shell::mac_titlebar());
        if switch_back::offered() {
            // The app menu (no `.menu(..)`), where macOS apps put a mode switch.
            app = app.menu_item(rune::MenuItem::new(switch_back::LABEL, switch_back::switch_back).id("switch-back-to-classic"));
        }
    } else {
        // The shell's top row is the titlebar; only Windows replaces its native one at this pin.
        app = app.titlebar(rune::Titlebar::new(ui::shell::TOP_ROW));
    }
    services::route_clicks(app.handle());
    updater::attach(app.handle());
    quit::attach(app.handle());
    if let Some(control) = control {
        let handle = app.handle();
        control.on_notice(move |notice| {
            let (_, title, detail) = notice_text(&notice);
            if !handle.is_visible() {
                services::notify(title, &detail);
            }
            handle.update(move |s, _| toast(s, notice));
        });
    }
    automation::install_with(app, troupe_app::shell_compositor())
}

/// What the window says when the server stops and comes back. A hidden window says it in a
/// system notification as well.
fn toast(s: &mut State, notice: Notice) {
    let (kind, title, detail) = notice_text(&notice);
    s.toasts.push(s.now, kind, title, (!detail.is_empty()).then_some(detail.as_str()));
}

fn notice_text(notice: &Notice) -> (ToastKind, &'static str, String) {
    match notice {
        Notice::Restarting { status, .. } => {
            (ToastKind::Warning, "Troupe server stopped", format!("{status}. Restarting…"))
        }
        Notice::Recovered => (ToastKind::Success, "Troupe server restarted", String::new()),
        Notice::GaveUp { exits, .. } => (
            ToastKind::Error,
            "Troupe server keeps stopping",
            format!("It stopped {exits} times in a row. Open Troupe Rune again to retry; its log is server.log."),
        ),
    }
}
