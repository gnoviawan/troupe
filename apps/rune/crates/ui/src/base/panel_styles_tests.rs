use rune::{Env, Runtime, TextEdit};

use super::{panel_field, panel_field_h};

/// The field keyed `f` at `height` (its own height when `None`) on a `coarse` pointer, focused,
/// as laid out: `(field rect, caret rect)`.
fn laid_out(height: Option<f32>, coarse: bool) -> ([f32; 4], [f32; 4]) {
    laid_out_with(height, coarse, false)
}

/// [`laid_out`], built with `panel_field_h` at `height` when `sized`.
fn laid_out_with(height: Option<f32>, coarse: bool, sized: bool) -> ([f32; 4], [f32; 4]) {
    struct S {
        edit: TextEdit,
        height: Option<f32>,
        coarse: bool,
        sized: bool,
    }
    fn view(s: &S, _: &mut rune::Cx<S>) -> rune::El {
        let t = theme::tokens("termul", true);
        let label = "e.g. feature/new-login";
        let f = match (s.height, s.sized) {
            (Some(h), true) => panel_field_h(t, &s.edit, label, s.coarse, h),
            (Some(h), false) => panel_field(t, &s.edit, label, s.coarse).h(h),
            (None, _) => panel_field(t, &s.edit, label, s.coarse),
        };
        let f = f.key("f").w(300.0).on_edit(|s: &mut S| &mut s.edit);
        rune::col().padding(20.0).child(f)
    }
    let s = S { edit: TextEdit::new("abc"), height, coarse, sized };
    let mut rt = Runtime::new(s, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| {
        tx.focus("f".to_owned(), true);
    });
    rt.frame(0.0);
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("f")).expect("the field");
    (e.rect, e.caret.expect("the focused field's caret"))
}

/// Space above and below the caret line inside the field.
fn gaps(field: [f32; 4], caret: [f32; 4]) -> (f32, f32) {
    (caret[1] - field[1], field[1] + field[3] - (caret[1] + caret[3]))
}

/// A web `<input>` centres its line in the box; a Rune text field draws it at the top. The
/// panel field pads it so the line sits in the middle of the 32 px field (`h-8`) callers use,
/// and of the 44 px touch field, instead of 0 px under the top edge and 16 px over the bottom.
#[test]
fn the_panel_field_centres_its_line() {
    for height in [None, Some(32.0)] {
        let (field, caret) = laid_out(height, false);
        assert_eq!(field[3], 32.0, "32 px tall: {field:?}");
        assert_eq!(gaps(field, caret), (8.0, 8.0), "centred at {height:?}: {field:?} {caret:?}");
    }
    for height in [None, Some(44.0)] {
        let (field, caret) = laid_out(height, true);
        assert_eq!(field[3], 44.0, "44 px tall on touch: {field:?}");
        assert_eq!(gaps(field, caret), (10.0, 10.0), "centred on touch at {height:?}: {field:?} {caret:?}");
    }
}

/// A field of another height (the 28 px Git filters, the 36 px shortcut filter) centres its line
/// at that height through `panel_field_h`; `panel_field(..).h(28.0)` sits it 2 px low.
#[test]
fn a_panel_field_of_its_own_height_centres_its_line() {
    let (field, caret) = laid_out(Some(28.0), false);
    assert_eq!(gaps(field, caret), (8.0, 4.0), "the 32 px padding in a 28 px box: {field:?} {caret:?}");
    for (h, gap) in [(28.0, 6.0), (36.0, 10.0), (32.0, 8.0)] {
        let (field, caret) = laid_out_with(Some(h), false, true);
        assert_eq!(field[3], h, "{h} px tall: {field:?}");
        assert_eq!(gaps(field, caret), (gap, gap), "centred at {h} px: {field:?} {caret:?}");
    }
    let (field, caret) = laid_out_with(Some(44.0), true, true);
    assert_eq!(gaps(field, caret), (10.0, 10.0), "centred on touch: {field:?} {caret:?}");
}
