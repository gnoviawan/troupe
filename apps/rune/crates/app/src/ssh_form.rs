//! The host editor's save (`SSHHostEditor`): address, sign-in, and the Organize fields
//! (label, group, tags). A typed secret leaves with the request and is not logged.

use model::ssh::Profile;
use model::ssh::library::parse_tags;
use rune::TextEdit;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::ssh::{Call, EDITOR};
use crate::sync::Pending;

fn text(edit: &TextEdit) -> String {
    edit.text.trim().to_owned()
}

/// A pasted `user@host:port` in its parts, an IPv6 address without its brackets
/// (`splitAddress`). A bare IPv6 address has more than one colon, so no port is read from it.
fn split_address(typed: &str) -> (Option<String>, String, Option<String>) {
    let typed = typed.trim();
    let (user, host) = match typed.rsplit_once('@') {
        Some((user, host)) if !user.is_empty() => (Some(user.to_owned()), host),
        _ => (None, typed),
    };
    let is_port = |p: &str| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    if let Some((inside, rest)) = host.strip_prefix('[').and_then(|h| h.split_once(']')).filter(|(inside, _)| !inside.is_empty()) {
        match rest.strip_prefix(':') {
            _ if rest.is_empty() => return (user, inside.to_owned(), None),
            Some(port) if is_port(port) => return (user, inside.to_owned(), Some(port.to_owned())),
            _ => {}
        }
    } else if let Some((name, port)) = host.split_once(':').filter(|(name, port)| !name.is_empty() && is_port(port)) {
        return (user, name.to_owned(), Some(port.to_owned()));
    }
    (user, host.to_owned(), None)
}

/// Whether the user changed `edit` since the form filled it in: a new field starts at the first
/// revision, also with a text.
fn typed_in(edit: &TextEdit) -> bool {
    edit.content_revision() != TextEdit::new("").content_revision()
}

impl State {
    pub(crate) fn ssh_edit_host(&mut self, profile_id: Option<&str>) {
        let profile = profile_id.and_then(|id| self.ssh.model.profile(id).cloned());
        let form = &mut self.ssh.form;
        let keys = crate::ssh_keys::KeyHelp::reopened(&form.keys);
        *form = crate::ssh::HostForm { keys, ..crate::ssh::HostForm::default() };
        match &profile {
            Some(p) => {
                form.id = Some(p.id.clone());
                form.name = TextEdit::new(&p.name);
                form.host = TextEdit::new(&p.host);
                form.port = TextEdit::new(&p.port.to_string());
                form.username = TextEdit::new(&p.username);
                form.auth = p.auth_method.clone();
                form.key_path = TextEdit::new(p.private_key_path.as_deref().unwrap_or_default());
                form.group = TextEdit::new(p.group.as_deref().unwrap_or_default());
                form.tags = TextEdit::new(
                    &p.tags
                        .as_ref()
                        .map(|tags| tags.join(", "))
                        .unwrap_or_default(),
                );
            }
            None => {
                form.port = TextEdit::new("22");
                form.auth = "key".into();
            }
        }
        self.overlays.open(EDITOR);
        self.ssh_keys_editor_opened();
    }

    /// Saves the editor's host. `connect` opens a session once the save is stored.
    pub(crate) fn ssh_save_host(&mut self, connect: bool) {
        let form = &mut self.ssh.form;
        form.tidied = form.typed();
        let (user, host, port) = split_address(&form.host.text);
        if host != form.host.text {
            form.host = TextEdit::new(&host);
        }
        if let Some(user) = user.filter(|_| form.username.text.trim().is_empty()) {
            form.username = TextEdit::new(&user);
        }
        if let Some(port) = port.filter(|_| !typed_in(&form.port)) {
            form.port = TextEdit::new(&port);
        }
        let (host, username) = (text(&form.host), text(&form.username));
        let Ok(port) = text(&form.port)
            .parse::<u16>()
            .map_err(drop)
            .and_then(|p| if p == 0 { Err(()) } else { Ok(p) })
        else {
            form.error = Some("Port must be a number from 1 to 65535.".into());
            return;
        };
        if host.is_empty() || username.is_empty() {
            form.error = Some("Enter the host address and the username.".into());
            return;
        }
        let existing = form
            .id
            .as_deref()
            .and_then(|id| self.ssh.model.profile(id))
            .cloned();
        let id = form
            .id
            .clone()
            .unwrap_or_else(|| format!("ssh-{:x}", (self.now * 1000.0) as u64));
        let name = Some(text(&form.name))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| host.clone());
        let key_path = Some(text(&form.key_path)).filter(|k| !k.is_empty() && form.auth == "key");
        let group = Some(text(&form.group)).filter(|g| !g.is_empty());
        let tags = parse_tags(&text(&form.tags));
        let profile = Profile {
            id,
            name,
            host,
            port,
            username,
            auth_method: form.auth.clone(),
            private_key_path: key_path,
            group,
            tags: (!tags.is_empty()).then_some(tags),
            ..existing.unwrap_or_default()
        };
        log::info!(
            "[ssh] saving host {} in group {}",
            profile.name,
            profile.group.as_deref().unwrap_or("none")
        );
        let password = (form.auth == "password").then(|| form.password.text.clone());
        let passphrase = (form.auth == "key").then(|| form.passphrase.text.clone());
        let payload =
            model::ssh::save_payload(&profile, password.as_deref(), passphrase.as_deref());
        // The typed secrets leave the form with the request.
        form.password = TextEdit::default();
        form.passphrase = TextEdit::default();
        form.error = None;
        form.saving = true;
        self.call(
            WsRequestType::SshSaveProfile,
            payload,
            Pending::Ssh(Call::Save {
                profile: Box::new(profile),
                connect,
            }),
        );
    }
}
