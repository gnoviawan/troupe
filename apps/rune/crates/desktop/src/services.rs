//! The OS services the desktop app adds to the shell: the tray (Show, Quit), system
//! notifications (`notify-rust` on Linux, `rune-notify` on macOS and Windows), the opener for
//! folders, and the Help menu's log actions. File dialogs and the clipboard are Rune's own
//! (`Tx::save_file`, `Tx::copy`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use rune::{AppHandle, FileDialogOptions, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};
use troupe_app::{NotificationPermission, PermissionRead, State};
use ui::overlay::ToastKind;

use crate::logs;

static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn set_log_file(path: PathBuf) {
    let _ = LOG_FILE.set(path);
}

fn log_file() -> PathBuf {
    LOG_FILE.get().cloned().unwrap_or_else(|| PathBuf::from(logs::FILE_NAME))
}

/// Opens `path` (a folder or a file) in the system's file manager or default app.
pub fn open_path(path: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    log::info!("[opener] {program} {}", path.display());
    Command::new(program).arg(path).spawn().map(|_| ()).map_err(|e| format!("{program}: {e}"))
}

/// Shows `path` in the system file manager, selected where the platform can (Finder's `-R`,
/// Explorer's `/select`); elsewhere its folder opens (a folder opens itself).
pub fn reveal_path(path: &str) -> Result<(), String> {
    let path = Path::new(path);
    if cfg!(target_os = "macos") {
        log::info!("[opener] open -R {}", path.display());
        return Command::new("open").arg("-R").arg(path).spawn().map(|_| ()).map_err(|e| format!("open: {e}"));
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Explorer parses its own command line: `/select,` takes the rest verbatim, so it goes
        // unquoted (`arg` would quote a path with spaces into `"/select,C:\a b"`, which
        // Explorer does not read), with backslashes, quoted only around the path.
        let windows_path = path.to_string_lossy().replace('/', "\\");
        log::info!("[opener] explorer /select {windows_path}");
        Command::new("explorer").raw_arg(format!("/select,\"{windows_path}\"")).spawn().map(|_| ()).map_err(|e| format!("explorer: {e}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        open_path(dir)
    }
}

/// Opens a file in its default app (`openWithExternalApp`).
pub fn open_external(path: &str) -> Result<(), String> {
    open_path(Path::new(path))
}

pub fn reveal_logs(s: &mut State) {
    let file = log_file();
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    if let Err(e) = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| open_path(&dir)) {
        s.toast_error("Could not reveal the log folder", &e);
    }
}

pub fn export_log(tx: &mut Tx) {
    let options = FileDialogOptions { title: "Export Log File".into(), file_name: Some(logs::FILE_NAME.into()), ..Default::default() }
        .filter("Log Files", &["log"]);
    tx.save_file(options, |s: &mut State, answer, _tx| match answer {
        Ok(Some(dest)) => exported(s, logs::export(&log_file(), &dest).map(|()| dest)),
        Ok(None) => log::info!("[logs] export cancelled"),
        Err(e) => s.toast_error("Could not open the save dialog", &e.to_string()),
    });
}

pub fn export_log_default(s: &mut State) {
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let Some(dir) = logs::default_export_dir(env) else {
        s.toast_error("Could not export the log", "No Downloads or Desktop folder");
        return;
    };
    exported(s, logs::export_new(&log_file(), &dir, logs::FILE_NAME));
}

fn exported(s: &mut State, result: Result<PathBuf, String>) {
    match result {
        Ok(dest) => {
            log::info!("[logs] exported to {}", dest.display());
            let detail = dest.display().to_string();
            s.toasts.push(s.now, ToastKind::Success, "Log file exported", Some(&detail));
        }
        Err(e) => s.toast_error("Could not export the log", &e),
    }
}

pub fn copy_log(s: &mut State, tx: &mut Tx) {
    match logs::contents(&log_file()) {
        Ok(text) => {
            tx.copy(text);
            s.toasts.push(s.now, ToastKind::Success, "Log contents copied", None);
        }
        Err(e) => s.toast_error("Could not copy the log", &e),
    }
}

/// Posts a system notification; false where none can show.
pub fn notify(title: &str, body: &str) -> bool {
    post(title, body, None)
}

/// The window a notification click brings forward, and whose state it opens the target in.
static CLICKS: Mutex<Option<AppHandle<State>>> = Mutex::new(None);

/// Routes notification clicks to `handle`'s window from now on.
pub fn route_clicks(handle: AppHandle<State>) {
    *CLICKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    rune_notify::on_click(|click| {
        if click.action().is_none()
            && let Some(target) = click.get(TARGET_KEY)
        {
            clicked(target.to_owned());
        }
    });
}

/// The user-info key a notification carries its click target under.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const TARGET_KEY: &str = "target";

/// A click on a notification: show and focus the window (`notification_show`'s click), then
/// open what it names.
fn clicked(target: String) {
    let Some(handle) = CLICKS.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    handle.open();
    handle.focus();
    handle.update(move |s, _| s.notification_clicked(&target));
}

/// The app's chat and terminal notifications (`troupe_app::set_notifier`).
pub fn notify_notice(notice: &troupe_app::notifications::Notice) {
    let target = notice.target.as_ref().map(troupe_app::notifications::Target::encode);
    post(&notice.title, &notice.body, target);
}

/// Reads whether the system lets Troupe show notifications, after asking the user when the read
/// asks and the system has a prompt (macOS). The window hears the answer
/// (`troupe_app::set_permission_reader`).
pub fn read_notification_permission(read: PermissionRead) {
    #[cfg(target_os = "macos")]
    {
        if read.ask {
            rune_notify::request_permission(move |p| tell_permission(read, permission_of(p)));
        } else {
            rune_notify::permission(move |p| tell_permission(read, permission_of(p)));
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Off the window's thread: the system's notification service can be slow to answer.
        let spawned = std::thread::Builder::new().name("notify-permission".into()).spawn(move || system_permission(read));
        if let Err(e) = spawned {
            log::warn!("[notify] no permission thread: {e}");
        }
    }
}

fn tell_permission(read: PermissionRead, permission: NotificationPermission) {
    let Some(handle) = CLICKS.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    handle.update(move |s, _| s.notification_permission(read, permission));
}

/// Linux has no permission: a notification server shows them, or there is none.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_permission(read: PermissionRead) {
    let permission = match notify_rust::get_server_information() {
        Ok(_) => NotificationPermission::Allowed,
        Err(e) => {
            log::info!("[notify] no notification server: {e}");
            NotificationPermission::Unavailable
        }
    };
    tell_permission(read, permission);
}

#[cfg(target_os = "windows")]
fn system_permission(read: PermissionRead) {
    if registered() {
        rune_notify::permission(move |p| tell_permission(read, permission_of(p)));
    } else {
        tell_permission(read, NotificationPermission::Unavailable);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn permission_of(permission: rune_notify::Permission) -> NotificationPermission {
    match permission {
        rune_notify::Permission::Allowed | rune_notify::Permission::Provisional => NotificationPermission::Allowed,
        rune_notify::Permission::NotDetermined => NotificationPermission::NotAsked,
        rune_notify::Permission::Denied => NotificationPermission::Denied,
        _ => NotificationPermission::Unavailable,
    }
}

/// Windows shows notifications only for an app it knows: registers Troupe once, and tries again
/// after a failure.
#[cfg(target_os = "windows")]
fn registered() -> bool {
    static REGISTERED: Mutex<bool> = Mutex::new(false);
    let mut done = REGISTERED.lock().unwrap_or_else(|e| e.into_inner());
    if !*done {
        let identity = rune_notify::Identity::new("com.termul-manager.rune", "Troupe Rune");
        *done = rune_notify::register(&identity).inspect_err(|e| log::warn!("[notify] {e}")).is_ok();
    }
    *done
}

/// Per click target, the id of the Linux notice on screen and waited on. Its newer ping replaces
/// it in place (`replaces_id`), so one waiting thread and one D-Bus connection serve each target,
/// as one `troupe-rune-{target}` notice does on macOS and Windows.
#[cfg(all(unix, not(target_os = "macos")))]
static SHOWN: Mutex<std::collections::BTreeMap<String, u32>> = Mutex::new(std::collections::BTreeMap::new());

/// Whether a notice the server showed as `id` needs a waiting thread of its own: not when it
/// replaced the target's waited-on notice in place, whose thread goes on waiting for it.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn needs_waiter(waited: Option<u32>, id: u32) -> bool {
    waited != Some(id)
}

/// The waiting thread of `target`'s notice ended (a click or a close): forget it, unless a
/// newer notice of the target took its place meanwhile.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn forget_waiter(shown: &mut std::collections::BTreeMap<String, u32>, target: &str, id: u32) {
    if shown.get(target) == Some(&id) {
        shown.remove(target);
    }
}

fn post(title: &str, body: &str, target: Option<String>) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut notification = notify_rust::Notification::new();
        notification.appname("Troupe").summary(title).body(body);
        let Some(target) = target else {
            return notification.show().inspect_err(|e| log::warn!("[notify] {e}")).is_ok();
        };
        notification.action("default", "Open");
        // Held across the show, so a waiter ending meanwhile cannot forget the notice we replace.
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        let waited = shown.get(&target).copied();
        if let Some(id) = waited {
            notification.id(id);
        }
        let handle = match notification.show() {
            Ok(handle) => handle,
            Err(e) => {
                log::warn!("[notify] {e}");
                return false;
            }
        };
        let id = handle.id();
        if !needs_waiter(waited, id) {
            return true;
        }
        // The old notice was gone (dismissed), so the server gave a new id: its thread is ending.
        shown.insert(target.clone(), id);
        drop(shown);
        // Blocks until the notice is clicked or closed; a replacement keeps the same id.
        let waiter = target.clone();
        let spawned = std::thread::Builder::new().name("notify-click".into()).spawn(move || {
            handle.wait_for_action(|action| {
                if action == "default" {
                    clicked(waiter.clone());
                }
            });
            forget_waiter(&mut SHOWN.lock().unwrap_or_else(|e| e.into_inner()), &waiter, id);
        });
        if let Err(e) = spawned {
            log::warn!("[notify] no click thread: {e}");
            forget_waiter(&mut SHOWN.lock().unwrap_or_else(|e| e.into_inner()), &target, id);
        }
        true
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        #[cfg(target_os = "windows")]
        if !registered() {
            return false;
        }
        // One notification per chat or terminal: its newer ping replaces the older one.
        let id = target.as_deref().map_or_else(|| "troupe-rune".to_owned(), |t| format!("troupe-rune-{t}"));
        let mut notification = rune_notify::Notification::new(id, title).body(body);
        if let Some(target) = target {
            notification = notification.info(TARGET_KEY, target);
        }
        rune_notify::post(&notification)
    }
}

