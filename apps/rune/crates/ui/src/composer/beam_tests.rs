use super::beam::strength;

#[test]
fn the_beam_is_dark_outside_the_web_ring_mask() {
    for f in [0.0, 0.1, 0.29, 0.96, 0.999] {
        assert_eq!(strength(f), 0.0, "at {f}");
    }
}

#[test]
fn the_head_is_the_brightest_point_of_the_lap() {
    let head = strength(0.66);
    assert!((head - 1.0).abs() < 1e-6, "head {head}");
    for i in 0..=100 {
        let f = i as f32 / 100.0;
        assert!(strength(f) <= head + 1e-6, "at {f}");
    }
    // The tail ahead of the sweep still glows faintly.
    assert!(strength(0.53) > 0.25 && strength(0.53) < 0.35);
}

fn tray(_: &(), _: &mut rune::Cx<()>) -> rune::El {
    let t = theme::tokens("termul", true);
    // The window stretches its root, so the tray sits inside one.
    rune::col().child(
        rune::col()
            .key("tray")
            .w(600.0)
            .h(180.0)
            .px(6.0)
            .pt(6.0)
            .child(super::beam::beam(t, "c", 20.0, t.colors.card))
            .child(rune::el().key("card").w_full().h(120.0)),
    )
}

#[test]
fn the_beam_spans_the_surface_and_turns_about_its_centre() {
    let mut rt = rune::Runtime::new((), tray, (800.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let rect = |key: &str| {
        rt.presented(key)
            .unwrap_or_else(|| panic!("{key} not drawn"))
            .0
    };
    assert_eq!(
        rect("c-beam"),
        [0.0, 0.0, 600.0, 180.0],
        "the layer covers the tray, padding and all"
    );
    assert_eq!(
        rect("c-beam-cover"),
        [1.0, 1.0, 598.0, 178.0],
        "the cover leaves the rim"
    );
    let [x, y, w, h] = rect("c-beam-sweep");
    assert_eq!((w, h), (1600.0, 1600.0));
    assert_eq!(
        (x + w / 2.0, y + h / 2.0),
        (300.0, 90.0),
        "the sweep's pivot is the tray's centre"
    );
    // In flow, the card still starts inside the tray's padding: the beam takes no room.
    assert_eq!(rect("card")[..2], [6.0, 6.0]);
}

/// What the web client's CPU canvas would say of the tray's frame: `Some` means it refuses the
/// frame and the last one stays up (#2523).
fn cpu_refusal() -> Option<rune::render::cpu_boot::NeedsGpu> {
    let mut rt = rune::Runtime::new((), tray, (800.0, 400.0), rune::Env::new(true, 1.0));
    // An app blends in sRGB unless it opts out (`App::srgb_blend`); Troupe doesn't.
    rt.set_srgb_blend(true);
    // Mid-lap: the sweep is turned.
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (800, 400), rt.clear_color())
        .srgb_blend(rt.srgb_blend())
        .fade_stops(rt.fade_stops())
        .needs_gpu()
}

#[test]
fn the_cpu_canvas_draws_the_beam() {
    assert_eq!(cpu_refusal(), None, "a running turn's composer must not stall the web's CPU canvas");
}

/// The side, in device pixels, of the picture the sweep is drawn from.
fn raster_side(scale: f32) -> f32 {
    let mut rt = rune::Runtime::new((), tray, (800.0, 400.0), rune::Env::new(true, scale));
    rt.frame(0.0);
    rt.frame(0.05);
    // The sweep is the only thing drawn wider than the window.
    let sweep = rt.instances.iter().find(|i| i.rect[2] >= 1600.0 * scale).expect("the sweep is drawn");
    // A turning icon's quad carries one texel of border on each side.
    sweep.uv[2] - 2.0
}

#[test]
fn the_sweep_is_rasterized_small() {
    // Each wedge costs the whole picture on the CPU, so a full-size one (1600 px) stalls the page
    // for seconds on the frame a running chat opens.
    assert_eq!(raster_side(1.0), 200.0);
    assert_eq!(raster_side(2.0), 400.0);
}
