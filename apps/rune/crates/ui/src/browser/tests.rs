//! Unit tests for `ui::browser`: Chromium non-interleaved JPEG decoding and
//! Rune-to-CDP input mapping.

use base64::Engine;
use rune::{Ime, Key, KeyEvent, Mods, WheelEvent};
use serde_json::json;

use super::{decode_base64_jpeg, decode_jpeg};
use super::input::{
    ime_event, key_event, pointer_event, should_bubble_shortcut, touch_event, wheel_event,
};

/// Real headless Chromium screencast frame: 4 horizontal 200px bands (white, red, green, blue).
const CHROMIUM_BANDS: &[u8] = include_bytes!("testdata/frame-colors.jpg");

fn sample_rgb(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
}

#[test]
fn decodes_chromium_non_interleaved_jpeg_bands_accurately() {
    let frame = decode_jpeg(CHROMIUM_BANDS).expect("decode chromium jpeg");
    assert_eq!(frame.width, 1280);
    assert_eq!(frame.height, 800);
    assert_eq!(frame.rgba.len(), 1280 * 800 * 4);

    let white = sample_rgb(&frame.rgba, frame.width, 640, 100);
    let red = sample_rgb(&frame.rgba, frame.width, 640, 300);
    let green = sample_rgb(&frame.rgba, frame.width, 640, 500);
    let blue = sample_rgb(&frame.rgba, frame.width, 640, 700);

    assert!(white[0] > 230 && white[1] > 230 && white[2] > 230 && white[3] == 255, "white={white:?}");
    assert!(red[0] > 210 && red[1] < 40 && red[2] < 40 && red[3] == 255, "red={red:?}");
    assert!(green[0] < 40 && green[1] > 180 && green[2] < 40 && green[3] == 255, "green={green:?}");
    assert!(blue[0] < 40 && blue[1] < 40 && blue[2] > 210 && blue[3] == 255, "blue={blue:?}");
}

#[test]
fn base64_wrapper_round_trips_and_rejects_garbage() {
    let b64 = base64::engine::general_purpose::STANDARD.encode(CHROMIUM_BANDS);
    let frame = decode_base64_jpeg(&b64).expect("decode base64");
    assert_eq!((frame.width, frame.height), (1280, 800));
    assert!(decode_base64_jpeg("not-valid-base64!!!").is_none());
    assert!(decode_jpeg(b"not a jpeg").is_none());
}

#[test]
fn maps_text_and_named_keys_to_pane_input() {
    let ev = KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods::default(),
    };
    let down = key_event(true, &ev).expect("down");
    assert_eq!(
        down,
        json!({
            "kind": "key",
            "action": "down",
            "key": "a",
            "code": "KeyA",
            "keyCode": 65,
            "modifiers": 0,
            "text": "a",
        })
    );
    let up = key_event(false, &ev).expect("up");
    assert_eq!(up["action"], "up");
    assert!(up.get("text").is_none());

    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    let enter_down = key_event(true, &enter).expect("enter");
    assert_eq!(enter_down["key"], "Enter");
    assert_eq!(enter_down["keyCode"], 13);
    assert_eq!(enter_down["text"], "\r");
}

#[test]
fn strips_text_when_ctrl_modifier_is_held() {
    let ev = KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            ctrl: true,
            ..Default::default()
        },
    };
    let down = key_event(true, &ev).expect("ctrl+a");
    assert_eq!(down["modifiers"], 2);
    assert!(down.get("text").is_none());
}

#[test]
fn maps_wheel_pointer_touch_and_ime_utf16_offsets() {
    let wheel = wheel_event(
        &WheelEvent::new(10.0, -120.0).at(100.0, 200.0),
        0,
    );
    assert_eq!(wheel["kind"], "wheel");
    assert_eq!(wheel["deltaX"], -10.0);
    assert_eq!(wheel["deltaY"], 120.0);

    let ptr = pointer_event("down", 12.0, 34.0, "left", 1, 1, 0);
    assert_eq!(ptr["kind"], "pointer");
    assert_eq!(ptr["clickCount"], 1);

    let touch_start = touch_event("start", 50.0, 60.0, 1, 0);
    assert_eq!(touch_start["points"].as_array().map(Vec::len), Some(1));
    let touch_end = touch_event("end", 50.0, 60.0, 1, 0);
    assert_eq!(touch_end["points"].as_array().map(Vec::len), Some(0));

    // "日本" is 6 UTF-8 bytes and 2 UTF-16 code units.
    let preedit = ime_event(&Ime::Preedit("日本".into(), Some((0, 6)), Vec::new())).expect("preedit");
    assert_eq!(preedit["kind"], "ime");
    assert_eq!(preedit["selectionStart"], 0);
    assert_eq!(preedit["selectionEnd"], 2);

    let commit = ime_event(&Ime::Commit("東京".into())).expect("commit");
    assert_eq!(commit, json!({ "kind": "text", "text": "東京" }));
}

