use client::link::Status;
use model::settings::project::Shell;
use model::workspace::Tab;
use rune::{PointerPress, Runtime};

use crate::tests::{loaded, present, runtime_at, tap};
use crate::tool_strip::{self, ShellRows};
use crate::State;

fn shell(name: &str, path: &str) -> Shell {
    Shell {
        name: name.into(),
        path: path.into(),
        display_name: name.into(),
    }
}

#[test]
fn the_preferred_shell_is_default_and_listed_first() {
    let mut s = loaded();
    s.settings_ui.shells = Some(vec![shell("bash", "/bin/bash"), shell("zsh", "/bin/zsh")]);
    s.settings_ui.shells_default = Some("/bin/bash".into());
    s.settings
        .settings
        .insert("defaultShell".into(), serde_json::json!("zsh"));
    match tool_strip::shell_rows(&s) {
        ShellRows::Found { rows, default_path } => {
            assert_eq!(default_path.as_deref(), Some("/bin/zsh"));
            assert_eq!(rows[0].path, "/bin/zsh");
        }
        other => panic!("expected shells, got {other:?}"),
    }
}

/// React shows New browser tab on desktop and the connection lamp on the web client.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_desktop_strip_opens_a_browser_tab_and_hides_the_lamp() {
    let mut rt = runtime_at((1280.0, 800.0));
    assert!(present(&rt, "tool-strip-browser"), "New browser tab");
    assert!(!present(&rt, "connection-lamp"), "the desktop app hides the lamp");
    rt.update(|s, _| {
        s.session.connection.note_control(&Status::HostOffline, s.now);
        s.retry_host_offline();
    });
    tap(&mut rt, "tool-strip-browser");
    let browser = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().cloned())
        .any(|tab| matches!(tab, Tab::Browser { .. }));
    assert!(browser, "the strip opened a browser tab");
}

/// React shows the connection lamp on the web client and hides New browser tab.
#[cfg(target_arch = "wasm32")]
#[test]
fn the_web_strip_shows_the_lamp_and_hides_the_browser_button() {
    let mut rt = runtime_at((1280.0, 800.0));
    assert!(!present(&rt, "tool-strip-browser"), "the web client hides New browser tab");
    assert!(present(&rt, "connection-lamp"));
    let label = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("connection-lamp"))
        .and_then(|e| e.label.clone());
    assert_eq!(label.as_deref(), Some("Connected"));
    rt.update(|s, _| {
        s.session.connection.note_control(&Status::HostOffline, s.now);
        s.session.status = Status::HostOffline;
    });
    rt.frame(0.05);
    let lamp = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("connection-lamp"))
        .expect("the connection lamp");
    assert_eq!(lamp.label.as_deref(), Some("Host offline. Select to retry."));
    assert_eq!(lamp.role, "button");
}

/// A runtime on alpha with its chat open and two notes on it.
fn notes_on_a_chat() -> Runtime<State> {
    use model::notes::{NoteColor, NoteKind, ThreadNote};
    use serde_json::Value;
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    assert!(s.session.workspace.ready, "alpha's workspace shows");
    // The layout record has loaded, so the strip's press opens the side panel. Answering read 1
    // instead would send the default layout's write as call 9, ahead of the terminals read.
    s.layout.status = model::shell_layout::Status::Ready;
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.update(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.session.chat.notes.by_chat.insert(
            "chat-1".into(),
            vec![
                ThreadNote {
                    id: "n1".into(),
                    chat_id: "chat-1".into(),
                    kind: NoteKind::Freeform,
                    color: NoteColor::Amber,
                    comment: "remember this".into(),
                    source_author: Some("You".into()),
                    created_at: crate::ids::now_ms(),
                    ..ThreadNote::default()
                },
                ThreadNote {
                    id: "n2".into(),
                    chat_id: "chat-1".into(),
                    kind: NoteKind::Freeform,
                    color: NoteColor::Blue,
                    comment: "and this".into(),
                    ..ThreadNote::default()
                },
            ],
        );
    });
    rt.frame(0.05);
    rt
}

/// The words inside the strip's Notes button, its count badge included.
fn notes_badge(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements();
    let Some(button) = elements.iter().find(|e| e.key.as_deref() == Some("tool-strip-notes") && !e.exiting) else {
        return Vec::new();
    };
    elements
        .iter()
        .filter(|e| e.path.starts_with(&button.path) && !e.exiting)
        .filter_map(|e| e.text.clone())
        .collect()
}

#[test]
fn the_notes_buttons_show_the_open_chats_note_count_and_its_cards_name_the_author() {
    let mut rt = notes_on_a_chat();
    assert_eq!(notes_badge(&rt), ["2"], "the strip's Notes button counts the shown chat's notes");
    tap(&mut rt, "tool-strip-notes");
    assert!(present(&rt, "notes-panel-count"), "the panel header counts them too");
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "You"), "the card names its author: {words:?}");
    assert!(words.iter().any(|w| w == "now"), "and its age: {words:?}");
}

/// React's `ShellToolStrip` draws no count badge while the SSH workspace is open
/// (`id === 'changes' && changedCount > 0 && !sshOpen`).
#[test]
fn an_ssh_workspace_hides_the_strip_badges() {
    let mut rt = notes_on_a_chat();
    assert_eq!(notes_badge(&rt), ["2"]);
    rt.update(|s, _| s.ssh.model.workspace_open = true);
    rt.frame(0.05);
    assert!(notes_badge(&rt).is_empty(), "no badge while an SSH workspace is open");
}

#[test]
fn a_pending_shell_list_keeps_the_saved_shell() {
    let mut s = crate::tests::loaded();
    s.settings
        .settings
        .insert("defaultShell".into(), serde_json::json!("/bin/zsh"));
    s.settings_ui.shells_loading = true;
    s.settings_ui.shells = None;
    assert_eq!(tool_strip::preferred_shell(&s).as_deref(), Some("/bin/zsh"));
    s.settings_ui.shells_loading = false;
    s.settings_ui.shells_failed = true;
    assert_eq!(tool_strip::preferred_shell(&s).as_deref(), Some("/bin/zsh"));
    s.settings_ui.shells_failed = false;
    s.settings_ui.shells = Some(vec![]);
    assert_eq!(tool_strip::preferred_shell(&s), None);
}

#[test]
fn the_shell_menu_says_default_where_a_reader_can_hear_it() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.settings_ui.shells = Some(vec![shell("Bash", "/bin/bash"), shell("Shell", "/bin/sh")]);
        s.settings_ui.shells_default = Some("/bin/bash".into());
        s.strip_menu = Some(PointerPress { x: 1100.0, y: 700.0 });
        s.overlays.open(tool_strip::SHELL_MENU);
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(
        tree.contains("Default"),
        "the Default mark stays in the accessibility tree"
    );
}
