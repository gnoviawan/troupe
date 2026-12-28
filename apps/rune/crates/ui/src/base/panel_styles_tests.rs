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

mod hit {
    use rune::{Cx, El, Env, Runtime, col};

    use crate::base::panel_styles::{Segmented, panel_icon_button_press, quiet_icon_button_press_reach};
    use crate::pointer::sync_coarse;

    #[derive(Default)]
    pub struct S {
        coarse: bool,
        picked: Option<usize>,
        icon: usize,
    }

    const ITEMS: &[&str] = &["one", "two", "three"];

    fn view(s: &S, _: &mut Cx<S>) -> El {
        sync_coarse(s.coarse);
        let t = theme::tokens("termul", true);
        col()
            .padding(60.0)
            .gap(60.0)
            .child(Segmented::new("Pick", ITEMS, 0).build(t, "seg", false, |s: &mut S, i| s.picked = Some(i)))
            .child(panel_icon_button_press(t, &theme::icons::GLOBE, "Close", |s: &mut S, _: &mut rune::Tx| s.icon += 1).key("x"))
            .child(quiet_icon_button_press_reach(t, &theme::icons::GLOBE, "Wide", 28.0, 14.0, 4.0, |s: &mut S, _: &mut rune::Tx| s.icon += 10).key("wide"))
    }

    fn runtime(coarse: bool) -> Runtime<S> {
        let mut rt = Runtime::new(S { coarse, ..S::default() }, view, (400.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).rect
    }

    fn press(rt: &mut Runtime<S>, x: f32, y: f32) -> S {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let mut out = S::default();
        rt.update(|s, _| out = S { coarse: s.coarse, picked: s.picked, icon: s.icon });
        out
    }

    /// A press `dy` points below segment 1's bottom edge, at its centre: whether it picks it.
    fn segment_reach(coarse: bool, dy: f32) -> bool {
        let mut rt = runtime(coarse);
        let r = rect(&rt, &Segmented::segment_key("seg", 1));
        assert_eq!(r[3], 28.0, "the segment draws 28 px tall: {r:?}");
        let picked = press(&mut rt, r[0] + r[2] / 2.0, r[1] + r[3] + dy).picked;
        sync_coarse(false);
        picked == Some(1)
    }

    /// A finger reaches the whole track's height, and no further: the strips stay inside the
    /// track, so they never take a press meant for what sits under it.
    #[test]
    fn a_segment_reaches_the_tracks_height_on_a_coarse_pointer() {
        assert!(!segment_reach(false, 2.0), "a mouse 2 pt below the segment misses it");
        assert!(segment_reach(true, 2.0), "a finger 2 pt below reaches it (inside the track's inset)");
        assert!(!segment_reach(true, 4.0), "but not past the track's edge, 3 pt below");
    }

    #[test]
    fn segments_hit_boxes_do_not_overlap_on_a_coarse_pointer() {
        let mut rt = runtime(true);
        let (a, b) = (rect(&rt, &Segmented::segment_key("seg", 0)), rect(&rt, &Segmented::segment_key("seg", 1)));
        assert!(a[0] + a[2] <= b[0], "{a:?} {b:?}");
        // Just inside segment 1's leading edge, below it: segment 1, not 0.
        let picked = press(&mut rt, b[0] + 1.0, b[1] + b[3] + 2.0).picked;
        sync_coarse(false);
        assert_eq!(picked, Some(1));
    }

    /// A press `(dx, dy)` points past the 28 px icon button's right and bottom edges (0 for
    /// an axis keeps the press inside the button along it): whether it reaches it.
    fn icon_reach(coarse: bool, dx: f32, dy: f32) -> bool {
        let mut rt = runtime(coarse);
        let r = rect(&rt, "x");
        assert_eq!((r[2], r[3]), (28.0, 28.0), "the button draws 28 px: {r:?}");
        let x = if dx > 0.0 { r[0] + r[2] + dx } else { r[0] + r[2] / 2.0 };
        let y = if dy > 0.0 { r[1] + r[3] + dy } else { r[1] + r[3] / 2.0 };
        let n = press(&mut rt, x, y).icon;
        sync_coarse(false);
        n == 1
    }

    #[test]
    fn a_panel_icon_button_reaches_36_points_of_height_and_44_on_a_coarse_pointer() {
        assert!(icon_reach(false, 0.0, 3.0), "36 pt hit height on a mouse");
        assert!(!icon_reach(false, 0.0, 6.0));
        assert!(icon_reach(true, 0.0, 6.0), "44 pt hit height on a finger");
        assert!(!icon_reach(true, 0.0, 10.0));
    }

    /// Header buttons sit 2 px apart: a reach sideways would take the neighbour's presses.
    #[test]
    fn a_panel_icon_button_does_not_reach_sideways() {
        assert!(!icon_reach(false, 1.0, 0.0), "a mouse 1 pt right of the button misses it");
        assert!(!icon_reach(true, 1.0, 0.0), "and so does a finger");
    }


    /// A button with room either side opts into a sideways reach.
    #[test]
    fn a_quiet_icon_button_reaches_sideways_only_when_asked() {
        let mut rt = runtime(false);
        let r = rect(&rt, "wide");
        assert_eq!(press(&mut rt, r[0] + r[2] + 3.0, r[1] + r[3] / 2.0).icon, 10, "3 pt right is inside a 4 pt reach");
        let mut rt = runtime(false);
        assert_eq!(press(&mut rt, r[0] + r[2] + 6.0, r[1] + r[3] / 2.0).icon, 0, "6 pt right is outside it");
    }
}

/// At rest a field has the edge of every other field, and the pointer does not change it.
#[test]
fn a_panel_field_rests_on_the_field_border() {
    fn view(s: &TextEdit, _: &mut rune::Cx<TextEdit>) -> rune::El {
        let t = theme::tokens("termul", true);
        rune::col().padding(20.0).child(panel_field(t, s, "Host", false).key("f").w(200.0))
    }
    let t = theme::tokens("termul", true);
    let mut rt = Runtime::new(TextEdit::new(""), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let edge = |rt: &Runtime<TextEdit>| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("f")).expect("the field").border_color
    };
    assert_eq!(edge(&rt), Some(t.colors.field_border));
    rt.pointer_move(40.0, 30.0);
    rt.frame(0.5);
    assert_eq!(edge(&rt), Some(t.colors.field_border));
}

