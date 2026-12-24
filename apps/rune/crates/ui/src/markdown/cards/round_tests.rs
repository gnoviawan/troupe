use super::*;

#[test]
fn the_first_spoke_points_up_and_the_next_goes_clockwise() {
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
    assert!(near(on_spoke(0, 4, 10.0), [140.0, 106.0]));
    assert!(near(on_spoke(1, 4, 10.0), [150.0, 116.0]));
}
