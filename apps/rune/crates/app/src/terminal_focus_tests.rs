//! A new terminal takes the keyboard (React `ConnectedTerminal` `autoFocus`: the terminal
//! focuses on mount when its pane is active and shown), so typing right after New terminal
//! reaches its shell without a click (#2622).

use client::terminal::{Command, Output};
use serde_json::json;
use troupe_protocol::terminal::WebTerminalRequestType;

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
fn typing_right_after_new_terminal_reaches_its_shell() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        // New terminal: the spawn goes out, and its reply opens the tab. The test has no
        // terminal link, so the cells the link would open are put in place here.
        let call = s.spawn_terminal(None).expect("a project is shown");
        let cells = std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(80, 24)));
        s.session.terms.views.insert("pty-1".into(), crate::terminal::TermView::new(cells));
        s.terminal_output(Output::Reply {
            call,
            result: Ok(json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 80, "rows": 24, "claim": "c" })),
        });
        true
    });
    // The app's poll runs between frames.
    for i in 1..=4 {
        rt.update_if(|s, tx| {
            s.refocus_after_close(tx);
            true
        });
        rt.frame(0.05 * f64::from(i));
    }
    rt.key(rune::KeyEvent { key: rune::Key::Text("l".into()), mods: rune::Mods::default() });
    rt.frame(0.3);
    assert_eq!(rt.state.session.terms.focused.as_deref(), Some("pty-1"), "the new terminal is the focused one");
    assert_eq!(writes(&rt), ["l"], "the key reached the new shell without a click");
}
