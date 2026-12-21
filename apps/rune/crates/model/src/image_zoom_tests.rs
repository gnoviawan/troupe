use super::*;

/// A 2000x1000 picture on a 1024x624 stage: the room is 1000x600, so it fits at half size.
fn big() -> ImageZoom {
    let mut z = ImageZoom::default();
    z.set_stage(1024.0, 624.0);
    z.set_natural(2000.0, 1000.0);
    z
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_large_picture_fits_inside_the_padding_and_reads_its_share_of_its_own_pixels() {
    let z = big();
    assert!(close(z.fit_ratio(), 0.5));
    assert_eq!(z.fitted(), [1000.0, 500.0]);
    assert_eq!(z.label(), "50%");
    assert!(!z.is_zoomed() && !z.can_zoom_out() && z.can_zoom_in());
}

#[test]
fn a_small_picture_is_never_upscaled() {
    let mut z = ImageZoom::default();
    z.set_stage(1024.0, 624.0);
    z.set_natural(200.0, 100.0);
    assert!(close(z.fit_ratio(), 1.0));
    assert_eq!(z.fitted(), [200.0, 100.0]);
    assert_eq!(z.label(), "100%");
    assert!(close(z.detail_scale(), 2.0), "100% is fit already, so a double-click doubles it");
}

#[test]
fn nothing_zooms_before_both_sizes_are_known() {
    let mut z = ImageZoom::default();
    z.step(true);
    z.toggle_at([10.0, 10.0]);
    assert!(close(z.scale(), 1.0) && !z.can_zoom_in());
    z.set_natural(2000.0, 1000.0);
    z.step(true);
    assert!(close(z.scale(), 1.0), "the stage has not been laid out yet");
}

#[test]
fn steps_go_by_root_two_between_fit_and_eight_times_the_pixels() {
    let mut z = big();
    z.step(true);
    assert!(close(z.scale(), STEP));
    assert_eq!(z.label(), "71%");
    z.step(false);
    z.step(false);
    assert!(close(z.scale(), 1.0), "never below fit");
    for _ in 0..20 {
        z.step(true);
    }
    assert!(close(z.scale(), 16.0) && z.label() == "800%" && !z.can_zoom_in(), "800% of a half-size fit is 16x");
}

#[test]
fn zooming_about_a_point_keeps_the_picture_point_under_it() {
    let mut z = big();
    let at = [200.0, 100.0];
    z.zoom_at(at, 2.0);
    // The picture point at `at` was 200/1 from the centre; at 2x it sits 400 out, panned back 200.
    assert_eq!(z.pan(), [-200.0, -100.0]);
    // Its picture point is (at - pan) / scale = (200, 100) / ... unchanged under the pointer.
    let point = [(at[0] - z.pan()[0]) / z.scale(), (at[1] - z.pan()[1]) / z.scale()];
    assert_eq!(point, [200.0, 100.0]);
}

#[test]
fn the_view_covers_the_stage_on_an_overflowing_axis_and_centres_a_fitting_one() {
    let mut z = big();
    z.zoom_at([0.0, 0.0], 1.2);
    // 1200x600 drawn: wider than the 1024 stage, shorter than its 624.
    assert!(z.pan_by(1000.0, 1000.0));
    assert!(close(z.pan()[0], 88.0) && z.pan()[1] == 0.0, "x stops with the edge at the stage's, y stays centred");
    assert!(!z.pan_by(50.0, 0.0), "already at the edge");
    z.pan_by(-5000.0, 0.0);
    assert!(close(z.pan()[0], -88.0));
}

#[test]
fn a_double_click_zooms_to_the_pixels_at_the_pointer_and_back_to_fit() {
    let mut z = big();
    z.toggle_at([100.0, 50.0]);
    assert!(close(z.scale(), 2.0) && z.label() == "100%");
    assert_eq!(z.pan(), [-100.0, -50.0]);
    z.toggle_at([0.0, 0.0]);
    assert!(close(z.scale(), 1.0) && z.pan() == [0.0, 0.0]);
}

#[test]
fn a_wider_stage_reclamps_and_a_new_picture_starts_at_fit() {
    let mut z = big();
    z.zoom_at([0.0, 0.0], 1.2);
    z.pan_by(1000.0, 0.0);
    assert!(close(z.pan()[0], 88.0));
    // 1300 wide: still fitted by height (600 of 1000), so 1440 drawn, 70 to pan either way.
    z.set_stage(1300.0, 624.0);
    assert!(close(z.pan()[0], 70.0), "the wider stage leaves less to pan");
    z.set_natural(300.0, 300.0);
    assert!(close(z.scale(), 1.0) && z.pan() == [0.0, 0.0]);
}

#[test]
fn hits_follow_the_picture_as_drawn() {
    let mut z = big();
    assert!(z.contains([499.0, 249.0]) && !z.contains([501.0, 0.0]) && !z.contains([0.0, 260.0]));
    z.zoom_at([0.0, 0.0], 2.0);
    assert!(z.contains([0.0, 300.0]), "the stage edge is picture once it is zoomed");
}
