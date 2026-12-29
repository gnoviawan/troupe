//! What a new user sees first, beside the mockup: the apps of the first run's last step, an AI
//! that is being set up, the hire form's apps, and the "+" of the boxes on Today.

use rune::Runtime;

use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1000.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
    found.unwrap_or_else(|| panic!("{key} is on the page"))
}

/// The switches of a page are one size: small beside a mouse, a finger's on a phone.
#[test]
fn the_switches_of_the_hire_form_are_as_big_as_the_others() {
    for (size, want) in [(DESKTOP, (28.0, 16.0)), (PHONE, (36.0, 20.0))] {
        let mut s = State::default();
        crew::hire_apps_scene(&mut s);
        let rt = runtime_with(s, size);
        let switch = rect(&rt, "crew-hire-app-drive-switch");
        assert_eq!((switch[2], switch[3]), want, "{size:?}");
    }
}

#[test]
fn a_sign_in_begun_in_the_hire_form_can_be_cancelled() {
    let mut s = State::default();
    crew::hire_apps_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 1200.0));
    tap(&mut rt, "crew-hire-app-instagram-sign-in");
    assert!(shows(&rt, "Finish in your browser") && !present(&rt, "crew-hire-app-instagram-sign-in"));
    tap(&mut rt, "sign-in-cancel");
    assert!(!shows(&rt, "Finish in your browser") && present(&rt, "crew-hire-app-instagram-sign-in"));
}

/// A sign-in that is open in the browser says so on its row and can be given up, and one that did
/// not work says that.
#[test]
fn a_sign_in_of_the_apps_step_says_where_it_goes_on_and_can_be_cancelled() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::apps_step_scene(&mut s);
        let mut rt = runtime_with(s, size);
        tap(&mut rt, "sign-in");
        assert!(shows(&rt, "Finish in your browser") && !shows(&rt, "Needs sign-in"), "{size:?}");
        assert!(present(&rt, "crew-apps-who-chat"), "who may use it can be picked meanwhile");
        tap(&mut rt, "sign-in-cancel");
        assert!(shows(&rt, "Sign in") && !shows(&rt, "Finish in your browser"), "{size:?}");

        let mut s = State::default();
        crew::apps_waiting_scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(shows(&rt, "Sign-in didn't finish.") && shows(&rt, "Try again"), "{size:?}");
        let (row, who) = (rect(&rt, "crew-apps-chat"), rect(&rt, "crew-apps-who-chat"));
        assert!(who[0] + who[2] <= row[0] + row[2], "the buttons stay in the row: {who:?} in {row:?}");
    }
}
