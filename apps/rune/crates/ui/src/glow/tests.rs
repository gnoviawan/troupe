use super::atlas::build;
use super::{CELL_H, CELL_W, FRAME, GLYPH_ALPHA, GLYPHS, MAX_DPR, MIPS, SLOTS, Show, pixel_size};

#[test]
fn glyph_alpha_matches_the_react_glow() {
    assert!((GLYPH_ALPHA - 0.07).abs() < f32::EPSILON);
}

#[test]
fn a_slot_stays_on_one_mark_and_a_second_slot_gets_the_next() {
    let a = super::retain("glow-test-a", [0.1, 0.2, 0.3], Show::Moving);
    let again = super::retain("glow-test-a", [0.4, 0.5, 0.6], Show::Still);
    let b = super::retain("glow-test-b", [1.0, 1.0, 1.0], Show::Moving);
    assert_eq!(a, again);
    assert_ne!(a, b);
    SLOTS.with(|slots| {
        let slot = slots.borrow();
        let a = slot.get("glow-test-a").expect("slot a");
        assert_eq!(a.ink, [0.4, 0.5, 0.6]);
        assert_eq!(a.show, Show::Still);
        assert_eq!(a.built, FRAME.with(|c| c.get()));
    });
}

#[test]
fn pixel_size_caps_the_device_ratio_and_the_pixel_budget() {
    let (size, scene, ratio) = pixel_size(100.0, 50.0, 3.0, 8192).expect("a real slot");
    assert_eq!(size, [200, 100], "the ratio stops at {MAX_DPR}");
    assert!((ratio - MAX_DPR).abs() < 0.01);
    assert_eq!(scene, [50, 25]);
    let (big, _, _) = pixel_size(4000.0, 4000.0, 2.0, 8192).expect("a large slot");
    let pixels = u64::from(big[0]) * u64::from(big[1]);
    assert!(pixels <= 2_400_000, "{big:?} is {pixels} pixels");
    assert!(pixel_size(0.0, 10.0, 1.0, 8192).is_none());
}

#[test]
fn the_atlas_has_ten_cells_and_five_mips() {
    let atlas = build().expect("Paper Mono");
    assert_eq!(atlas.levels.len(), MIPS);
    assert_eq!(
        atlas.levels[0].width,
        CELL_W * GLYPHS.chars().count() as u32
    );
    assert_eq!(atlas.levels[0].height, CELL_H);
    assert_eq!(atlas.levels[1].width, atlas.levels[0].width / 2);
    assert_eq!(
        atlas.levels[4].width,
        CELL_W * GLYPHS.chars().count() as u32 / 16
    );
    let coverage = |index: usize| {
        let x0 = index as u32 * CELL_W;
        let mut sum = 0u64;
        for y in 0..CELL_H {
            for x in x0..x0 + CELL_W {
                sum +=
                    u64::from(atlas.levels[0].rgba[((y * atlas.levels[0].width + x) * 4) as usize]);
            }
        }
        sum
    };
    assert!(coverage(0) < coverage(9), "a space is emptier than @");
    assert!(coverage(9) > 1000, "@ has ink");
}
