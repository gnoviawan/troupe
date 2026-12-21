//! `Kbd`: no keys draw nothing; the chip pads by its edge, which a Rune border doesn't.

use rune::{Cx, El, Env, Runtime, row};

use super::{Kbd, KbdSize, KbdSurface, padding};

fn view(s: &(&'static str, KbdSize), _: &mut Cx<(&'static str, KbdSize)>) -> El {
    let t = theme::tokens("termul", true);
    row().gap(8.0).child(Kbd::new(s.0).size(s.1).mac(false).build(t).key("kbd")).child(rune::el().w(10.0).h(10.0).key("after"))
}

fn rect_of(keys: &'static str, size: KbdSize) -> [f32; 4] {
    let mut rt = Runtime::new((keys, size), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let find = |k: &str| els.iter().find(|e| e.key.as_deref() == Some(k)).map(|e| e.rect);
    if keys.trim().is_empty() {
        assert_eq!(find("after").expect("the next sibling")[0], 0.0, "an empty chip takes no room or gap");
    }
    find("kbd").expect("the chip")
}

#[test]
fn no_keys_draw_nothing() {
    let r = rect_of("  ", KbdSize::Sm);
    assert_eq!((r[2], r[3]), (0.0, 0.0));
}

#[test]
fn the_chip_pads_by_its_edge_and_the_keycap_does_not() {
    assert_eq!(padding(KbdSize::Sm, KbdSurface::Chip), [1.0, 6.0, 2.0, 6.0]);
    assert_eq!(padding(KbdSize::Md, KbdSurface::Chip), [1.0, 7.0, 2.0, 7.0]);
    assert_eq!(padding(KbdSize::Sm, KbdSurface::Keycap), [0.0, 5.0, 0.0, 5.0]);
    assert_eq!(padding(KbdSize::Md, KbdSurface::Keycap), [0.0, 6.0, 0.0, 6.0]);
    let r = rect_of("Esc", KbdSize::Sm);
    assert_eq!(r[3], 18.0, "the chip keeps its 18 px height");
    assert!(r[2] > 12.0 + 18.0, "Esc and 12 px of sides: {}", r[2]);
}
