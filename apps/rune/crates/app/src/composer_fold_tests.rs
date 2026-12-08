use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;
use crate::composer::Host;
use crate::composer_fold::{Focus, FoldFacts, next_open};

const KEY: &str = "composer-chat-chat-1";

fn facts() -> FoldFacts {
    FoldFacts {
        has_content: false,
        menu_open: false,
        window_focused: true,
        quiet: false,
    }
}

#[test]
fn focus_is_read_from_the_composer_key() {
    assert_eq!(
        Focus::of(Some("composer-chat-a-field"), "composer-chat-a"),
        Focus::Field
    );
    assert_eq!(
        Focus::of(Some("composer-chat-a-send"), "composer-chat-a"),
        Focus::Control
    );
    assert_eq!(
        Focus::of(Some("composer-chat-ab-field"), "composer-chat-a"),
        Focus::Outside,
        "another chat's composer"
    );
    assert_eq!(Focus::of(None, "composer-chat-a"), Focus::Outside);
}

#[test]
fn only_the_field_opens_it_and_focus_leaving_folds_it() {
    assert!(next_open(false, Focus::Field, facts()));
    assert!(
        !next_open(
            false,
            Focus::Field,
            FoldFacts {
                quiet: true,
                ..facts()
            }
        ),
        "a menu handing focus back"
    );
    assert!(
        !next_open(false, Focus::Control, facts()),
        "the controls work from the one-line row"
    );
    assert!(next_open(true, Focus::Control, facts()));
    assert!(!next_open(true, Focus::Outside, facts()));
    assert!(
        next_open(
            true,
            Focus::Outside,
            FoldFacts {
                has_content: true,
                ..facts()
            }
        ),
        "a draft keeps it open"
    );
    assert!(
        next_open(
            true,
            Focus::Outside,
            FoldFacts {
                menu_open: true,
                ..facts()
            }
        ),
        "focus in its menu"
    );
    assert!(
        next_open(
            true,
            Focus::Outside,
            FoldFacts {
                window_focused: false,
                ..facts()
            }
        ),
        "switching apps"
    );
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
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    tick(rt, t);
}

#[test]
fn a_docked_chat_composer_rests_on_one_line_and_opens_on_focus() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    rt.update_if(|s, _| {
        crate::tests::with_history(s, "chat-1");
        true
    });
    let mut t = 10.0;
    tick(&mut rt, &mut t);
    assert!(
        one_line(&rt),
        "at rest the field sits on the toolbar's line: {:?}",
        rows(&rt)
    );
    assert!(
        rt.find(&format!("{KEY}-account-claude")).is_some(),
        "the account chip stays at rest"
    );

    crate::tests::tap(&mut rt, &format!("{KEY}-field"));
    tick(&mut rt, &mut t);
    let (field, send) = rows(&rt);
    assert!(
        field < send - 10.0,
        "focus opens it into two rows: field {field}, send {send}"
    );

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
fn a_send_folds_it_and_a_menu_handing_focus_back_keeps_it_folded() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    let mut t = 10.0;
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
    assert_eq!(
        focused.as_deref(),
        Some(&*format!("{KEY}-field")),
        "focus stays in the field"
    );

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
