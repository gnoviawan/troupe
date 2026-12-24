use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use crate::tests::{runtime_at, runtime_with, showing_alpha, tap};
use crate::{Route, State};

fn window() -> Runtime<State> {
    let mut rt = runtime_with(showing_alpha(), (1280.0, 800.0));
    // A bare test runtime has no app key handler, and Escape closes Settings through it.
    rt.on_key = Some(|s, key, tx| crate::keys::on_key(s, key, tx));
    rt.settle_all();
    rt.frame(0.048);
    rt
}

/// Every element keyed `key`, exiting ones included.
fn all(rt: &Runtime<State>, key: &str) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).collect()
}

/// Over the frames Rune's default 0.3 s fade would span, `shows` is whole and `gone` has left.
fn lands_at_once(rt: &mut Runtime<State>, shows: &[&str], gone: &[&str]) {
    for frame in 0..20 {
        for key in shows {
            let found = all(rt, key);
            assert_eq!(found.len(), 1, "frame {frame}: {key} is mounted once");
            assert_eq!(found[0].opacity, 1.0, "frame {frame}: {key} shows whole");
            assert!(!found[0].exiting, "frame {frame}: {key} stays");
        }
        for key in gone {
            assert!(all(rt, key).is_empty(), "frame {frame}: {key} left at once");
        }
        rt.frame(0.016);
    }
}

fn escape(rt: &mut Runtime<State>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn change(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.frame(0.016);
}

#[test]
fn settings_opens_changes_page_and_closes_at_once() {
    let mut rt = window();
    tap(&mut rt, "rail-settings");
    lands_at_once(&mut rt, &["settings-window", "settings-rail", "settings-page-preferences"], &[]);
    tap(&mut rt, "page-terminal");
    lands_at_once(&mut rt, &["settings-page-terminal"], &["settings-page-preferences"]);
    tap(&mut rt, "settings-back");
    lands_at_once(&mut rt, &["shell-main"], &["settings-window"]);
    tap(&mut rt, "rail-settings");
    escape(&mut rt);
    lands_at_once(&mut rt, &["shell-main"], &["settings-window"]);
}

#[test]
fn a_quick_chat_and_a_project_swap_at_once() {
    let mut rt = window();
    tap(&mut rt, "rail-new-quick-chat");
    lands_at_once(&mut rt, &["quick-chat-main"], &[]);
    tap(&mut rt, "project-item-p-a");
    lands_at_once(&mut rt, &["shell-main"], &["quick-chat-main"]);
}

#[test]
fn snapshots_and_the_workspace_swap_at_once() {
    let mut rt = window();
    change(&mut rt, State::open_snapshots);
    lands_at_once(&mut rt, &["snapshots-page"], &["shell-main"]);
    change(&mut rt, |s| s.route = Route::Workspace);
    lands_at_once(&mut rt, &["shell-main"], &["snapshots-page"]);
}

#[test]
fn the_command_palette_opens_and_closes_at_once() {
    let mut rt = window();
    tap(&mut rt, "rail-search");
    lands_at_once(&mut rt, &["palette-scrim", "palette-panel"], &[]);
    escape(&mut rt);
    lands_at_once(&mut rt, &["shell-main"], &["palette-scrim", "palette-panel"]);
}

/// The swap lands its own commit alone: a small part moving afterwards still animates.
#[test]
fn a_panel_opened_after_a_swap_still_fades_in() {
    // The side panel opens only once the shell's layout is read.
    let mut rt = runtime_at((1280.0, 800.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "settings-back");
    tap(&mut rt, "tool-strip-changes");
    let panel = all(&rt, "side-panel");
    assert_eq!(panel.len(), 1);
    assert!(panel[0].opacity < 1.0, "the side panel is part way in, at {}", panel[0].opacity);
}
