//! What the sheet of a skill says of its state: switched off, a request that got lost, a suggestion that
//! closed while its words were being changed, and what a device that may only look sees of all that.

use serde_json::json;

use crate::crew::{skill_frame as frame, skill_invoices as invoices, skill_late as late};
use crate::crew_groups_tests::{says, tells};
use crate::crew_skill_sheet_tests::{drawn, rect, update};
use crate::tests::present;
use crate::crew;

const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const OFF: &str = "Switched off, so Bima doesn't use it.";

#[test]
fn a_skill_that_is_off_says_so_before_anything_else() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_sheet_off_scene, size);
        assert!(says(&rt, OFF));
        assert!(rect(&rt, "crew-skill-off")[1] < rect(&rt, "crew-skill-name")[1]);
        update(&mut rt, |s| s.crew_skills_watched(&frame(&[late(&json!({"on": true}))["skill"].clone()], &[])));
        assert!(!says(&rt, OFF), "it goes when the switch moves");
    }
    assert!(!present(&drawn(crew::skill_sheet_scene, DESKTOP), "crew-skill-off"));
}

/// After the computer lost its record it made the skills anew from their files, every one of them off.
#[test]
fn nobody_is_said_to_follow_a_skill_that_is_off() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    assert!(says(&rt, "Bima still follows the words below. The file says this now:"));
    let off = invoices(&json!({"fileChanged": true, "on": false}));
    update(&mut rt, |s| s.crew_skills_watched(&frame(&[off], &[])));
    assert!(says(&rt, "The skill still has the words below. The file says this now:") && says(&rt, OFF));
    assert!(!tells(&rt, "still follows"));
}
