use super::*;

#[test]
fn a_hash_round_trips_and_keeps_a_slash() {
    assert_eq!(session_of(&hash_of("abc-123")).as_deref(), Some("abc-123"));
    assert_eq!(session_of("#/popout/c/a%20b").as_deref(), Some("a b"));
    assert_eq!(session_of("#/popout/c/a%2Fb").as_deref(), Some("a/b"));
    assert_eq!(session_of(&hash_of("a/b")).as_deref(), Some("a/b"));
    assert_eq!(session_of("#/popout/c/abc?x=1").as_deref(), Some("abc"));
}

#[test]
fn an_empty_or_bad_hash_is_not_a_thread_window() {
    assert_eq!(session_of(""), None);
    assert_eq!(session_of("#/c/abc"), None);
    assert_eq!(session_of("#/popout/c/"), None);
    assert_eq!(session_of("#/popout/c/%20"), None);
    assert_eq!(session_of("#/popout/c/%E0%A4%A"), None);
}

#[test]
fn window_names_do_not_collide() {
    assert_eq!(window_name("abc-123_x"), "troupe-chat-abc-123_x");
    assert_eq!(window_name("a b/c"), "troupe-chat-a%20b%2Fc");
    assert_ne!(window_name("a.b"), window_name("a:b"));
    assert_eq!(window_name("a.b"), window_name("a.b"));
}

#[test]
fn features_use_the_saved_content_size_and_stay_on_screen() {
    let screen = ScreenArea {
        avail_width: 1920,
        avail_height: 1080,
        avail_left: 0,
        avail_top: 0,
    };
    assert_eq!(
        popup_features(None, 100, 50, screen),
        "popup=yes,width=720,height=860,left=148,top=98"
    );
    assert_eq!(
        popup_features(
            Some(Bounds {
                width: 360,
                height: 640,
                left: 10,
                top: 20
            }),
            0,
            0,
            screen
        ),
        "popup=yes,width=360,height=640,left=10,top=20"
    );
    assert_eq!(
        popup_features(
            Some(Bounds {
                width: 5000,
                height: 100,
                left: 0,
                top: 0
            }),
            0,
            0,
            screen
        ),
        "popup=yes,width=1920,height=360,left=0,top=0"
    );
}

#[test]
fn a_small_or_broken_bounds_record_is_dropped() {
    assert_eq!(
        parse_bounds(r#"{"width":700,"height":820,"left":30,"top":40}"#),
        Some(Bounds {
            width: 700,
            height: 820,
            left: 30,
            top: 40
        })
    );
    assert_eq!(parse_bounds(r#"{"width":100,"height":100}"#), None);
    assert_eq!(parse_bounds("{nope"), None);
}

#[test]
fn saved_bounds_round_trip_and_a_small_size_is_not_saved() {
    let bounds = Bounds {
        width: 1000,
        height: 700,
        left: 200,
        top: 100,
    };
    let record = bounds_json(bounds).expect("a normal size is saved");
    assert_eq!(parse_bounds(&record), Some(bounds));
    assert_eq!(
        bounds_json(Bounds {
            width: 100,
            ..bounds
        }),
        None
    );
}
