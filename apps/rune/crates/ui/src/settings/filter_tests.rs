//! `SettingsFilter`'s field centres its line in its 32 px (44 px on touch) well, as an `<input>`
//! does, where a Rune field draws it at the top of its box.

use rune::{Cx, El, Env, Runtime, TextEdit, col};

struct S {
    edit: TextEdit,
    coarse: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    col().w(300.0).child(super::filter(t, "flt", &s.edit, "Filter", "Filter", s.coarse, |e| e.on_edit(|s: &mut S| &mut s.edit), |e| e))
}

#[test]
fn the_settings_filter_centres_its_line() {
    for (coarse, gap) in [(false, 8.0), (true, 10.0)] {
        let mut rt = Runtime::new(S { edit: TextEdit::new("abc"), coarse }, view, (300.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let key = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("input")).expect("the field");
        rt.update(|_, tx| tx.focus(key.clone(), true));
        rt.frame(0.0);
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("the field");
        let (f, c) = (e.rect, e.caret.expect("the focused field's caret"));
        let gaps = (c[1] - f[1], f[1] + f[3] - (c[1] + c[3]));
        assert_eq!(gaps, (gap, gap), "centred (coarse {coarse}): {f:?} {c:?}");
    }
}