#[test]
fn bubbles_app_level_shortcuts_out_of_browser_pane() {
    assert!(should_bubble_shortcut("commandPalette"));
    assert!(should_bubble_shortcut("settings"));
    assert!(should_bubble_shortcut("newBrowserTab"));
    assert!(!should_bubble_shortcut("closeTab"));
}

/// `CHROMIUM_BANDS` with its SOF header rewritten to declare `w`×`h`.
fn with_declared_size(w: u16, h: u16) -> Vec<u8> {
    let mut bytes = CHROMIUM_BANDS.to_vec();
    let sof = bytes
        .windows(2)
        .position(|m| m[0] == 0xFF && matches!(m[1], 0xC0 | 0xC1 | 0xC2))
        .expect("SOF marker");
    // FF Cx, length (2), precision (1), height (2), width (2).
    bytes[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
    bytes[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
    bytes
}

#[test]
fn frames_above_the_absolute_ceiling_are_refused_from_the_header() {
    use super::{MAX_FRAME_SIDE, decode_jpeg_capped};
    assert!(decode_jpeg(&with_declared_size(4097, 800)).is_none());
    assert!(decode_jpeg(&with_declared_size(1280, 60000)).is_none());
    assert!(decode_jpeg_capped(&with_declared_size(5000, 800), (u32::MAX, u32::MAX)).is_none());
    assert!(MAX_FRAME_SIDE < 5000);
}

#[test]
fn frames_above_the_pane_cap_are_refused_and_the_cap_tracks_pane_size() {
    use super::{MAX_FRAME_SIDE, decode_base64_jpeg_capped, decode_jpeg_capped, frame_cap};
    assert!(decode_jpeg_capped(CHROMIUM_BANDS, (1279, 800)).is_none());
    assert!(decode_jpeg_capped(CHROMIUM_BANDS, (1280, 799)).is_none());
    assert!(decode_jpeg_capped(CHROMIUM_BANDS, (1280, 800)).is_some());

    assert_eq!(frame_cap((100.0, 200.0)), (375, 750));
    assert_eq!(frame_cap((0.0, 0.0)), (MAX_FRAME_SIDE, MAX_FRAME_SIDE));
    assert_eq!(frame_cap((5000.0, f32::NAN)), (MAX_FRAME_SIDE, MAX_FRAME_SIDE));

    let b64 = base64::engine::general_purpose::STANDARD.encode(CHROMIUM_BANDS);
    assert!(decode_base64_jpeg_capped(&b64, frame_cap((100.0, 100.0))).is_none());
    assert!(decode_base64_jpeg_capped(&b64, frame_cap((800.0, 600.0))).is_some());
    let huge = "A".repeat(super::MAX_ENCODED_FRAME + 4);
    assert!(decode_base64_jpeg_capped(&huge, (MAX_FRAME_SIDE, MAX_FRAME_SIDE)).is_none());
}

#[derive(Default)]
struct SurfaceState {
    read_only: bool,
    focus_calls: usize,
    inputs: usize,
    /// The `buttons` mask of each forwarded move.
    moves: Vec<u64>,
    focused: Option<String>,
    /// Drags draw a box, as the app does for a box-drawing annotation tool.
    boxes: bool,
    drag_start: Option<(f32, f32)>,
    drag_box: super::DragBox,
}

/// Moves the drag box with a forwarded pointer event, as the app does.
fn track_drag(s: &mut SurfaceState, event: &serde_json::Value) {
    let coord = |k: &str| event[k].as_f64().unwrap_or_default() as f32;
    let at = (coord("x"), coord("y"));
    s.drag_start = match (event["action"].as_str(), s.drag_start) {
        (Some("down"), _) => Some(at),
        (Some("move"), Some(start)) => Some(start),
        _ => None,
    };
    if let Some((x0, y0)) = s.drag_start {
        let (x1, y1) = at;
        s.drag_box
            .set([x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()]);
    }
}

fn surface_view(s: &SurfaceState, _cx: &mut rune::Cx<SurfaceState>) -> rune::El {
    let t = theme::tokens("termul", true);
    let pixels = rune::Pixels::new();
    super::surface(
        super::PaneSurfaceProps {
            tab_id: "t1",
            pixels: &pixels,
            touch_mode: false,
            read_only: s.read_only,
            fixed_size: Some((400.0, 300.0)),
            drag_box: s.drag_start.is_some().then_some(&s.drag_box),
        },
        t,
        super::PaneCallbacks {
            on_focus: |s: &mut SurfaceState, _| s.focus_calls += 1,
            on_input: |s: &mut SurfaceState, _, event| {
                s.inputs += 1;
                if s.boxes {
                    track_drag(s, &event);
                }
                if event["action"] == "move" {
                    s.moves.push(event["buttons"].as_u64().unwrap_or_default());
                }
            },
            on_key: |_, _, _, _, _| super::KeyDisposition::Forward,
            on_context_menu: |_, _, _, _, _| {},
            on_layout: |_, _, _, _| {},
        },
    )
}

fn click_and_read_focus(read_only: bool) -> SurfaceState {
    let state = SurfaceState { read_only, ..SurfaceState::default() };
    let mut rt = rune::Runtime::new(state, surface_view, (400.0, 300.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.pointer_down(200.0, 150.0);
    rt.frame(0.016);
    rt.pointer_up(200.0, 150.0);
    rt.frame(0.032);
    rt.update(|s, tx| s.focused = tx.focused().map(str::to_owned));
    rt.frame(0.048);
    std::mem::take(&mut rt.state)
}

#[test]
fn clicking_a_read_only_surface_never_takes_text_focus() {
    let editable = click_and_read_focus(false);
    assert_eq!(editable.focused.as_deref(), Some("browser-surface-t1"));
    assert!(editable.inputs > 0, "editable surface forwards the click");

    let read_only = click_and_read_focus(true);
    assert_eq!(read_only.focused, None, "read-only surface took text focus");
    assert_eq!(read_only.inputs, 0);
    assert_eq!(read_only.focus_calls, 1, "the pane is still selected");
}

#[test]
fn hovering_the_surface_forwards_moves_without_rebuilding_the_view() {
    let mut rt = rune::Runtime::new(
        SurfaceState::default(),
        surface_view,
        (400.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.check_live_only(false);
    rt.frame(0.0);
    rt.pointer_move(100.0, 150.0);
    rt.frame(0.016);
    let (commits, live_only) = (rt.stats.commits, rt.live_only_events());
    for x in [110.0, 120.0, 130.0] {
        rt.pointer_move(x, 150.0);
        rt.frame(0.016);
    }
    assert_eq!(rt.state.inputs, 4);
    assert_eq!(
        (rt.stats.commits - commits, rt.live_only_events() - live_only),
        (0, 3)
    );
}

#[test]
fn each_drag_step_forwards_one_move_with_the_held_button() {
    let mut rt = rune::Runtime::new(
        SurfaceState::default(),
        surface_view,
        (400.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.pointer_move(100.0, 150.0);
    rt.frame(0.016);
    rt.pointer_down(100.0, 150.0);
    rt.frame(0.032);
    for x in [140.0, 180.0] {
        rt.pointer_move(x, 150.0);
        rt.frame(0.016);
    }
    rt.pointer_up(180.0, 150.0);
    rt.frame(0.016);
    // Rune may report a hover at the release point; it carries no button.
    let (drag, after_release) = rt.state.moves.split_at(3);
    assert_eq!(drag, [0, 1, 1]);
    assert!(after_release.iter().all(|&mask| mask == 0), "{:?}", rt.state.moves);
}

#[test]
fn a_drag_box_follows_drag_moves_without_rebuilding_the_view() {
    let state = SurfaceState {
        boxes: true,
        ..SurfaceState::default()
    };
    let mut rt = rune::Runtime::new(
        state,
        surface_view,
        (400.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.check_live_only(false);
    rt.frame(0.0);
    rt.pointer_move(10.0, 20.0);
    rt.frame(0.016);
    rt.pointer_down(10.0, 20.0);
    rt.frame(0.032);
    let commits = rt.stats.commits;
    for (x, y) in [(60.0, 45.0), (110.0, 70.0)] {
        rt.pointer_move(x, y);
        rt.frame(0.016);
    }
    let key = super::drag_box_key("t1");
    assert_eq!(
        rt.presented(&key).map(|(rect, _)| rect),
        Some([10.0, 20.0, 100.0, 50.0])
    );
    assert_eq!(rt.stats.commits - commits, 0, "moves only repaint the box");
    assert_eq!(rt.state.moves, [0, 1, 1], "every move still reaches the page");

    rt.pointer_up(110.0, 70.0);
    rt.frame(0.016);
    assert_eq!(rt.find(&key), None);
}
