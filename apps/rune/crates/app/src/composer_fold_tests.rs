use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;
use crate::composer::Host;
use crate::composer_fold::{Focus, FoldFacts, next_open};

const KEY: &str = "composer-chat-chat-1";

fn facts() -> FoldFacts {
    FoldFacts { has_content: false, menu_open: false, window_focused: true, quiet: false }
}

#[test]
fn focus_is_read_from_the_composer_key() {
    assert_eq!(Focus::of(Some("composer-chat-a-field"), "composer-chat-a"), Focus::Field);
    assert_eq!(Focus::of(Some("composer-chat-a-send"), "composer-chat-a"), Focus::Control);
    assert_eq!(Focus::of(Some("composer-chat-ab-field"), "composer-chat-a"), Focus::Outside, "another chat's composer");
    assert_eq!(Focus::of(None, "composer-chat-a"), Focus::Outside);
}

#[test]
fn only_the_field_opens_it_and_focus_leaving_folds_it() {
    assert!(next_open(false, Focus::Field, facts()));
    assert!(!next_open(false, Focus::Field, FoldFacts { quiet: true, ..facts() }), "a menu handing focus back");
    assert!(!next_open(false, Focus::Control, facts()), "the controls work from the one-line row");
    assert!(next_open(true, Focus::Control, facts()));
    assert!(!next_open(true, Focus::Outside, facts()));
    assert!(next_open(true, Focus::Outside, FoldFacts { has_content: true, ..facts() }), "a draft keeps it open");
    assert!(next_open(true, Focus::Outside, FoldFacts { menu_open: true, ..facts() }), "focus in its menu");
    assert!(next_open(true, Focus::Outside, FoldFacts { window_focused: false, ..facts() }), "switching apps");
}

/// What the app's poll runs each frame for the fold, then time for the glide to land.
fn tick(rt: &mut Runtime<State>, t: &mut f64) {
    rt.update_if(|s, tx| {
        let focused = tx.focused().map(str::to_owned);
        s.composer_fold_tick(focused.as_deref(), tx)
    });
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

/// Focus leaves for somewhere outside the composer.
fn blur(rt: &mut Runtime<State>, t: &mut f64) {
    rt.update_if(|_, tx| {
        tx.blur();
        true
    });
    *t += 0.1;
    rt.frame(*t);
    tick(rt, t);
}

fn type_text(rt: &mut Runtime<State>, text: &str, t: &mut f64) {
    for c in text.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    tick(rt, t);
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

#[test]
fn a_docked_chat_composer_rests_on_one_line_and_opens_on_focus() {
    let mut rt = chat_with_host();
    rt.update_if(|s, _| {
        crate::tests::with_history(s, "chat-1");
        true
    });
    let mut t = 10.0;
    tick(&mut rt, &mut t);
    assert!(one_line(&rt), "at rest the field sits on the toolbar's line: {:?}", rows(&rt));
    assert!(rt.find(&format!("{KEY}-account-claude")).is_some(), "the account chip stays at rest");

    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    tick(&mut rt, &mut t);
    let (field, send) = rows(&rt);
    assert!(field < send - 10.0, "focus opens it into two rows: field {field}, send {send}");

    // A draft keeps it open when focus leaves.
    type_text(&mut rt, "hi", &mut t);
    blur(&mut rt, &mut t);
    assert!(!one_line(&rt), "a draft keeps it open");
    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    tick(&mut rt, &mut t);

    // Cleared by hand it stays open until focus leaves; then it folds.
    let host = Host::Chat("chat-1".into());
    rt.update_if(|s, _| {
        s.draft_mut(&host).edit.clear();
        true
    });
    tick(&mut rt, &mut t);
    assert!(!one_line(&rt), "cleared by hand, still open");
    blur(&mut rt, &mut t);
    assert!(one_line(&rt), "empty with focus outside, it folds");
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
    tick(&mut rt, &mut t);
    tick(&mut rt, &mut t);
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
fn a_send_folds_it_and_a_menu_handing_focus_back_keeps_it_folded() {
    let mut rt = chat_with_host();
    // A chat with history docks its composer; an empty chat's start composer never folds.
    rt.update_if(|s, _| {
        crate::tests::with_history(s, "chat-1");
        true
    });
    let mut t = 10.0;
    tick(&mut rt, &mut t);
    let host = Host::Chat("chat-1".into());
    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    tick(&mut rt, &mut t);
    type_text(&mut rt, "go", &mut t);
    rt.update_if(|s, _| {
        s.composer_send(&host);
        true
    });
    tick(&mut rt, &mut t);
    assert!(one_line(&rt), "a send folds it");
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some(&*format!("{KEY}-field")), "focus stays in the field");

    // A menu closing hands focus back without opening it.
    blur(&mut rt, &mut t);
    rt.update_if(|s, tx| {
        s.refocus_field_quietly(&host, tx);
        true
    });
    tick(&mut rt, &mut t);
    tick(&mut rt, &mut t);
    assert!(one_line(&rt), "a quiet refocus keeps one line");
}

