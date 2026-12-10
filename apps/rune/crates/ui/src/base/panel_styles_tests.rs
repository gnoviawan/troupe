use rune::{Env, Runtime, TextEdit};

use super::{focus_band, panel_field, panel_field_h};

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

/// A web `<input>` centres its line in the box; a Rune text field draws it at the top unless it
/// is aligned with `align_y(Align::Center)`. The panel field is, so the line sits in the middle
/// of the 32 px field (`h-8`) callers use, and of the 44 px touch field, instead of 0 px under the top edge and 16 px over the bottom.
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
/// at that height, through `panel_field_h` or `panel_field(..).h(28.0)` alike.
#[test]
fn a_panel_field_of_its_own_height_centres_its_line() {
    let (field, caret) = laid_out(Some(28.0), false);
    assert_eq!(gaps(field, caret), (6.0, 6.0), "centred in a 28 px box: {field:?} {caret:?}");
    for (h, gap) in [(28.0, 6.0), (36.0, 10.0), (32.0, 8.0)] {
        let (field, caret) = laid_out_with(Some(h), false, true);
        assert_eq!(field[3], h, "{h} px tall: {field:?}");
        assert_eq!(gaps(field, caret), (gap, gap), "centred at {h} px: {field:?} {caret:?}");
    }
    let (field, caret) = laid_out_with(Some(44.0), true, true);
    assert_eq!(gaps(field, caret), (10.0, 10.0), "centred on touch: {field:?} {caret:?}");
}

mod band {
    use rune::{Cx, El, Env, Runtime, TextEdit, col, text_input};

    use super::focus_band;

    pub struct S {
        edit: TextEdit,
    }

    const W: u32 = 300;
    const H: u32 = 120;

    fn view(s: &S, _: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let field = text_input(&s.edit, crate::type_::sans(14.0, 400.0, 20.0)).key("q").label("Search").single_line().grow(1.0).no_focus_ring().on_edit(|s: &mut S| &mut s.edit);
        col().w(W as f32).padding(20.0).child(focus_band(t, "band", 49.0, 12.0, vec![field]))
    }

    /// The CPU canvas's RGB at `(x, y)`.
    fn at(rt: &Runtime<S>, x: f32, y: f32) -> [u8; 3] {
        let scene = rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (W, H), rt.clear_color()).srgb_blend(true).fade_stops(rt.fade_stops());
        let mut px = vec![0u8; (W * H * 4) as usize];
        rune::render::cpu_boot::paint(&scene, &mut rune::render::cpu_boot::Target::new(&mut px, W, H), 1).expect("the CPU canvas draws it");
        let i = ((y as u32 * W + x as u32) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    }

    /// `BAND_FOCUS_CLASS`: the band's bottom hairline is `border` at rest and turns `focus-ring`
    /// while its field has focus, from a click as from the keyboard; its other three sides stay
    /// bare (the ring's top, left and right lie past the clip).
    #[test]
    fn the_bands_hairline_turns_focus_ring_while_its_field_has_focus() {
        let mut rt = Runtime::new(S { edit: TextEdit::new("") }, view, (W as f32, H as f32), Env::new(true, 1.0));
        rt.frame(0.0);
        let clip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("band-clip")).expect("the band").rect;
        assert_eq!(clip[3], 49.0, "{clip:?}");
        let (mid, bottom) = (clip[0] + clip[2] / 2.0, clip[1] + clip[3] - 1.0);
        let rest = at(&rt, mid, bottom);
        let (top, left, right) = (at(&rt, mid, clip[1]), at(&rt, clip[0], clip[1] + 20.0), at(&rt, clip[0] + clip[2] - 1.0, clip[1] + 20.0));
        rt.update(|_, tx| tx.focus("q".to_owned(), false));
        rt.frame(0.0);
        let lit = at(&rt, mid, bottom);
        assert_ne!(lit, rest, "the hairline changes colour on focus: {rest:?} -> {lit:?}");
        assert!(lit.iter().map(|&v| v as u32).sum::<u32>() > rest.iter().map(|&v| v as u32).sum::<u32>(), "focus-ring is brighter than border: {rest:?} -> {lit:?}");
        assert_eq!(at(&rt, mid, clip[1]), top, "no ring along the top");
        assert_eq!(at(&rt, clip[0], clip[1] + 20.0), left, "no ring down the left side");
        assert_eq!(at(&rt, clip[0] + clip[2] - 1.0, clip[1] + 20.0), right, "no ring down the right side");
    }
}
