//! `Accordion`: the open item's chevron turns its glyph (`icon_rotation`) over time, and no
//! element turns a layer, which the web client's CPU canvas cannot draw.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};

use super::accordion::{Accordion, AccordionItem, roving_target};

#[derive(Default)]
struct S {
    open: Option<usize>,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let items = (0..2).map(|i| AccordionItem::new(format!("Item {i}"), "Body").open(s.open == Some(i))).collect();
    col().w(400.0).child(Accordion::new(items).build(t, "acc", |s: &mut S, i| s.open = if s.open == Some(i) { None } else { Some(i) }))
}

fn chevron(rt: &Runtime<S>, i: usize) -> rune::Pose {
    rt.presented_pose(&format!("acc/{i}/chevron")).expect("the chevron is drawn")
}

fn no_turned_layer(rt: &Runtime<S>) {
    for key in rt.elements().into_iter().filter_map(|e| e.key) {
        if let Some(pose) = rt.presented_pose(&key) {
            assert!(pose.rotation().abs() < 1e-6, "{key} turns a layer by {}", pose.rotation());
        }
    }
}

#[test]
fn opening_an_item_turns_its_chevron_glyph_without_turning_a_layer() {
    let mut rt = Runtime::new(S { open: Some(0) }, view, (400.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(!chevron(&rt, 0).moving(), "an item open at mount rests turned over");
    no_turned_layer(&rt);
    let (x, y) = rt.find("acc/1").expect("the second trigger");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(chevron(&rt, 1).moving() && chevron(&rt, 0).moving(), "both chevrons turn over time");
    no_turned_layer(&rt);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert!(!chevron(&rt, 1).moving() && !chevron(&rt, 0).moving(), "and land");
}

#[test]
fn arrows_rove_between_triggers_wrapping_and_home_end_jump() {
    assert_eq!(roving_target(&Key::Down, 0, 3), Some(1));
    assert_eq!(roving_target(&Key::Down, 2, 3), Some(0), "↓ on the last wraps to the first");
    assert_eq!(roving_target(&Key::Up, 0, 3), Some(2), "↑ on the first wraps to the last");
    assert_eq!(roving_target(&Key::Home, 2, 3), Some(0));
    assert_eq!(roving_target(&Key::End, 0, 3), Some(2));
    assert_eq!(roving_target(&Key::Left, 1, 3), None);

    let mut rt = Runtime::new(S::default(), view, (400.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("acc/0".to_owned(), true));
    rt.frame(0.016);
    let focused = |rt: &Runtime<S>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused(&rt).as_deref(), Some("acc/0"));
    for (k, want) in [(Key::Down, "acc/1"), (Key::Down, "acc/0"), (Key::End, "acc/1"), (Key::Home, "acc/0")] {
        rt.key(KeyEvent { key: k.clone(), mods: Mods::default() });
        rt.frame(0.016);
        assert_eq!(focused(&rt).as_deref(), Some(want), "after {k:?}");
    }
}
