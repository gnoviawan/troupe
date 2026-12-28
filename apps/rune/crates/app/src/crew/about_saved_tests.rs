use crate::State;
use crate::crew::about_state::{AboutTab, MemoryPending};
use crate::crew::approval_settings::{RuleChange, SettingsCall};
use crate::crew::initiative_settings::MemberCall;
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
    s.note_about_saved(&Call::Memory(MemoryPending::Read, "mia".into(), 1));
    assert_eq!(s.about_saved(), Some(false), "a read takes nothing away");
}

/// The answer can come after another teammate's page was opened.
#[test]
fn a_change_of_initiative_or_of_a_rule_is_said_only_on_the_page_of_its_member() {
    let mut s = about();
    let look = |member: &str| serde_json::json!({"memberId": member, "looks": [{"id": format!("look-{member}"), "memberId": member}]});
    s.crew_ui.initiative.list.replace(&serde_json::json!({"ideas": [], "members": [look("mia"), look("leo")]}));
    let rule = |id: &str, member: &str| serde_json::from_value(serde_json::json!({"id": id, "memberId": member, "label": "Read the mail"})).expect("a rule");
    s.crew_ui.approval_settings.rules = vec![rule("r-mia", "mia"), rule("r-leo", "leo")];
    let rule = |id: &str| Call::Settings(SettingsCall::Rule(id.into(), RuleChange::Enabled(false)));
    let of_leo = [
        Call::Member(MemberCall::Set("leo".into())),
        Call::Member(MemberCall::Look("look-leo".into())),
        Call::Member(MemberCall::Unmute { member: "leo".into(), topic: "Sales".into() }),
        rule("r-leo"),
        rule("r-gone"),
    ];
    for call in &of_leo {
        s.note_about_saved(call);
        assert_eq!(s.about_saved(), None, "Mia's page is open");
    }
    for call in [Call::Member(MemberCall::Set("mia".into())), Call::Member(MemberCall::Look("look-mia".into())), rule("r-mia")] {
        s.crew_ui.saved = None;
        s.note_about_saved(&call);
        assert_eq!(s.about_saved(), Some(false));
    }
    s.note_about_saved(&rule("r-gone"));
    assert_eq!(s.about_saved(), Some(false), "nobody's change takes nothing away");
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

#[test]
fn the_next_part_stands_as_near_as_any_other_and_holds_still_when_it_is_said() {
    for (size, field_high) in [((1440.0, 1200.0), 160.0..260.0), ((390.0, 1200.0), 90.0..140.0)] {
        let drawn = |saved: bool| {
            let mut s = about();
            if saved {
                super::saved_for_scene(&mut s, "mia", true);
            }
            crate::tests::runtime_with(s, size)
        };
        let of = |rt: &rune::Runtime<State>, key: &str| crate::crew_initiative_tests::rect(rt, key);
        let (before, after) = (drawn(false), drawn(true));
        for rt in [&before, &after] {
            let (field, next) = (of(rt, "crew-about-role"), of(rt, "crew-about-where"));
            assert!((next[1] - field[1] - field[3] - 24.0).abs() < 0.5, "{field:?}, then {next:?}");
            assert!(field_high.contains(&field[3]), "{field:?} at {size:?}");
        }
        let (field, said, next) = (of(&after, "crew-about-role"), of(&after, "crew-about-role-saved"), of(&after, "crew-about-where"));
        assert!(said[1] >= field[1] + field[3] && said[1] + said[3] <= next[1], "between the two: {said:?}");
    }
}
