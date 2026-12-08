//! `Accordion`: the open item's chevron turns its glyph (`icon_rotation`) over time, and no
//! element turns a layer, which the web client's CPU canvas cannot draw.

use rune::{Cx, El, Env, Runtime, col};

use super::accordion::{Accordion, AccordionItem};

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
