//! The editor's Ctrl/⌘V reads the clipboard off the event thread, so its answer can land
//! after the editor gave way to a running command (CodeRabbit on #2539).

use client::terminal::{Command, Output};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;
use troupe_protocol::terminal::{WebTerminalEventPayload, WebTerminalRequestType};

use crate::tests::present;

fn lifecycle(kind: &str, generation: Option<u64>) -> Output {
    Output::Event(WebTerminalEventPayload::SessionLifecycle {
        terminal_id: "pty-1".into(),
        session_id: "s1".into(),
        kind: kind.into(),
        nonce: Some("n1".into()),
        prompt_suppressed: true,
        line_empty: true,
        exit_code: None,
        prompt_generation: generation,
        cwd: Some("/a".into()),
    })
}

/// A desktop runtime showing live terminal `pty-1` at a trusted prompt, the editor focused.
fn at_prompt() -> rune::Runtime<crate::State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(41, "p-a", Some(pane));
    s.terminal_output(Output::Reply {
        call: 41,
        result: Ok(json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 60, "rows": 20, "claim": "c" })),
    });
    s.session.terms.views.insert(
        "pty-1".into(),
        crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(60, 20)))),
    );
    s.session.terms.focused = Some("pty-1".into());
    s.terminal_output(lifecycle("InitShell", None));
    s.terminal_output(lifecycle("PromptReady", Some(1)));
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.01);
    rt.frame(0.02);
    let (x, y) = rt.find("command-editor-pty-1").expect("the editor");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.04);
    rt
}

fn writes(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.state
        .session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WebTerminalRequestType::Write, payload, .. } => payload["data"].as_str().map(str::to_owned),
            _ => None,
        })
        .collect()
}

#[test]
fn an_editor_paste_answered_after_the_command_started_does_not_reach_the_running_command() {
    let mut rt = at_prompt();
    assert!(present(&rt, "command-editor-pty-1"));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("rm -rf build");
    rt.use_clipboard(&clipboard);
    let paste = KeyEvent { key: Key::Command('v'), mods: Mods { cmd: true, ctrl: true, ..Mods::default() } };
    rt.key(paste);
    // The editor takes the key and asks for the clipboard; the answer comes a frame later.
    rt.frame(0.05);
    // The command starts before the clipboard answers: the editor gives way.
    rt.state.terminal_output(lifecycle("CommandStarted", None));
    rt.invalidate();
    for i in 1..=4 {
        rt.frame(0.04 + 0.02 * f64::from(i));
    }
    assert!(!present(&rt, "command-editor-pty-1"), "the editor gave way to the command");
    assert!(writes(&rt).is_empty(), "the late editor paste is dropped, not typed into the running command");
}

/// On the web the editor's drawn caret turns the page's input method on, so Ctrl+V reaches
/// Rune as the browser's paste event, with no field focused, not as a key (#2700).
#[test]
fn a_browser_paste_while_the_editor_has_focus_lands_in_the_draft() {
    let mut rt = at_prompt();
    assert_eq!(rt.presented_focus_key(), Some("command-editor-pty-1"));
    rt.paste("echo ctrlv-qa");
    rt.frame(0.06);
    assert_eq!(rt.state.session.terms.editor.lines["pty-1"].text(), "echo ctrlv-qa");
    rt.paste("echo ctrlv-qa");
    rt.frame(0.08);
    assert_eq!(rt.state.session.terms.editor.lines["pty-1"].text(), "echo ctrlv-qaecho ctrlv-qa", "a second paste doubles it");
    assert!(writes(&rt).is_empty(), "the paste stays in the draft");
}

/// The window takes a paste only while the editor has focus: elsewhere an unclaimed Ctrl+V
/// stays a plain key, with no clipboard read (on the web, the browser's permission prompt).
#[test]
fn the_window_paste_follows_the_editors_focus() {
    let mut rt = at_prompt();
    assert_eq!(rt.state.session.terms.editor.has_focus.as_deref(), Some("pty-1"));
    let (x, y) = rt.find("tab-term-pty-1").expect("the tab");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.06);
    assert_ne!(rt.presented_focus_key(), Some("command-editor-pty-1"));
    assert_eq!(rt.state.session.terms.editor.has_focus, None);
    rt.paste("echo away");
    rt.frame(0.08);
    assert_eq!(rt.state.session.terms.editor.lines["pty-1"].text(), "");
}

/// A browser paste after Enter, while the line is being submitted, reaches neither the editor
/// nor the command, as the editor's own keys are dropped then.
#[test]
fn a_browser_paste_while_the_line_is_submitting_is_dropped() {
    let mut rt = at_prompt();
    rt.paste("ls");
    rt.frame(0.06);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(0.08);
    assert_eq!(rt.state.session.terms.editor.sessions.read("pty-1").phase, model::terminal::session::Phase::Submitting);
    rt.paste("echo late");
    rt.frame(0.1);
    assert!(!writes(&rt).iter().any(|w| w.contains("echo late")), "{:?}", writes(&rt));
    assert!(!rt.state.session.terms.editor.sessions.draft("pty-1").contains("echo late"));
}
