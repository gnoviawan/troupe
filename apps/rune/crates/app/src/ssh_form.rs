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
