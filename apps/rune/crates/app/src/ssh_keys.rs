//! The host editor's private key help (`SSHHostEditor.tsx:180,197`): the keys found in
//! `~/.ssh` (`ssh_list_keys`) offered as a picker, and the chosen key inspected after a short
//! pause (`ssh_inspect_key`) to explain a key Troupe cannot use and to ask for a passphrase
//! only when the key has one. Only the desktop's own server answers (SSH is served there only),
//! which is React's `desktop` check.
//!
//! The host reads only the key file's header and returns its path, type and whether a
//! passphrase protects it; key material never reaches this client. Logs name the outcome only:
//! no path, key type or passphrase.

use rune::TextEdit;
use serde::Deserialize;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::ssh::{Call, EDITOR};
use crate::sync::Pending;

/// How long the key path rests before it is inspected (React's 250 ms debounce).
pub const INSPECT_DELAY: f64 = 0.25;

/// `SSHKeyFileStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyStatus {
    Ok,
    NotFound,
    Unreadable,
    NotPrivateKey,
    PuttyFormat,
}

/// `SSHKeyFileInfo`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub path: String,
    pub status: KeyStatus,
    /// Protected by a passphrase.
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub key_type: Option<String>,
}

/// The editor's key state; it starts empty each time the editor opens.
#[derive(Default)]
pub struct KeyHelp {
    /// The keys found in `~/.ssh`, once the host answered.
    pub local: Vec<KeyInfo>,
    /// What the host said about the typed path; kept while the next answer is out, as React
    /// keeps `keyInfo` until the new reply lands.
    pub info: Option<KeyInfo>,
    /// The path the editor wants inspected; empty when its sign-in is not a key.
    target: String,
    /// When the inspect for `target` goes out.
    due: Option<f64>,
    /// Which request's answer still counts; each new target drops the one in flight.
    seq: u64,
    /// The picker's listbox is open.
    pub picker_open: bool,
}

impl KeyHelp {
    /// A fresh editor's key help that keeps counting from `before`, so an inspection still out
    /// from an earlier opening never matches one this opening sends.
    pub(crate) fn reopened(before: &KeyHelp) -> KeyHelp {
        KeyHelp { seq: before.seq, ..KeyHelp::default() }
    }
}

/// `keyProblem`: copy for a key file that cannot be used, or `None` when it is fine.
pub fn key_problem(info: &KeyInfo) -> Option<&'static str> {
    match info.status {
        KeyStatus::Ok => None,
        KeyStatus::NotFound => Some("No file at this path."),
        KeyStatus::Unreadable => Some("Troupe cannot read this file. Check its permissions."),
        KeyStatus::PuttyFormat => Some("This is a PuTTY .ppk key. Convert it to OpenSSH format with PuTTYgen first."),
        KeyStatus::NotPrivateKey if info.path.ends_with(".pub") => Some("This is the public key. Choose the matching file without .pub."),
        KeyStatus::NotPrivateKey => Some("This file is not a private key."),
    }
}

/// The line under the key field: a problem (destructive), what the key is, or the default hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyHelpLine {
    Problem(&'static str),
    Hint(String),
}

pub fn key_help_line(info: Option<&KeyInfo>) -> KeyHelpLine {
    if let Some(problem) = info.and_then(key_problem) {
        return KeyHelpLine::Problem(problem);
    }
    match info.filter(|i| i.status == KeyStatus::Ok) {
        Some(i) => {
            let kind = i.key_type.as_deref().unwrap_or("Private key");
            let protection = if i.encrypted { ", protected by a passphrase." } else { ", no passphrase." };
            KeyHelpLine::Hint(format!("{kind}{protection}"))
        }
        None => KeyHelpLine::Hint("OpenSSH or PEM format. The key stays where it is.".to_owned()),
    }
}

/// A picker option: the file name, with the key type and `passphrase` when known.
pub fn key_option_label(key: &KeyInfo) -> String {
    let name = key.path.rsplit(['/', '\\']).next().unwrap_or(&key.path);
    let mut label = name.to_owned();
    if let Some(kind) = &key.key_type {
        label.push_str(" · ");
        label.push_str(kind);
    }
    if key.encrypted {
        label.push_str(" · passphrase");
    }
    label
}

/// The key needs a passphrase field: the host says it is protected, or one is saved already.
pub fn shows_passphrase(info: Option<&KeyInfo>, has_stored: bool) -> bool {
    has_stored || info.is_some_and(|i| i.status == KeyStatus::Ok && i.encrypted)
}

