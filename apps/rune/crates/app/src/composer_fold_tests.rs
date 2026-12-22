use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;
use crate::composer::Host;

const KEY: &str = "composer-chat-chat-1";

/// A frame, late enough for anything moving to land.
fn step(rt: &mut Runtime<State>, t: &mut f64) {
    *t += 1.0;
    rt.frame(*t);
}

/// The field's and Send's vertical centres.
fn rows(rt: &Runtime<State>) -> (f32, f32) {
    let field = rt.find(&format!("{KEY}-field")).expect("the field").1;
    let send = rt.find(&format!("{KEY}-send")).expect("Send").1;
    (field, send)
}

fn one_line(rt: &Runtime<State>) -> bool {
    let (field, send) = rows(rt);
    (field - send).abs() < 4.0
}

fn type_text(rt: &mut Runtime<State>, text: &str, t: &mut f64) {
    for c in text.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    step(rt, t);
}

/// `claude_chat` with a quiet host: until a host is set the field is disabled, and a disabled
/// field takes no focus.
fn chat_with_host() -> Runtime<State> {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    rt.update_if(|s, _| {
        if s.session.host.is_none() {
            s.session.host = Some(crate::host::Host::quiet());
        }
        true
    });
    rt
}

/// A chat with history, on a desktop, with its composer drawn.
fn docked(t: &mut f64) -> Runtime<State> {
    let mut rt = chat_with_host();
    rt.update_if(|s, _| {
        crate::tests::with_history(s, "chat-1");
        true
    });
    step(&mut rt, t);
    rt
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut key = None;
    rt.update(|_, tx| key = tx.focused().map(str::to_owned));
    key
}

#[test]
fn content_gives_the_prompt_its_own_row_and_focus_does_not() {
    let mut t = 10.0;
    let mut rt = docked(&mut t);
    assert!(one_line(&rt), "empty, the field sits between Add and Send: {:?}", rows(&rt));
    assert!(rt.find(&format!("{KEY}-account-claude")).is_some(), "the account chip stays");

    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    step(&mut rt, &mut t);
    assert!(one_line(&rt), "focus alone moves nothing");

    type_text(&mut rt, "hi", &mut t);
    let (field, send) = rows(&rt);
    assert!(field < send - 10.0, "a draft gets its own row: field {field}, send {send}");
    assert_eq!(focused(&mut rt).as_deref(), Some(&*format!("{KEY}-field")), "typing goes on in the moved field");
    assert_eq!(rt.state.draft(&Host::Chat("chat-1".into())).map(|d| d.edit.text.clone()).as_deref(), Some("hi"));

    rt.update_if(|s, _| {
        s.draft_mut(&Host::Chat("chat-1".into())).edit.clear();
        true
    });
    step(&mut rt, &mut t);
    assert!(one_line(&rt), "cleared, it is one line again");
}

/// `motion.md`: typing moves nothing over time.
#[test]
fn the_first_letter_lands_the_two_rows_at_once() {
    let mut t = 10.0;
    let mut rt = docked(&mut t);
    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    step(&mut rt, &mut t);
    rt.key(KeyEvent { key: Key::Text("h".into()), mods: Mods::default() });
    rt.frame(t + 0.016);
    let first = rows(&rt);
    step(&mut rt, &mut t);
    assert_eq!(first, rows(&rt), "the next frame already shows where they stay");
}

#[test]
fn a_narrow_pane_gives_the_prompt_its_own_row_and_keeps_send_in_the_card() {
    let mut rt = chat_with_host();
    rt.update_if(|s, _| {
        crate::tests::with_history(s, "chat-1");
        // The chat keeps the leading 30 % of the workspace: a ~285-point pane under React's
        // 400-point narrow breakpoint, inside a desktop-sized window.
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::SplitPane(
            pane,
            model::workspace::Direction::Horizontal,
            model::workspace::Tab::Editor { id: "editor-split".into(), file_path: "/w/alpha/a.md".into() },
            None,
            Some(model::workspace::SplitOptions { sizes: Some(vec![30.0, 70.0]), focus: Some(false) }),
        ));
        true
    });
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.invalidate();
    let mut t = 20.0;
    step(&mut rt, &mut t);
    step(&mut rt, &mut t);
    let (field, _) = rt.presented(&format!("{KEY}-field")).expect("the prompt");
    let (fw, fh) = (field[2], field[3]);
    assert!(fw > 190.0, "the prompt spans the narrow card, not a chip row: width {fw}");
    assert!(fh < 34.0, "the placeholder stays one line instead of wrapping: height {fh}");
    let (send, _) = rt.presented(&format!("{KEY}-send")).expect("Send");
    let (tray, _) = rt.presented(&format!("{KEY}-tray")).expect("the tray");
    assert!(
        send[0] + send[2] <= tray[0] + tray[2] + 0.5,
        "Send stays inside the card: Send right {} vs tray right {}",
        send[0] + send[2],
        tray[0] + tray[2]
    );
    assert!(field[1] + 10.0 < send[1], "the prompt sits above the toolbar, not on its row");
}

#[test]
fn a_send_folds_it_and_focus_stays() {
    let mut t = 10.0;
    let mut rt = docked(&mut t);
    let host = Host::Chat("chat-1".into());
    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    step(&mut rt, &mut t);
    type_text(&mut rt, "go", &mut t);
    assert!(!one_line(&rt));
    rt.update_if(|s, _| {
        s.composer_send(&host);
        true
    });
    step(&mut rt, &mut t);
    assert!(one_line(&rt), "a send folds it");
    assert_eq!(focused(&mut rt).as_deref(), Some(&*format!("{KEY}-field")), "focus stays in the field");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("esc to stop")), "the turn runs");
}
