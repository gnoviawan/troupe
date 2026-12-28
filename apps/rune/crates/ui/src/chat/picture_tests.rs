use super::{drawn, place, taken};

fn tenths(side: f32) -> f32 {
    (side * 10.0).round() / 10.0
}

/// The place of a picture that is alone, what the picture takes of it, and where it is drawn in
/// that, to a tenth of a point.
fn alone(size: [u32; 2]) -> ([f32; 2], [f32; 2], [f32; 4]) {
    let place = place(Some(size), true);
    let tile = taken(size, place);
    (place, tile.map(tenths), drawn(size, tile).map(tenths))
}

#[test]
fn a_photo_fills_its_place() {
    assert_eq!(alone([4000, 3000]), ([224.0, 168.0], [224.0, 168.0], [0.0, 0.0, 224.0, 168.0]));
    assert_eq!(alone([3000, 4000]), ([126.0, 168.0], [126.0, 168.0], [0.0, 0.0, 126.0, 168.0]));
    assert_eq!(place(None, true), [224.0, 168.0], "the place of a photo before it is here");
}

#[test]
fn a_long_picture_shows_where_it_begins() {
    assert_eq!(alone([2000, 300]), ([300.0, 168.0], [300.0, 168.0], [0.0, 0.0, 1120.0, 168.0]));
    assert_eq!(alone([400, 2000]), ([96.0, 168.0], [96.0, 168.0], [0.0, 0.0, 96.0, 480.0]));
    // One that is a little longer than its place shows its middle.
    assert_eq!(alone([1200, 600]), ([300.0, 168.0], [300.0, 168.0], [-18.0, 0.0, 336.0, 168.0]));
}

#[test]
fn a_small_picture_is_never_blown_up() {
    assert_eq!(alone([160, 120]), ([160.0, 168.0], [160.0, 120.0], [0.0, 0.0, 160.0, 120.0]), "nothing around it");
    assert_eq!(alone([1000, 100]), ([300.0, 168.0], [300.0, 100.0], [0.0, 0.0, 1000.0, 100.0]), "a strip shows where it begins");
    assert_eq!(alone([40, 60]), ([96.0, 168.0], [48.0, 60.0], [4.0, 0.0, 40.0, 60.0]), "wide enough for a finger");
    assert_eq!(alone([20, 20]), ([96.0, 168.0], [96.0, 96.0], [38.0, 38.0, 20.0, 20.0]), "a tiny one has a square");
    assert_eq!(drawn([20, 20], place(Some([20, 20]), false)), [38.0, 38.0, 20.0, 20.0]);
    assert_eq!(alone([0, 0]).0, [96.0, 168.0], "a size that is none");
}

#[test]
fn among_others_every_picture_has_the_same_square() {
    for size in [None, Some([4000, 3000]), Some([2000, 300]), Some([400, 2000]), Some([20, 20])] {
        assert_eq!(place(size, false), [96.0, 96.0]);
    }
    assert_eq!(drawn([4000, 3000], [96.0, 96.0]).map(f32::round), [-16.0, 0.0, 128.0, 96.0]);
    assert_eq!(drawn([400, 2000], [96.0, 96.0]).map(f32::round), [0.0, 0.0, 96.0, 480.0], "its top");
}
