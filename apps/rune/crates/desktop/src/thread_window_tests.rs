use rune::WindowPlacement;

use super::options;
use crate::window::Frame;

fn main_window(scale: f64) -> WindowPlacement {
    WindowPlacement {
        position: (100, 60),
        content_position: (100, 60),
        content_size: (1200, 800),
        scale,
        maximized: false,
        minimized: false,
        full_screen: false,
        restore: None,
        display: None,
        work_area: None,
    }
}

#[test]
fn the_first_one_opens_a_step_in_from_the_main_window() {
    let o = options(None, Some(&main_window(2.0)), &[]);
    assert_eq!(o.position, Some((196, 156)), "48 points at 2x");
    assert_eq!(o.physical_size, Some((1440, 1720)), "720 by 860 points at 2x");
}

#[test]
fn it_opens_where_the_last_one_closed_and_never_over_an_open_one() {
    let saved = Frame { position: (400, 200), size: (600, 700), maximized: false };
    let first = options(Some(&saved), Some(&main_window(1.0)), &[]);
    assert_eq!((first.position, first.physical_size), (Some((400, 200)), Some((600, 700))));
    let second = options(Some(&saved), Some(&main_window(1.0)), &[(400, 200)]);
    assert_eq!(second.position, Some((448, 248)));
}

/// A opened at (148, 108) and B at (196, 156); A closed there, so the next one starts from A's place.
#[test]
fn a_closed_windows_place_is_free_and_the_one_still_open_is_not_covered() {
    let saved = Frame { position: (148, 108), size: (600, 700), maximized: false };
    let main = main_window(1.0);
    assert_eq!(options(Some(&saved), Some(&main), &[(196, 156)]).position, Some((148, 108)));
    assert_eq!(options(Some(&saved), Some(&main), &[(148, 108), (196, 156)]).position, Some((244, 204)));
}
