use super::*;
use rune::{Env, Runtime};

#[test]
fn project_colours_follow_their_names_and_fall_back_to_gray() {
    let t = theme::tokens("termul", true);
    assert_eq!(project_color(t, "blue"), t.colors.project_blue);
    assert_eq!(project_color(t, "orange"), t.colors.project_orange);
    assert_eq!(project_color(t, "teal"), t.colors.project_gray);
}

#[test]
fn an_offline_lamp_is_a_retry_button() {
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let t = theme::tokens("termul", true);
        connection_lamp(
            t,
            LampTone::Offline,
            "Host offline".into(),
            "Host offline. Select to retry.".into(),
            true,
        )
    }
    let mut rt = Runtime::new((), view, (80.0, 80.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let lamp = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("connection-lamp"))
        .expect("the connection lamp");
    assert_eq!(lamp.role, "button");
    assert_eq!(lamp.label.as_deref(), Some("Host offline. Select to retry."));
}

#[test]
fn the_mark_is_a_square_icon() {
    assert_eq!(TROUPE_MARK.view, 569.0);
    assert!(TROUPE_MARK.body.contains("currentColor"));
}

/// The launcher question in a pane `width` wide, inset 20 px a side as both launchers inset it
/// (`px-5`): its presented rect.
fn question_at(width: f32, project: &str) -> [f32; 4] {
    fn view(project: &String, _: &mut rune::Cx<String>) -> rune::El {
        let t = theme::tokens("termul", true);
        rune::col().w_full().h_full().px(20.0).child(launcher_heading(t, project))
    }
    let mut rt = rune::Runtime::new(project.to_owned(), view, (width, 640.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().find(|e| e.role == "heading").expect("the launcher question").rect
}

/// `break-words text-center`: on a 320 px phone the question wraps onto a second centred line
/// inside the pane's inset instead of running past the screen's edges.
#[test]
fn the_launcher_question_wraps_inside_a_320_px_phone() {
    let narrow = question_at(320.0, "alpha");
    assert_eq!(narrow[3], 56.0, "two 28 px lines at 320 px: {narrow:?}");
    assert!(narrow[0] >= 20.0 && narrow[0] + narrow[2] <= 300.0, "inside the 20 px inset: {narrow:?}");
    let long = question_at(320.0, "a-project-name-with-no-spaces-at-all");
    assert!(long[0] + long[2] <= 300.0 && long[3] >= 84.0, "a long name breaks inside the word: {long:?}");
    let wide = question_at(1280.0, "alpha");
    assert_eq!(wide[3], 28.0, "one line on a desktop pane: {wide:?}");
}
