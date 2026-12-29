//! The sheets, notices and pages of a phone that had kept the form of a desktop: how one ends a
//! question, writes in a sheet, reads a page and presses what stands at its edge.

use rune::{ElementInfo, Runtime};

use crate::crew_rooms_tests::{rect, says, scene, update};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

type Scene = fn(&mut State);

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];

fn settled(open: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(open), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// What is shown whose place in the page has `part`.
fn inside(rt: &Runtime<State>, part: &str) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(part)).collect()
}

/// The words in `part`, each with the size they are set in.
fn sizes(rt: &Runtime<State>, part: &str) -> Vec<(String, f32)> {
    inside(rt, part).into_iter().filter_map(|e| Some((e.text?, e.text_style?.size))).collect()
}

/// The box asked what to change, and what was written there only waited behind the request.
#[test]
fn while_a_request_waits_the_box_promises_nothing_else() {
    let rt = settled(crew::approval_chat_scene, PHONES[0]);
    assert!(says(&rt, "Message Mia") && says(&rt, "Mia needs you first. What you send waits."));
}

#[test]
fn about_a_group_is_as_large_as_about_a_teammate() {
    for size in PHONES {
        let rt = settled(crew::group_about_scene, size);
        for part in ["crew-group-members", "crew-group-rules", "crew-group-brief-section"] {
            let words = sizes(&rt, part);
            assert!(!words.is_empty(), "{size:?}: {part}");
            // The number after a title is a count.
            let small: Vec<_> = words.iter().filter(|(words, size)| *size < 15.0 && words.parse::<u32>().is_err()).collect();
            assert!(small.is_empty(), "{size:?}: {part} has {small:?}");
        }
    }
}
