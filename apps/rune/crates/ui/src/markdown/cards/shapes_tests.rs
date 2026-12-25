use super::*;

#[test]
fn a_path_draws_whole_or_not_at_all() {
    assert_eq!(parsed("M1 2 L3,4z"), [Piece::Move([1.0, 2.0]), Piece::Line([3.0, 4.0]), Piece::Close]);
    assert_eq!(parsed("m1 2 h3"), [Piece::Move([1.0, 2.0]), Piece::Line([4.0, 2.0])], "relative ones too");
    for broken in ["M1 2 A18 18 0 0 1 24", "M1 2 L url(#a)", "hello"] {
        assert_eq!(parsed(broken), [], "{broken}");
    }
}

#[test]
fn a_group_moves_what_is_inside_it() {
    let turn = Transform::from_str("translate(10 0) rotate(90)").expect("a transform");
    let [x, y] = through(&join(Transform::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0), turn), [5.0, 0.0]);
    assert!((x - 20.0).abs() < 1e-4 && (y - 10.0).abs() < 1e-4, "{x} {y}");
}

#[test]
fn points_make_a_line_or_a_closed_shape() {
    assert_eq!(points("0,0 10,5", false), [Piece::Move([0.0, 0.0]), Piece::Line([10.0, 5.0])]);
    assert_eq!(points("0,0 10,5", true).last(), Some(&Piece::Close));
    assert_eq!(points("", true), []);
}
