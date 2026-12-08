use client::link::Status;
use model::settings::project::Shell;
use model::workspace::Tab;

use crate::tests::{loaded, present, runtime_at, tap};
use crate::tool_strip::{self, ShellRows};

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

#[test]
fn the_strip_opens_a_browser_tab_and_names_a_live_connection() {
    let mut rt = runtime_at((1280.0, 800.0));
    assert!(present(&rt, "tool-strip-browser"), "New browser tab");
    assert!(present(&rt, "connection-lamp"));
    let label = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("connection-lamp"))
        .and_then(|e| e.label.clone());
    assert_eq!(label.as_deref(), Some("Connected"));
    tap(&mut rt, "tool-strip-browser");
    let browser = model::workspace::leaves(rt.state.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().cloned())
        .any(|tab| matches!(tab, Tab::Browser { .. }));
    assert!(browser, "the strip opened a browser tab");
}

#[test]
fn the_lamp_offers_a_retry_when_the_host_is_offline() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.connection.note_control(&Status::HostOffline, s.now);
        s.status = Status::HostOffline;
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
