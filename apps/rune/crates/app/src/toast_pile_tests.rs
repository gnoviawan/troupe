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
