//! A new draft of a message the person knows: which words are new is seen, heard and told, in every
//! place that has the card, and the text itself stays the one that goes out.

use model::crew_requests::Changed;
use rune::{ElementInfo, Runtime};
use ui::paint::contrast;

use super::{ground, spans};
use crate::crew::approval_marks_scenes::{self as scenes, NOW};
use crate::crew_rooms_tests::{rect, rest, says};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const LINE: &str = "crew-approval-changed-perm-mia";
const TEXT: &str = "crew-approval-preview-perm-mia";
const MORE: &str = "crew-approval-more-perm-mia";

fn drawn(scene: impl Fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = runtime_with(s, size);
    rest(&mut rt);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn line(rt: &Runtime<State>) -> Option<String> {
    element(rt, LINE).text
}

/// What a screen reader gets of the words on screen.
fn heard(rt: &Runtime<State>) -> String {
    let tree = rt.accessibility_tree();
    let parts = tree.nodes.iter().flat_map(|(_, node)| [node.label(), node.value()]);
    parts.flatten().collect::<Vec<_>>().join("\n")
}

/// The words on the button that unfolds the text.
fn more(rt: &Runtime<State>) -> String {
    let button = element(rt, MORE);
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.starts_with(&button.path)).find_map(|e| e.text).unwrap_or_default()
}

#[test]
fn the_line_stands_over_the_text_in_every_place_of_the_card() {
    let places: [(fn(&mut State), &str, &str); 4] = [
        (scenes::marks_scene, "perm-mia", "Changed since you looked: 4 words."),
        (scenes::code_scene, "perm-mia", "Changed since you looked: 4 words."),
        (scenes::group_scene, "perm-raka", "Changed since you looked: 2 words."),
        (scenes::today_scene, "perm-raka", "Changed since you looked: 2 words."),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, id, words) in places {
            let rt = drawn(scene, size);
            let line = element(&rt, &format!("crew-approval-changed-{id}"));
            assert_eq!(line.text.as_deref(), Some(words), "{id} at {size:?}");
            let letter = rect(&rt, &format!("crew-approval-letter-{id}"));
            assert!(line.rect[1] + line.rect[3] <= letter[1], "{id} at {size:?}: the line is over the text");
        }
    }
}

#[test]
fn what_is_new_is_said_for_each_kind_of_change() {
    for (scene, words) in [
        (scenes::gone_scene as fn(&mut State), "Changed since you looked: 2 words are gone."),
        (scenes::new_scene, "This is a new text."),
        (scenes::same_scene, "The same words as before."),
    ] {
        let rt = drawn(scene, DESKTOP);
        assert_eq!(line(&rt).as_deref(), Some(words));
        assert!(!heard(&rt).contains("new: "), "nothing in the text is marked: {words}");
    }
    assert!(says(&drawn(scenes::same_scene, DESKTOP), "Something besides the words is new."));
}

#[test]
fn a_new_word_has_a_ground_and_a_line_and_no_other_word_has() {
    let t = theme::tokens("termul", true);
    let mut s = State::default();
    scenes::marks_scene(&mut s);
    let Some(Changed::Words(new)) = s.crew_ui.approvals.changed("perm-mia") else { panic!("four words are new") };
    let spans = spans(t, &new.marks);
    let marked: Vec<&str> = spans.iter().map(|span| &NOW[span.start as usize..span.end as usize]).collect();
    assert_eq!(marked, ["Friday morning.", "two orders."]);
    assert!(spans.iter().all(|span| span.bg.is_some() && span.underline.is_some()));
}

/// The colours as they are put over each other: in sRGB, as the window does it.
#[test]
fn new_words_read_better_than_the_others_in_every_theme() {
    let bytes = |color: rune::Color| {
        let hex = color.hex();
        [1, 3, 5].map(|at| f32::from(u8::from_str_radix(&hex[at..at + 2], 16).expect("two digits")))
    };
    for t in theme::all() {
        let c = &t.colors;
        let top = ground(t);
        let (over, under) = (bytes(top.alpha(1.0)), bytes(c.muted));
        let [r, g, b] = [0, 1, 2].map(|at| (over[at] * top.a + under[at] * (1.0 - top.a)).round() as u8);
        let marked = contrast(c.foreground, rune::Color::srgb_u8(r, g, b));
        let others = contrast(c.secondary_foreground, c.muted);
        assert!(marked >= others, "{}: {marked} and {others}", t.name);
    }
}

#[test]
fn a_screen_reader_hears_what_is_new_and_a_copy_is_the_text_alone() {
    let mut rt = drawn(scenes::marks_scene, DESKTOP);
    let heard = heard(&rt);
    for words in ["Changed since you looked: 4 words.", "new: Friday morning.", "new: two orders."] {
        assert!(heard.contains(words), "{words}");
    }
    assert_eq!(element(&rt, TEXT).text.as_deref(), Some(NOW));
    rt.update(|_, tx| tx.select_all_text(TEXT));
    rt.frame(0.0);
    assert_eq!(rt.selected_text().as_deref(), Some(NOW));
}

#[test]
fn edit_opens_the_plain_text() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::marks_scene, size);
        tap(&mut rt, "crew-approval-edit-perm-mia");
        assert_eq!(rt.state.crew_ui.approval.edits["perm-mia"].text, NOW);
        assert!(!present(&rt, LINE), "nothing is told of a text that is being changed");
    }
}

#[test]
fn a_folded_text_says_that_new_words_are_further_down() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::long_scene, size);
        assert_eq!(line(&rt).as_deref(), Some("Changed since you looked: 3 words."));
        assert_eq!(more(&rt), "Show more · new words", "at {size:?}");
        tap(&mut rt, MORE);
        rest(&mut rt);
        assert_eq!(more(&rt), "Show less");

        let letter = scenes::LETTER;
        let at_the_top = |s: &mut State| scenes::reply(s, &letter.replace("dua hari", "tiga hari"), letter, |_| {});
        assert_eq!(more(&drawn(at_the_top, size)), "Show more", "all that is new shows at {size:?}");
        assert_eq!(more(&drawn(crew::approval_long_scene, size)), "Show more");
    }
}

#[test]
fn what_looks_wrong_stays_over_the_buttons_and_the_louder_one() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(scenes::check_scene, size);
        let bottom = |key: &str| rect(&rt, key)[1] + rect(&rt, key)[3];
        assert!(bottom("crew-approval-letter-perm-mia") <= rect(&rt, "crew-approval-checks-perm-mia")[1]);
        assert!(bottom("crew-approval-checks-perm-mia") <= rect(&rt, "crew-approval-send-perm-mia")[1]);
        assert_eq!(line(&rt).as_deref(), Some("Changed since you looked: 2 words."));
        assert!(says(&rt, "Something besides the words is new too."));
        let warns = element(&rt, "crew-approval-check-0-perm-mia").text_color;
        assert!(warns.is_some() && element(&rt, LINE).text_color != warns);
    }
}

#[test]
fn a_request_without_an_earlier_text_has_the_card_it_always_had() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::approval_chat_scene, size);
        assert!(present(&rt, TEXT) && !present(&rt, LINE));
        assert!(!present(&rt, "crew-approval-also-new-perm-mia"));
        assert!(!heard(&rt).contains("new: "));
    }
}