/// A 32 px tray icon: the Troupe mark's colour as a rounded square.
fn icon() -> TrayIcon {
    const SIZE: u32 = 32;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = ((x as i32 - 15).abs().max(4) - 4, (y as i32 - 15).abs().max(4) - 4);
            let inside = dx * dx + dy * dy <= 12 * 12;
            pixels.extend_from_slice(if inside { &[0xe8, 0x6a, 0x33, 0xff] } else { &[0, 0, 0, 0] });
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels)
}

/// A value made once from a handle given earlier: `arm` keeps the handle, the first `fire`
/// after it makes the value, and every other `fire` does nothing.
pub(crate) struct Deferred<H, T> {
    pending: Option<H>,
    made: Option<T>,
}

impl<H, T> Deferred<H, T> {
    pub(crate) const fn new() -> Self {
        Self { pending: None, made: None }
    }

    pub(crate) fn arm(&mut self, handle: H) {
        self.pending = Some(handle);
    }

    /// Makes the value from the armed handle; false when unarmed or already fired.
    pub(crate) fn fire(&mut self, make: impl FnOnce(H) -> Option<T>) -> bool {
        let Some(handle) = self.pending.take() else { return false };
        self.made = make(handle);
        true
    }
}

thread_local! {
    /// The macOS tray, made on the main thread once AppKit has launched (`tray_on_ready`).
    static DEFERRED_TRAY: std::cell::RefCell<Deferred<AppHandle<State>, Tray>> =
        const { std::cell::RefCell::new(Deferred::new()) };
}

