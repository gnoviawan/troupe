use super::*;

#[test]
fn the_first_spoke_points_up_and_the_next_goes_clockwise() {
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
    assert!(near(on_spoke(0, 4, 10.0), [152.0, 90.0]));
    assert!(near(on_spoke(1, 4, 10.0), [162.0, 100.0]));
}

#[test]
fn a_name_at_the_side_has_room_past_the_web() {
    // The spoke furthest to the side is a quarter turn round: its name starts past its end.
    let [side, _] = on_spoke(1, 4, REACH);
    assert!(ROOM[0] - LABEL_W >= side, "{} is over the web, which ends at {side}", ROOM[0] - LABEL_W);
}
