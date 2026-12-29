//! The desktop's collapsed toast pile (sonner's default stack): the newest toast whole with the
//! older ones peeking out above it, spread while the pointer rests on the stack. The phone
//! shell keeps the stack spread (`expand={isMobileWebShell}`).

use rune::{App, AppSpec, Env, Runtime};
use ui::overlay::ToastKind;

use crate::State;
use crate::tests::loaded;

fn runtime(size: (f32, f32), toasts: usize) -> Runtime<State> {
    let mut s = loaded();
    for i in 1..=toasts {
        s.toasts.push(0.0, ToastKind::Message, format!("Saved {i}"), None);
    }
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", size, State::default, crate::view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.5);
    rt.frame(0.5);
    rt
}

fn present(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn a_lone_toast_is_drawn_whole_with_nothing_behind_it() {
    let rt = runtime((1280.0, 800.0), 1);
    assert!(present(&rt, "toast1"));
    assert!(!present(&rt, "toast-peek-1"));
}

#[test]
fn a_stack_on_the_desktop_collapses_to_the_newest_toast_with_older_ones_peeking_above() {
    let rt = runtime((1280.0, 800.0), 4);
    assert!(present(&rt, "toast4"), "the newest toast is whole");
    for older in ["toast1", "toast2", "toast3"] {
        assert!(!present(&rt, older), "{older} waits behind it");
    }
    let front = rect(&rt, "toast4");
    let first = rect(&rt, "toast-peek-1");
    let second = rect(&rt, "toast-peek-2");
    let third = rect(&rt, "toast-peek-3");
    assert!(first[1] < front[1] && second[1] < first[1] && third[1] < second[1], "each older toast sits higher");
    assert!((first[2] / front[2] - 0.95).abs() < 0.01 && (second[2] / front[2] - 0.90).abs() < 0.01, "and 5 % narrower per place");
    assert!(!present(&rt, "toast-peek-4"), "at most three peek out");
}

#[test]
fn the_pile_spreads_while_the_pointer_rests_on_it_and_closes_when_it_leaves() {
    let mut rt = runtime((1280.0, 800.0), 3);
    let front = rect(&rt, "toast3");
    rt.pointer_move(front[0] + front[2] / 2.0, front[1] + front[3] / 2.0);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    assert!(rt.state.toasts.expanded());
    for key in ["toast1", "toast2", "toast3"] {
        assert!(present(&rt, key), "{key} shows once the pile spreads");
    }
    assert!(!present(&rt, "toast-peek-1"));
    rt.pointer_move(4.0, 4.0);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    assert!(!rt.state.toasts.expanded());
    assert!(!present(&rt, "toast1") && present(&rt, "toast-peek-1"), "and it collapses again");
}

#[test]
fn the_phone_shell_keeps_the_stack_spread() {
    let rt = runtime((390.0, 800.0), 3);
    for key in ["toast1", "toast2", "toast3"] {
        assert!(present(&rt, key), "{key} stays on the phone");
    }
    assert!(!present(&rt, "toast-peek-1"));
}

/// The newest toast over the page that `scene` draws, and that page's `foot`.
fn over_the_foot(scene: fn(&mut State), size: (f32, f32), foot: &str) -> ([f32; 4], [f32; 4]) {
    let mut s = State::default();
    scene(&mut s);
    let id = s.toasts.push(s.now, ToastKind::Info, "Saved", None);
    let mut rt = crate::tests::runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.016);
    (rect(&rt, &format!("toast{id}")), rect(&rt, foot))
}

#[test]
fn a_toast_stands_above_the_buttons_of_a_page() {
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        let (toast, foot) = over_the_foot(crate::crew::hire_scene, size, "crew-hire-foot");
        assert!(toast[1] + toast[3] <= foot[1] - 7.5, "{toast:?} over {foot:?} at {size:?}");
    }
    let (toast, foot) = over_the_foot(crate::crew::edit_name_scene, (1440.0, 900.0), "crew-edit-foot");
    assert!(toast[1] + toast[3] <= foot[1] - 7.5, "{toast:?} over {foot:?}");
    let (toast, foot) = over_the_foot(crate::crew::welcome_scene, (390.0, 844.0), "onboarding-foot");
    assert!(toast[1] + toast[3] <= foot[1] - 7.5, "{toast:?} over {foot:?}");
}

#[test]
fn a_toast_stands_above_a_phones_tabs() {
    let (toast, tabs) = over_the_foot(crate::crew::group_archive_undo_scene, (390.0, 844.0), "crew-phone-tabs");
    let gap = tabs[1] - toast[1] - toast[3];
    assert!((gap - 8.0).abs() <= 1.0, "{toast:?} is 8 points above {tabs:?}");
}

/// What stands over the bottom edge of a phone, and a toast that is raised over it.
fn over_what_ends_with(scene: fn(&mut State), size: (f32, f32), foot: &str) -> ([f32; 4], [f32; 4]) {
    let mut s = State::default();
    scene(&mut s);
    let id = s.toasts.push(s.now, ToastKind::Info, "Saved", None);
    let mut rt = crate::tests::runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.016);
    let ends = |e: &rune::ElementInfo| e.path.ends_with(foot) || e.key.as_deref().is_some_and(|key| key.ends_with(foot));
    let foot = rt.elements().into_iter().find(|e| !e.exiting && ends(e)).unwrap_or_else(|| panic!("no {foot} at {size:?}"));
    (rect(&rt, &format!("toast{id}")), foot.rect)
}

/// A question stands where the message box would, and its "Answer" where the box has Send.
#[test]
fn a_toast_lies_over_no_answer_of_a_question() {
    for size in [(1000.0, 800.0), (390.0, 844.0), (320.0, 640.0)] {
        let (toast, card) = over_what_ends_with(crate::crew::code_first_chat_scene, size, "question-dock-stack-crew-sari");
        // Over a card that fills the window it rises to the middle, and covers only who asks.
        let free = (card[1] - 7.5).max(size.1 / 2.0 + 0.5);
        assert!(toast[1] + toast[3] <= free, "{size:?}: {toast:?} over {card:?}");
        assert!(card[1] + card[3] > size.1 - 60.0, "{size:?}: {card:?} is at the bottom");
    }
}

#[test]
fn a_toast_on_a_phone_lies_over_no_message_box_and_no_buttons_of_a_sheet() {
    use crate::crew;
    let places: [(fn(&mut State), &str); 10] = [
        (crew::member_went_over_scene, "-tray"),
        (crew::group_chat_scene, "crew-group-composer"),
        (crew::edit_brain_scene, "crew-edit-foot"),
        (crew::edit_name_scene, "crew-edit-foot"),
        (crew::initiative_look_scene, "crew-look-foot"),
        (crew::dialog_new_scene, "crew-routine-foot"),
        (crew::group_new_phone_scene, "crew-group-form-foot"),
        (crew::ideas_edit_scene, "crew-idea-edit-foot"),
        (crew::panel_scene, "crew-routine-panel-dialog/footer"),
        (crew::apps_sheet_scene, "crew-app-sheet-dialog/footer"),
    ];
    for size in [(390.0, 844.0), (320.0, 640.0)] {
        for (scene, foot) in places {
            let (toast, foot_at) = over_what_ends_with(scene, size, foot);
            assert!(toast[1] + toast[3] <= foot_at[1] - 7.5, "{size:?}: {toast:?} over {foot} at {foot_at:?}");
            assert!(toast[1] >= 0.0 && toast[0] >= 15.5 && toast[0] + toast[2] <= size.0 - 15.5, "{size:?}: {toast:?} is whole");
        }
    }
}
