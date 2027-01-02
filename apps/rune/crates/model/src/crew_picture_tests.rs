use super::*;

/// No edge of the picture is inside the square. A long thin one is so many points wide that the last
/// of them are rounded.
fn covers(crop: &Crop) -> bool {
    let [x, y, w, h] = crop.drawn(BOX);
    x <= 0.0 && y <= 0.0 && x + w >= BOX - 0.05 && y + h >= BOX - 0.05
}

const SHAPES: [(u32, u32); 7] = [(900, 640), (640, 900), (256, 256), (1, 1), (1536, 12), (12, 1536), (1536, 1153)];

#[test]
fn a_new_picture_shows_its_middle_and_covers_the_square() {
    let crop = Crop::new(900, 640);
    assert!(covers(&crop));
    assert_eq!(crop.square(), [130, 0, 640], "the middle of a wide one");
    assert_eq!(Crop::new(640, 900).square(), [0, 130, 640], "and of a tall one");
}

#[test]
fn no_drag_and_no_zoom_leaves_a_gap() {
    for (w, h) in SHAPES {
        let mut crop = Crop::new(w, h);
        for turn in 0..400_i32 {
            let far = (turn * 37 % 1900 - 950) as f32;
            match turn % 4 {
                0 => crop.move_by([far, -far / 3.0]),
                1 => crop.zoom_to(0.2 + (turn % 50) as f32 / 9.0, [far.abs() % BOX, 11.0]),
                2 => crop.move_to([far * 4.0, far]),
                _ => crop.zoom_in_place(1.0 + (turn % 30) as f32 / 10.0),
            }
            assert!(covers(&crop), "{w}x{h} after {turn}: {crop:?}");
            let [x, y, side] = crop.square();
            assert!(side >= 1 && x + side <= w && y + side <= h, "{w}x{h} after {turn}: {x} {y} {side}");
        }
    }
}

#[test]
fn what_is_under_the_pointer_stays_there() {
    let mut crop = Crop::new(1000, 1000);
    let point = [60.0, 200.0];
    let under = |crop: &Crop| {
        let [x, y, w, h] = crop.drawn(BOX);
        [(point[0] - x) / w, (point[1] - y) / h]
    };
    let before = under(&crop);
    crop.zoom_to(3.0, point);
    let after = under(&crop);
    assert!((before[0] - after[0]).abs() < 1e-4 && (before[1] - after[1]).abs() < 1e-4, "{before:?} {after:?}");
    assert_eq!(crop.square()[2], 333);
}

#[test]
fn zooming_out_again_shows_it_whole() {
    let mut crop = Crop::new(900, 640);
    crop.zoom_to(4.0, [0.0, 0.0]);
    crop.move_to([-9999.0, -9999.0]);
    crop.zoom_in_place(0.1);
    assert_eq!((crop.zoom(), crop.square()[2]), (1.0, 640));
    assert!(covers(&crop));
}

#[test]
fn a_zoom_that_is_no_number_does_nothing() {
    let mut crop = Crop::new(900, 640);
    let before = crop;
    crop.zoom_to(f32::NAN, [0.0, 0.0]);
    crop.zoom_to(f32::INFINITY, [0.0, 0.0]);
    assert_eq!(crop, before);
}

#[test]
fn a_smaller_drawing_shows_the_same_part() {
    let mut crop = Crop::new(900, 640);
    crop.zoom_to(2.0, [200.0, 30.0]);
    let (large, small) = (crop.drawn(BOX), crop.drawn(20.0));
    for (a, b) in large.iter().zip(small) {
        assert!((a / 12.0 - b).abs() < 1e-3, "{large:?} {small:?}");
    }
}
