use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::members::Call;

fn about() -> State {
    let mut s = State::default();
    crate::crew::about_scene(&mut s);
    s.now = 10.0;
    s
}

#[test]
fn a_change_is_said_to_be_saved_for_two_seconds() {
    let mut s = about();
    s.note_about_saved(&Call::Save { id: "mia".into(), editor: false });
    assert_eq!(s.about_saved(), Some(false));
    s.now = 11.9;
    assert!(!s.about_saved_tick());
    assert_eq!(s.about_saved(), Some(false));
    s.now = 12.0;
    assert!(s.about_saved_tick(), "the page is drawn again without it");
    assert_eq!(s.about_saved(), None);
}

#[test]
fn another_members_change_and_a_read_say_nothing_here() {
    let mut s = about();
    s.note_about_saved(&Call::Save { id: "leo".into(), editor: false });
    assert_eq!(s.about_saved(), None);
    s.note_about_saved(&Call::Save { id: "mia".into(), editor: false });
    s.note_about_saved(&Call::MemoryRead("mia".into(), 1));
    assert_eq!(s.about_saved(), Some(false), "a read takes nothing away");
}

#[test]
fn the_job_says_it_under_its_field_and_on_another_tab_in_the_bar() {
    let mut s = about();
    s.note_about_saved(&Call::Role { id: "mia".into(), role: "Answers customers".into() });
    let shown = |s: State| {
        let rt = crate::tests::runtime_with(s, (1440.0, 900.0));
        ["crew-about-role-saved", "crew-about-saved"].map(|key| crate::tests::present(&rt, key))
    };
    assert_eq!(shown(s), [true, false]);
    let mut s = about();
    s.note_about_saved(&Call::Role { id: "mia".into(), role: "Answers customers".into() });
    s.select_about_tab(AboutTab::Brain);
    assert_eq!(shown(s), [false, true]);
}