/// A secret field's placeholder and help, for the password and the key passphrase alike.
pub fn secret_copy(has_stored: bool) -> (&'static str, &'static str) {
    if has_stored {
        ("Saved — type to replace", "Saved in your system keychain. Leave empty to keep it.")
    } else {
        ("Optional", "Saved in your system keychain. Leave empty to be asked when you connect.")
    }
}

impl State {
    /// The editor opened: list the keys in `~/.ssh`.
    pub(crate) fn ssh_keys_editor_opened(&mut self) {
        if !self.ssh_available() {
            return;
        }
        log::info!("[ssh] listing keys for the host editor");
        self.call(WsRequestType::SshListKeys, json!({}), Pending::Ssh(Call::Keys));
    }

    /// The key list answered. A failure leaves the picker off, as React does.
    pub(crate) fn ssh_keys_listed(&mut self, result: Result<Option<serde_json::Value>, troupe_protocol::ws::WsError>) {
        if !self.overlays.is_open(EDITOR) {
            return;
        }
        match result {
            Ok(Some(data)) => match serde_json::from_value::<Vec<KeyInfo>>(data) {
                Ok(keys) => {
                    log::info!("[ssh] {} keys found for the host editor", keys.len());
                    self.ssh.form.keys.local = keys;
                }
                Err(e) => log::warn!("[ssh] unreadable key list: {e}"),
            },
            Ok(None) => {}
            Err(e) => log::warn!("[ssh] listing keys failed: {}", e.code),
        }
    }

    /// Picks a key from `~/.ssh`: its path fills the field.
    pub(crate) fn ssh_pick_key(&mut self, index: usize) {
        let Some(key) = self.ssh.form.keys.local.get(index) else { return };
        let path = key.path.clone();
        self.ssh.form.key_path = TextEdit::new(&path);
        self.ssh.form.keys.picker_open = false;
    }

    /// Browse: the system file dialog for a private key (`handleBrowseKey`).
    pub(crate) fn ssh_browse_key(&mut self, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions { title: "Choose a private key".into(), ..Default::default() };
        tx.open_file(options, |s: &mut State, answer, _tx| match answer {
            Ok(Some(path)) => s.ssh.form.key_path = TextEdit::new(path.to_string_lossy().as_ref()),
            Ok(None) => log::info!("[ssh] key picker cancelled"),
            Err(e) => {
                log::warn!("[ssh] the key file dialog failed: {e}");
                s.toast_error(&format!("Could not open the file picker: {e}"), "");
            }
        });
    }

    /// Each poll: when the typed path changed, wait out [`INSPECT_DELAY`], then ask the host
    /// about it. Returns whether the frame changed and when to poll next.
    pub(crate) fn ssh_keys_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let open = self.overlays.is_open(EDITOR) && self.ssh_available();
        let form = &mut self.ssh.form;
        let wanted = if open && form.auth == "key" { form.key_path.text.trim().to_owned() } else { String::new() };
        let mut changed = false;
        if wanted != form.keys.target {
            form.keys.target = wanted.clone();
            form.keys.seq += 1;
            form.keys.due = (!wanted.is_empty()).then_some(now + INSPECT_DELAY);
            if wanted.is_empty() && form.keys.info.take().is_some() {
                changed = true;
            }
        }
        let Some(due) = form.keys.due else { return (changed, None) };
        if due > now {
            return (changed, Some(due));
        }
        form.keys.due = None;
        let seq = form.keys.seq;
        let path = form.keys.target.clone();
        // The path stays out of the log: it can name a user's home folder.
        log::info!("[ssh] inspecting the chosen key");
        self.call(WsRequestType::SshInspectKey, json!({ "path": path }), Pending::Ssh(Call::Inspect(seq)));
        (changed, None)
    }

    /// The host's answer about the typed path; one for an earlier path is dropped.
    pub(crate) fn ssh_key_inspected(&mut self, seq: u64, result: Result<Option<serde_json::Value>, troupe_protocol::ws::WsError>) {
        if seq != self.ssh.form.keys.seq || !self.overlays.is_open(EDITOR) {
            return;
        }
        match result {
            Ok(Some(data)) => match serde_json::from_value::<KeyInfo>(data) {
                Ok(info) => {
                    log::info!("[ssh] key inspected: {:?}", info.status);
                    self.ssh.form.keys.info = Some(info);
                }
                Err(e) => log::warn!("[ssh] unreadable key inspection: {e}"),
            },
            Ok(None) => {}
            Err(e) => log::warn!("[ssh] inspecting the key failed: {}", e.code),
        }
    }
}

#[cfg(test)]
#[path = "ssh_keys_tests.rs"]
mod tests;
