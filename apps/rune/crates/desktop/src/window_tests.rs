use rune::WindowPlacement;

use super::{Frame, MIN_SIZE, fitted, load, off_screen, options};

fn placement(maximized: bool, restore: Option<((i32, i32), (u32, u32))>) -> WindowPlacement {
    WindowPlacement {
        position: (40, 30),
        content_position: (40, 58),
        content_size: (1500, 900),
        scale: 1.0,
        maximized,
        minimized: false,
        full_screen: false,
        restore,
        display: None,
        work_area: None,
    }
}

#[test]
fn a_normal_window_saves_where_it_is() {
    assert_eq!(
        Frame::of(&placement(false, None), None),
        Some(Frame { position: (40, 30), size: (1500, 900), maximized: false })
    );
}

#[test]
fn a_maximized_window_keeps_the_frame_it_restores_to() {
    let before = Frame { position: (100, 80), size: (1200, 800), maximized: false };
    assert_eq!(
        Frame::of(&placement(true, None), Some(before)),
        Some(Frame { position: (100, 80), size: (1200, 800), maximized: true })
    );
    assert_eq!(Frame::of(&placement(true, None), None), None, "nothing to restore to yet");
    assert_eq!(
        Frame::of(&placement(true, Some(((5, 6), (900, 700)))), None),
        Some(Frame { position: (5, 6), size: (900, 700), maximized: true }),
        "the system's own record wins"
    );
}

#[test]
fn a_saved_frame_round_trips_and_a_broken_one_is_ignored() {
    let dir = std::env::temp_dir().join(format!("r10a-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("window.json");
    std::fs::write(&path, r#"{"position":[10,20],"size":[1300,850],"maximized":false}"#).unwrap();
    assert_eq!(load(&path), Some(Frame { position: (10, 20), size: (1300, 850), maximized: false }));
    std::fs::write(&path, r#"{"position":[10,20],"size":[0,850],"maximized":false}"#).unwrap();
    assert_eq!(load(&path), None);
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(load(&path), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_window_opens_hidden_at_its_saved_frame() {
    let saved = Frame { position: (10, 20), size: (1300, 850), maximized: false };
    let opts = options(Some(&saved));
    assert!(!opts.visible);
    assert_eq!(opts.min_size, Some(MIN_SIZE));
    assert_eq!(opts.position, Some((10, 20)));
    assert_eq!(opts.physical_size, Some((1300, 850)));
    assert_eq!(opts.transparent, cfg!(target_os = "macos"));
    let fresh = options(None);
    assert_eq!((fresh.position, fresh.physical_size), (None, None));
}

#[test]
fn a_frame_on_a_gone_monitor_is_off_screen() {
    let on = |position, display| WindowPlacement { position, display, ..placement(false, None) };
    let laptop = Some(((0, 0), (1600, 1000)));
    assert!(!off_screen(&on((40, 30), laptop)), "inside");
    assert!(!off_screen(&on((1500, 900), laptop)), "100 x 100 px still showing");
    assert!(off_screen(&on((2600, 100), laptop)), "saved on a right-hand monitor that is gone");
    assert!(off_screen(&on((-1550, 100), laptop)), "only 50 px left of it");
    assert!(!off_screen(&on((2600, 100), Some(((1600, 0), (2560, 1440))))), "that monitor is back");
    assert!(!off_screen(&on((99_000, 0), None)), "no display reported: leave it");
}

/// The title bar, with the buttons that move and close the window, has to be in reach.
#[test]
fn a_restored_window_fits_inside_its_screens_work_area() {
    // 1920 x 1080 with a taskbar of 40 at the bottom, and a frame without a border.
    let on = |position: (i32, i32), content_size| WindowPlacement {
        position,
        content_position: position,
        content_size,
        display: Some(((0, 0), (1920, 1080))),
        work_area: Some(((0, 0), (1920, 1040))),
        ..placement(false, None)
    };
    assert_eq!(fitted(&on((200, 100), (1200, 800))), None, "it fits");
    assert_eq!(fitted(&on((200, -700), (1200, 800))), Some(((200, 0), (1200, 800))), "saved on a monitor above");
    assert_eq!(fitted(&on((1500, 900), (1200, 800))), Some(((720, 240), (1200, 800))), "the corner that showed");
    assert_eq!(fitted(&on((-300, 0), (2560, 1400))), Some(((0, 0), (1920, 1040))), "saved on a larger monitor");

    let titled = WindowPlacement { content_position: (208, 1060), ..on((200, 1030), (1200, 800)) };
    assert_eq!(fitted(&titled), Some(((200, 210), (1200, 800))), "the title bar counts");
    let snapped = WindowPlacement { content_position: (0, 0), ..on((-8, 0), (960, 1040)) };
    assert_eq!(fitted(&snapped), None, "the unseen border of a snapped window may stick out");
    assert_eq!(fitted(&WindowPlacement { maximized: true, ..on((-8, -8), (1936, 1056)) }), None);
    assert_eq!(fitted(&WindowPlacement { display: None, work_area: None, ..on((99_000, 0), (1200, 800)) }), None, "no display reported");
}
