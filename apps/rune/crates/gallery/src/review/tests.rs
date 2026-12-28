//! The review page builds in both appearances, every demo open, and keeps its cases numbered.

use rune::{Env, Runtime};

use crate::{State, view};

#[test]
fn builds_in_both_appearances_with_every_demo_open() {
    for light in [false, true] {
        let state = State { review: true, light, review_on: u64::MAX, ..State::default() };
        let mut rt = Runtime::new(state, view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).collect();
        assert!(keys.iter().any(|k| k == "review"), "light {light}");
        let cases = keys.iter().filter(|k| k.starts_with("review-case-")).count();
        assert_eq!(cases, super::foundations::CASES.len() + super::motion::CASES.len() + super::base::CASES.len() + super::overlay::CASES.len());
    }
}
