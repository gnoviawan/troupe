use super::*;

fn series(name: &str, values: &[f32]) -> Series {
    Series { name: name.into(), values: values.to_vec(), ink: Color::BLACK, group: 0 }
}

#[test]
fn an_axis_ends_on_whole_steps() {
    assert_eq!(Scale::over([3.0, 97.0].into_iter(), true).ticks, [0.0, 25.0, 50.0, 75.0, 100.0]);
    assert_eq!(Scale::over([-4.0, 7.0].into_iter(), true).ticks, [-5.0, 0.0, 5.0, 10.0]);
    assert_eq!(Scale::over([0.0].into_iter(), true).ticks, [0.0, 0.25, 0.5, 0.75, 1.0], "all zero still has an axis");
    let near = Scale::over([1000.0, 1010.0].into_iter(), false);
    assert_eq!((near.lo, near.hi), (1000.0, 1010.0), "points need no zero");
    let one = Scale::over([1.8e9].into_iter(), false);
    assert!(one.lo < 1.8e9 && one.hi > 1.8e9 && one.ticks.windows(2).all(|t| t[0] < t[1]), "one large number still has an axis: {one:?}");
}

#[test]
fn stacked_values_stand_on_each_other_and_losses_hang_from_zero() {
    let all = [series("a", &[2.0, -1.0]), series("b", &[3.0, -4.0]), series("c", &[f32::NAN, 5.0])];
    let found = layers(&all, 2, true);
    assert_eq!(found[..2], [[(0.0, 2.0), (0.0, -1.0)], [(2.0, 5.0), (-1.0, -5.0)]]);
    assert_eq!(found[2][1], (0.0, 5.0));
}

#[test]
fn a_missing_value_is_a_gap_in_its_own_series_only() {
    let found = layers(&[series("a", &[f32::NAN, 2.0]), series("b", &[3.0, 3.0])], 2, true);
    assert!(found[0][0].1.is_nan(), "{found:?}");
    assert_eq!((found[0][1], &found[1][..]), ((0.0, 2.0), &[(0.0, 3.0), (2.0, 5.0)][..]));
}

#[test]
fn each_group_of_a_place_stacks_from_zero() {
    let other = Series { group: 1, ..series("c", &[7.0]) };
    assert_eq!(layers(&[series("a", &[2.0]), series("b", &[3.0]), other], 1, true), [[(0.0, 2.0)], [(2.0, 5.0)], [(0.0, 7.0)]]);
}

#[test]
fn a_curve_meets_every_value() {
    let points = [[0.0, 0.0], [10.0, 8.0]];
    assert_eq!(Curve::Straight.through(&points), points);
    assert_eq!(Curve::Steps.through(&points), [[0.0, 0.0], [5.0, 0.0], [5.0, 8.0], [10.0, 8.0]]);
    let smooth = Curve::Smooth.through(&points);
    assert_eq!((smooth.first(), smooth.last(), smooth[4]), (Some(&[0.0, 0.0]), Some(&[10.0, 8.0]), [5.0, 4.0]));
    assert!(smooth.windows(2).all(|p| p[0][1] <= p[1][1]), "never past the values: {smooth:?}");
}

#[test]
fn a_whole_ring_closes_on_itself() {
    let [x, y, right, bottom] = ring(50.0, 0.0, 50.0, 0.0, 1.0).bounds().expect("a ring");
    assert!(x.abs() < 0.1 && y.abs() < 0.1 && (right - 100.0).abs() < 0.1 && (bottom - 100.0).abs() < 0.1);
}
