//! The host editor's Sign-in fields for a key or a password (`SSHHostEditor.tsx`): the key
//! picker over `~/.ssh`, the path with Browse, what the host says about the key, and a secret
//! field that appears only when it has something to unlock. Copy and states are React's.

use rune::{El, col, row, text, text_input};
use theme::Tokens;
use ui::overlay::{FieldMenu as _, Select};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::ssh_keys::{KeyHelpLine, key_help_line, key_option_label, secret_copy, shows_passphrase};
use crate::ssh_view::{field, glyph};

/// The picker's key (its listbox is `ssh-form-key-picker-listbox`).
pub const PICKER: &str = "ssh-form-key-picker";

fn label(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(sans(12.0, 500.0, 16.0)).color(t.colors.muted_foreground)
}

fn help(t: &Tokens, key: &str, words: impl Into<String>, problem: bool) -> El {
    let ink = if problem { t.colors.destructive } else { t.colors.muted_foreground };
    text(words.into()).key(key.to_owned()).font(sans(12.0, 400.0, 16.0)).color(ink).wrap()
}

fn has_stored(s: &State, passphrase: bool) -> bool {
    s.ssh.form.id.as_deref().and_then(|id| s.ssh.model.profile(id)).is_some_and(|p| if passphrase { p.has_stored_passphrase } else { p.has_stored_password })
}

/// The picker over the keys found in `~/.ssh`; the one whose path is typed shows as picked.
fn picker(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let keys = &s.ssh.form.keys;
    let labels: Vec<String> = keys.local.iter().map(key_option_label).collect();
    let options: Vec<&str> = labels.iter().map(String::as_str).collect();
    let typed = &s.ssh.form.key_path.text;
    let value = keys.local.iter().position(|k| &k.path == typed);
    Select::new(PICKER, &options)
        .value(value)
        .label("Keys found in ~/.ssh")
        .placeholder("Choose a key from ~/.ssh")
        .width(472.0)
        .height(34.0)
        .open(keys.picker_open)
        .on_open(|s: &mut State| s.ssh.form.keys.picker_open = !s.ssh.form.keys.picker_open)
        .on_pick(|s: &mut State, index| s.ssh_pick_key(index))
        .on_close(|s: &mut State| s.ssh.form.keys.picker_open = false)
        .build(t, layer)
}

/// The key path with Browse beside it.
fn path_row(t: &'static Tokens, s: &State) -> El {
    let c = &t.colors;
    let invalid = s.ssh.form.keys.info.as_ref().and_then(crate::ssh_keys::key_problem).is_some();
    let input = text_input(&s.ssh.form.key_path, mono(12.0, 400.0, 16.0))
        .single_line()
        .align_y(rune::Align::Center)
        .key("ssh-form-key")
        .label("Private key path")
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(34.0)
        .px(12.0)
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, if invalid { c.destructive } else { c.border })
        .focus_ring(1.0, 0.0, c.focus_ring)
        .placeholder("~/.ssh/id_ed25519".to_owned(), c.muted_foreground)
        .on_edit_menu(|s: &mut State| &mut s.ssh.form.key_path);
    let browse = Button::new("Browse")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .icon(glyph("FolderOpen"))
        .build(t)
        .key("ssh-form-key-browse")
        .h(34.0)
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.ssh_browse_key(tx));
    row().w_full().gap(8.0).child(input).child(browse)
}

/// Private key: the picker (when `~/.ssh` has keys), the path, the key's own line, and the
/// passphrase field when the key has one or one is saved.
pub(crate) fn key_fields(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Vec<El> {
    let form = &s.ssh.form;
    let mut block = col().w_full().gap(4.0).child(label(t, "Private key"));
    if !form.keys.local.is_empty() {
        block = block.child(picker(s, t, layer));
    }
    block = block.child(path_row(t, s));
    let line = match key_help_line(form.keys.info.as_ref()) {
        KeyHelpLine::Problem(words) => help(t, "ssh-form-key-help", words, true),
        KeyHelpLine::Hint(words) => help(t, "ssh-form-key-help", words, false),
    };
    let mut out = vec![block.child(line)];
    let stored = has_stored(s, true);
    // A passphrase still typed in stays on screen: Save sends it, so it is never hidden.
    if shows_passphrase(form.keys.info.as_ref(), stored) || !form.passphrase.text.is_empty() {
        let (placeholder, hint) = secret_copy(stored);
        out.push(
            col()
                .w_full()
                .gap(4.0)
                .child(secret_input(t, "Key passphrase", &form.passphrase, "ssh-form-passphrase", |s| &mut s.ssh.form.passphrase, form.show_passphrase, |s| s.ssh.form.show_passphrase = !s.ssh.form.show_passphrase, placeholder))
                .child(help(t, "ssh-form-passphrase-help", hint, false)),
        );
    }
    out
}

/// Password: saved in the keychain, with what leaving it empty does.
pub(crate) fn password_field(s: &State, t: &'static Tokens) -> El {
    let stored = has_stored(s, false);
    let (placeholder, hint) = secret_copy(stored);
    col()
        .w_full()
        .gap(4.0)
        .child(secret_input(t, "Password", &s.ssh.form.password, "ssh-form-password", |s| &mut s.ssh.form.password, s.ssh.form.show_password, |s| s.ssh.form.show_password = !s.ssh.form.show_password, placeholder))
        .child(help(t, "ssh-form-password-help", hint, false))
}

/// `SecretInput`: a secret field with a Show/Hide button inside its right edge (`aria-label`
/// `Show` or `Hide`, pressed while the text shows). `key` names the input; the button is
/// `{key}-toggle`.
#[allow(clippy::too_many_arguments)]
fn secret_input(
    t: &'static Tokens,
    caption: &str,
    edit: &rune::TextEdit,
    key: &str,
    on_edit: fn(&mut State) -> &mut rune::TextEdit,
    shown: bool,
    toggle: fn(&mut State),
    placeholder: &str,
) -> El {
    let c = &t.colors;
    let input = text_input(edit, sans(14.0, 400.0, 20.0))
        .single_line()
        .align_y(rune::Align::Center)
        .secure()
        .revealed(shown)
        .key(key.to_owned())
        .label(caption.to_owned())
        .color(c.foreground)
        .w_full()
        .h(34.0)
        .pl(12.0)
        .pr(36.0)
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, c.border)
        .focus_ring(1.0, 0.0, c.focus_ring)
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .on_edit_menu(on_edit);
    let button = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(if shown { "Hide" } else { "Show" })
        .checked(shown)
        .size(28.0, 28.0)
        .radius(6.0)
        .center()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .child(rune::icon(glyph(if shown { "EyeOff" } else { "Eye" }), 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(move |s: &mut State| toggle(s))
        .pin(None, Some(3.0), Some(4.0), None);
    col()
        .w_full()
        .gap(4.0)
        .child(label(t, caption))
        .child(row().w_full().child(input).child(button))
}