/// A field built disabled has the disabled look from the start.
#[test]
fn a_panel_field_built_disabled_has_the_disabled_look() {
    struct S {
        edit: TextEdit,
    }
    fn view(s: &S, _: &mut rune::Cx<S>) -> rune::El {
        let t = theme::tokens("termul", true);
        rune::col().padding(20.0).child(super::panel_field_state(t, &s.edit, "Host", false, true).key("f").w(200.0))
    }
    let t = theme::tokens("termul", true);
    let mut rt = Runtime::new(S { edit: TextEdit::new("") }, view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let by_key = |rt: &Runtime<S>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).expect("the field");
    let rest = by_key(&rt, "f");
    assert!(rest.disabled, "the field is disabled");
    assert_eq!(rest.opacity, 0.6, "under 60 % opacity");
    assert_eq!(rest.border_color, Some(t.colors.border), "the full `border` edge");
    rt.pointer_move(rest.rect[0] + 20.0, rest.rect[1] + 10.0);
    rt.frame(0.5);
    assert_eq!(by_key(&rt, "f").border_color, rest.border_color, "the edge holds under the pointer");
}

/// `Segmented::options`: a setting's values, all the same width, one of them refused.
mod options {
    use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};

    use crate::base::panel_styles::Segmented;

    #[derive(Default)]
    struct S {
        picked: Option<usize>,
    }

    const LEVELS: &[&str] = &["Low", "Medium", "High", "Max"];

    fn view(_: &S, _: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        col().child(col().w(276.0).child(
            Segmented::new("Effort", LEVELS, 2)
                .options(&[true, true, true, false])
                .build(t, "effort", false, |s: &mut S, i| s.picked = Some(i)),
        ))
    }

    fn runtime() -> Runtime<S> {
        let mut rt = Runtime::new(S::default(), view, (400.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn at(rt: &Runtime<S>, i: usize) -> rune::ElementInfo {
        let key = Segmented::segment_key("effort", i);
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("the segment")
    }

    fn focused(rt: &Runtime<S>) -> Option<usize> {
        (0..LEVELS.len()).find(|i| at(rt, *i).focused)
    }

    #[test]
    fn the_segments_are_radios_that_share_the_width_evenly() {
        let rt = runtime();
        let track = rt.elements().into_iter().find(|e| e.role == "radiogroup").expect("the group");
        assert_eq!((track.label.as_deref(), track.rect[2]), (Some("Effort"), 276.0));
        let widths: Vec<f32> = (0..4).map(|i| at(&rt, i).rect[2]).collect();
        assert!(widths.iter().all(|w| (w - widths[0]).abs() < 0.5), "{widths:?}");
        assert_eq!(at(&rt, 2).role, "radio");
        let filled: Vec<bool> = (0..4).map(|i| at(&rt, i).fill.a > 0.0).collect();
        assert_eq!(filled, [false, false, true, false], "the picked one is raised");
    }

    #[test]
    fn a_touch_track_is_as_tall_as_a_finger_needs() {
        fn view(_: &S, _: &mut Cx<S>) -> El {
            let track = Segmented::new("Effort", LEVELS, 2).options(&[true; 4]).touch(crate::type_::TEXT_TOUCH_MEDIUM);
            col().child(col().w(340.0).child(track.build(theme::tokens("termul", true), "effort", false, |_: &mut S, _| {})))
        }
        let mut rt = Runtime::new(S::default(), view, (400.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert_eq!(rt.elements().into_iter().find(|e| e.role == "radiogroup").expect("the group").rect[3], 44.0);
    }

    #[test]
    fn a_refused_segment_neither_picks_nor_takes_focus() {
        let mut rt = runtime();
        assert!(at(&rt, 3).disabled);
        let r = at(&rt, 3).rect;
        for i in [3, 1] {
            let r = if i == 3 { r } else { at(&rt, i).rect };
            rt.pointer_down(r[0] + r[2] / 2.0, r[1] + 5.0);
            rt.pointer_up(r[0] + r[2] / 2.0, r[1] + 5.0);
            rt.frame(0.016);
            assert_eq!(rt.state.picked, (i == 1).then_some(1));
        }
    }

    #[test]
    fn the_arrows_move_focus_between_the_segments_that_can_be_picked() {
        let mut rt = runtime();
        let press = |rt: &mut Runtime<S>, key| {
            rt.key(KeyEvent { key, mods: Mods::default() });
            rt.frame(0.016);
            focused(rt)
        };
        rt.update(|_, tx| tx.focus(Segmented::segment_key("effort", 1), true));
        rt.frame(0.016);
        assert_eq!(press(&mut rt, Key::Right), Some(2));
        assert_eq!(press(&mut rt, Key::Right), Some(2), "the refused last one is skipped");
        assert_eq!(press(&mut rt, Key::Home), Some(0));
        assert_eq!(press(&mut rt, Key::Left), Some(0));
        assert_eq!(rt.state.picked, None, "moving picks nothing");
    }
}
