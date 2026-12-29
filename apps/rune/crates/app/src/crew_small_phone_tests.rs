//! What a phone's screen has room for, at the usual width and at the narrowest: nothing is cut,
//! covered or pushed over the edge.

use rune::Runtime;

use crate::crew_rooms_tests::{rect, scene, update};
use crate::tests::runtime_with;
use crate::{State, crew};

const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];
/// What every page of a phone keeps free on both sides.
const MARGIN: f32 = 16.0;

/// Where the text stands that begins with `words`.
fn words(rt: &Runtime<State>, words: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)));
    found.unwrap_or_else(|| panic!("nobody says {words}")).rect
}

fn keeps_the_margin(rect: [f32; 4], width: f32) -> bool {
    rect[0] >= MARGIN - 0.5 && rect[0] + rect[2] <= width - MARGIN + 0.5
}

/// "Change" stood left of the answer, where the narrowest phone showed only its end.
#[test]
fn the_way_back_to_ones_own_answer_stands_whole_under_it() {
    for size in PHONES {
        let mut rt = runtime_with(scene(crew::suggested_scene), size);
        let (said, change, next) = (rect(&rt, "crew-meet-said"), rect(&rt, "crew-meet-change"), words(&rt, "Then I'd start with these."));
        assert!(keeps_the_margin(said, size.0) && keeps_the_margin(change, size.0), "{size:?}: {said:?} {change:?}");
        assert!(change[1] >= said[1] + said[3] - 0.5 && change[1] + change[3] <= next[1], "{size:?}: {said:?} {change:?} {next:?}");
        assert!((change[0] + change[2] - said[0] - said[2]).abs() < 1.0, "{size:?}: both end at the right");

        // It goes when the hiring begins, and what is under it stays where it is.
        update(&mut rt, |s| s.first_run.crew.running = true);
        assert!(!crate::tests::present(&rt, "crew-meet-change"), "{size:?}");
        assert_eq!(words(&rt, "Then I'd start with these.")[1], next[1], "{size:?}");
    }
}
