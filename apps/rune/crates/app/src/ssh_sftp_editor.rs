//! SFTP remote file editor lifecycle (`SSHFileEditor` and `SSHFileExplorer` dirty guard):
//! opening remote files with stale-read and unsaved-edit protection, `Mod+S` keyboard save,
//! in-flight write state, the `"Unsaved changes"` confirmation dialog, and clickable folder
//! breadcrumb segments.

use model::ssh::sftp::{self, Entry};
use rune::{Key, KeyEvent};
use serde_json::json;
use troupe_protocol::ws::WsRequestType;
use ui::overlay::ToastKind;

use crate::State;
use crate::ssh::{Call, FILE_EDITOR, UNSAVED_FILE, edit};
use crate::sync::Pending;

/// True when `key` is the `Mod+S` save chord (`Cmd+S` on macOS, `Ctrl+S` elsewhere).
pub(crate) fn is_save_chord(key: &KeyEvent) -> bool {
    if key.mods.alt || key.mods.shift {
        return false;
    }
    match &key.key {
        Key::Command(c) => c.eq_ignore_ascii_case(&'s'),
        Key::Text(t) if key.mods.cmd || key.mods.ctrl => t.eq_ignore_ascii_case("s"),
        _ => false,
    }
}

/// Splits a remote POSIX path into `(label, target_path)` breadcrumb segments, matching
/// `pathSegments` in `SftpBreadcrumb.tsx`.
pub(crate) fn path_segments(path: &str) -> Vec<(String, String)> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let mut out = Vec::with_capacity(parts.len() + 1);
    out.push(("/".to_owned(), "/".to_owned()));
    let mut built = String::new();
    for part in parts {
        built.push('/');
        built.push_str(part);
        out.push((part.to_owned(), built.clone()));
    }
    out
}

impl State {
    /// Whether the currently open SFTP file buffer has unsaved modifications.
    pub(crate) fn sftp_file_dirty(&self) -> bool {
        self.ssh
            .model
            .editing_file
            .as_ref()
            .is_some_and(|file| self.ssh.file_text.text != file.original_content)
    }

    /// Blocks replacing a dirty open SFTP file with another remote file, matching
    /// `blockedByUnsavedEdits` in `SSHFileExplorer.tsx`.
    pub(crate) fn sftp_blocked_by_unsaved(&mut self, conn: &str, path: &str) -> bool {
        if !self.sftp_file_dirty() {
            return false;
        }
        let Some(file) = self.ssh.model.editing_file.as_ref() else {
            return false;
        };
        if file.connection_id != conn || file.path != path {
            let name = file.name.clone();
            log::info!("[ssh] blocked opening {path} while {name} has unsaved edits");
            self.toast_error(&format!("Save or discard your changes to {name} first."), "");
        } else {
            self.overlays.open(FILE_EDITOR);
        }
        true
    }

    /// Starts reading `entry` into the SFTP editor unless blocked by unsaved changes.
    pub(crate) fn sftp_open_file(&mut self, conn: &str, entry: &Entry) {
        if self.sftp_blocked_by_unsaved(conn, &entry.path) {
            return;
        }
        self.ssh.open_request += 1;
        let request = self.ssh.open_request;
        let payload = json!({ "request": { "connectionId": conn, "remotePath": entry.path } });
        let call = Call::Read {
            conn: conn.to_owned(),
            path: entry.path.clone(),
            name: entry.name.clone(),
            request,
        };
        self.call(WsRequestType::SftpReadFile, payload, Pending::Ssh(call));
    }

    /// Installs a finished `SftpReadFile` reply when it is still the newest request and no
    /// unsaved edits started while the read was in flight.
    pub(crate) fn sftp_read_settled(
        &mut self,
        conn: String,
        path: String,
        name: String,
        request: u64,
        failed: Option<(String, String)>,
        content: Option<&str>,
    ) {
        if request != self.ssh.open_request {
            return;
        }
        if self.sftp_blocked_by_unsaved(&conn, &path) {
            return;
        }
        match (failed, content) {
            (None, Some(content)) => {
                let file = model::ssh::EditingFile {
                    connection_id: conn,
                    path,
                    name,
                    content: content.to_owned(),
                    original_content: content.to_owned(),
                };
                self.ssh.file_text = edit(content);
                self.ssh.file_saving = false;
                self.ssh.model.set_editing_content(content);
                self.ssh.model.set_editing_file(Some(file));
                self.close(UNSAVED_FILE);
                self.overlays.open(FILE_EDITOR);
            }
            (failed, _) => {
                log::warn!("[ssh] could not open remote file {name}");
                self.toast_error(&format!("Couldn't open {name}"), &failed.map(|f| f.1).unwrap_or_default());
            }
        }
    }

    /// Writes the open SFTP buffer back to the remote host.
    pub(crate) fn sftp_save_file(&mut self) {
        if self.ssh.file_saving {
            return;
        }
        let Some(file) = self.ssh.model.editing_file.as_mut() else {
            return;
        };
        file.content = self.ssh.file_text.text.clone();
        let (conn, path, content) = (file.connection_id.clone(), file.path.clone(), file.content.clone());
        self.ssh.model.set_editing_content(&content);
        self.ssh.file_saving = true;
        log::info!("[ssh] saving remote file {}", sftp::local_file_name(&path));
        let payload = json!({ "request": { "connectionId": conn, "remotePath": path, "content": content } });
        self.call(
            WsRequestType::SftpWriteFile,
            payload,
            Pending::Ssh(Call::Write { conn, path, content }),
        );
    }

    /// Settles an `SftpWriteFile` reply, advancing `original_content` only to the written snapshot.
    pub(crate) fn sftp_write_settled(
        &mut self,
        conn: String,
        path: String,
        content: String,
        failed: Option<(String, String)>,
    ) {
        // The file may have been closed, and another opened, while the write was out.
        let open = self
            .ssh
            .model
            .editing_file
            .as_mut()
            .filter(|f| f.connection_id == conn && f.path == path);
        let is_open = open.is_some();
        if is_open {
            self.ssh.file_saving = false;
        }
        match failed {
            Some((_, message)) => {
                log::warn!("[ssh] remote file save failed for {}", sftp::local_file_name(&path));
                self.toast_error("Couldn't save the file", &message);
            }
            None => {
                if let Some(file) = open {
                    file.original_content = content;
                }
                if is_open {
                    self.close(UNSAVED_FILE);
                }
                self.toasts.push(
                    self.now,
                    ToastKind::Success,
                    format!("Saved {}", sftp::local_file_name(&path)),
                    None,
                );
            }
        }
    }

    /// Requests closing the SFTP file editor, raising the `"Unsaved changes"` confirm when dirty.
    pub(crate) fn sftp_close_file(&mut self) {
        if self.sftp_file_dirty() {
            log::info!("[ssh] prompting before closing dirty remote file");
            self.overlays.open(UNSAVED_FILE);
        } else {
            self.sftp_discard_file();
        }
    }

    /// Dismisses the `"Unsaved changes"` confirm and returns to the open SFTP buffer.
    pub(crate) fn sftp_keep_editing_file(&mut self) {
        self.close(UNSAVED_FILE);
    }

    /// Discards unsaved SFTP edits and closes both the confirm and the file editor.
    pub(crate) fn sftp_discard_file(&mut self) {
        self.ssh.file_saving = false;
        self.ssh.model.set_editing_file(None);
        self.close(UNSAVED_FILE);
        self.close(FILE_EDITOR);
    }
}

#[cfg(test)]
#[path = "ssh_sftp_editor_tests.rs"]
mod tests;