/// Makes the tray at the first ready window instead of now. A macOS status item made before
/// NSApplication launches aborts the app on macOS 15 (`CGSConnectionByID`), so it waits for
/// `on_ready`, which runs on the main thread after launch. Call from the main thread.
pub fn defer_tray(handle: AppHandle<State>) {
    DEFERRED_TRAY.with(|t| t.borrow_mut().arm(handle));
}

/// From `on_ready`: makes the deferred tray the first time, and nothing after that or when
/// none was deferred (headless, Linux, Windows).
pub fn tray_on_ready() {
    let made = DEFERRED_TRAY.with(|t| {
        let mut t = t.borrow_mut();
        t.fire(tray) && t.made.is_some()
    });
    if made {
        log::info!("[tray] made after launch");
    }
}

/// The tray: a click or Show brings the window back, Quit ends the app and its server. None
/// when the platform refuses one (no tray host on Linux, for one).
pub fn tray(handle: AppHandle<State>) -> Option<Tray> {
    let spec = TraySpec::new("troupe-rune", "Troupe", icon()).tooltip("Troupe").menu(vec![
        TrayItem::action("tray-show", "Show Troupe"),
        TrayItem::Separator,
        TrayItem::action("tray-quit", "Quit Troupe"),
    ]);
    let tray = Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token: Some(token) } => handle.activate(token),
        TrayEvent::Menu(id) if id == "tray-quit" => {
            log::info!("[tray] quit");
            handle.request_quit();
        }
        TrayEvent::Activate { token: None } | TrayEvent::Menu(_) => {
            log::info!("[tray] show");
            handle.open();
        }
        _ => {}
    });
    tray.inspect_err(|e| log::warn!("[tray] none: {e}")).ok()
}

#[cfg(test)]
#[path = "services_tray_tests.rs"]
mod tray_tests;

#[cfg(test)]
mod notify_tests {
    use super::{forget_waiter, needs_waiter};

    #[test]
    fn a_replaced_notice_keeps_its_waiter() {
        assert!(needs_waiter(None, 7), "the first notice of a target gets a waiter");
        assert!(!needs_waiter(Some(7), 7), "a notice replaced in place keeps the waiting thread");
        assert!(needs_waiter(Some(7), 9), "a dismissed notice's replacement is new and needs one");
    }

    #[test]
    fn an_ended_waiter_forgets_only_its_own_notice() {
        let mut shown = std::collections::BTreeMap::from([("chat:a".to_owned(), 9_u32)]);
        forget_waiter(&mut shown, "chat:a", 7);
        assert_eq!(shown.get("chat:a"), Some(&9), "a newer notice of the target stays");
        forget_waiter(&mut shown, "chat:a", 9);
        assert!(shown.is_empty());
    }
}
