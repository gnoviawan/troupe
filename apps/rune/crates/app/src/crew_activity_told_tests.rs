//! What Activity tells beside requests and runs: notes, skills, another AI and a limit, with the place
//! each row opens, and what a group keeps to itself.

use client::ws::Command;
use model::crew::CrewPage;
use model::crew_activity::Filter;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::crew::about_state::AboutTab;
use crate::crew_groups_tests::{live, says, tells, update};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1200.0);
/// As wide as a phone, and high enough for every row.
const PHONE: (f32, f32) = (390.0, 1600.0);

fn drawn(size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(crew::activity_told_scene), size)
}

/// Where the user is: on the page of a teammate or a group, and in which tab of About.
fn place(s: &State) -> (String, Option<AboutTab>) {
    let id = match &s.crew.crew_page {
        CrewPage::Member { id } | CrewPage::Group { id } => id.clone(),
        page => format!("{page:?}"),
    };
    (id, s.about_member_id().map(|_| s.crew_ui.about_tab))
}

#[test]
fn every_kind_has_a_row_that_leads_to_where_it_happened_or_stands() {
    let rows = [
        ("n1", "Leo remembered 3 things", "leo", None),
        ("n4", "Nina remembered: “The market stall is closed in January”", "nina", None),
        ("n5", "Raka remembered: “We roast on Thursday”", "shop-team", None),
        ("s1", "Bima learned “Monthly invoices”", "bima", None),
        ("s2", "Raka got “Monthly invoices” from Bima", "raka", Some(AboutTab::Abilities)),
        ("crew-leo", "Leo goes on with ChatGPT", "leo", Some(AboutTab::Brain)),
        ("crew-mia-limit", "Mia stopped: Claude's limit is reached", "mia", None),
    ];
    for size in [DESKTOP, PHONE] {
        for (id, title, page, tab) in rows {
            let mut rt = drawn(size);
            assert!(says(&rt, title), "{id} at {size:?}");
            tap(&mut rt, &format!("crew-activity-open-{id}"));
            assert_eq!(place(&rt.state), (page.to_owned(), tab), "{id} at {size:?}");
        }
    }
}

#[test]
fn the_second_line_says_what_the_first_leaves_out() {
    let rt = drawn(DESKTOP);
    assert!(says(&rt, "“Pak Budi pays on the 25th”, “Kopi Senja wants the invoice as a PDF”, “Never write to Bu Sari on a Sunday”"));
    assert!(says(&rt, "Taken back") && says(&rt, "Shop team") && says(&rt, "Leo thought with Claude before"));
    assert!(tells(&rt, "Mia goes on tomorrow"));
}

/// The chat it was learned in is gone, so the row leads to what stands now.
#[test]
fn a_row_without_its_answer_opens_about() {
    for (id, page, tab) in [("n6", "bima", AboutTab::Memory), ("s1", "bima", AboutTab::Abilities)] {
        let mut s = live(crew::activity_told_scene);
        for member in s.crew.members.iter_mut().filter(|m| m.id == "bima") {
            member.chat_id = None;
        }
        let mut rt = runtime_with(s, DESKTOP);
        tap(&mut rt, &format!("crew-activity-open-{id}"));
        assert_eq!(place(&rt.state), (page.to_owned(), Some(tab)), "{id}");
    }
}

/// Raka learned it in Shop team. Once that group keeps to itself, the list of everything does not
/// tell, whether the host names the group on the note or only the setting on the group.
#[test]
fn what_a_group_keeps_to_itself_is_not_listed() {
    let mut rt = drawn(DESKTOP);
    assert!(present(&rt, "crew-activity-n5") && present(&rt, "crew-activity-s1"));
    update(&mut rt, |s| {
        let group = s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("Shop team");
        group.rest.insert("keepsToItself".to_owned(), Value::Bool(true));
    });
    rt.frame(0.016);
    assert!(!present(&rt, "crew-activity-n5") && !tells(&rt, "We roast on Thursday"), "the group says it");
    assert!(present(&rt, "crew-activity-n1"), "what was said elsewhere stays");

    let mut s = live(crew::activity_told_scene);
    let from = json!({"by": "member", "at": crate::ids::now_ms() as i64, "chatId": "shop-raka", "turnId": "crew-t-raka", "place": {"kind": "group", "id": "gone"}});
    let kept = crew::remembered_change("k1", 1, "", "", &json!({"from": from, "onlyIn": ["gone"]}));
    s.crew_remembered_watched(&json!({"changes": [kept]}), false);
    let learned = crew::skill_change("k2", "", "", &json!({"from": from}));
    let skill = json!({"id": "invoices", "rev": 1, "name": "Monthly invoices", "when": "", "on": true, "from": from,
        "onlyIn": "gone", "uses": 0, "fileChanged": false, "path": "skills/invoices"});
    s.crew_skills_watched(&crew::skills_known(&[skill], &[learned], &json!({})));
    assert_eq!((s.crew_ui.remembered.list.all().len(), s.crew_ui.skills.list.changes().len()), (1, 1));
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-activity-k1") && !present(&rt, "crew-activity-k2"), "the note and the skill say it");
}

#[test]
fn the_search_and_the_filters_take_these_rows_too() {
    let words = |words: &str| {
        let mut s = live(crew::activity_told_scene);
        s.crew_ui.feeds.activity.search = rune::TextEdit::new(words);
        runtime_with(s, DESKTOP)
    };
    let rt = words("bu sari");
    assert!(present(&rt, "crew-activity-n1") && !present(&rt, "crew-activity-n4"), "a note its row names in the second line");
    let rt = words("chatgpt");
    assert!(present(&rt, "crew-activity-crew-leo") && !present(&rt, "crew-activity-n1"));

    let mut s = live(crew::activity_told_scene);
    s.crew_ui.feeds.filter = Filter::Failed;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-activity-crew-mia-limit") && !present(&rt, "crew-activity-crew-leo") && !present(&rt, "crew-activity-n1"));

    let mut s = live(crew::activity_told_scene);
    s.crew_ui.feeds.member = Some("leo".into());
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-activity-n1") && present(&rt, "crew-activity-crew-leo") && !present(&rt, "crew-activity-s1"));
}

/// A chat nobody opened on this device has no time to stand at.
#[test]
fn a_limit_shows_only_where_the_chat_was_read() {
    let mut rt = drawn(DESKTOP);
    assert!(present(&rt, "crew-activity-crew-mia-limit"));
    update(&mut rt, |s| {
        s.session.chat.loaded.remove("crew-mia");
    });
    rt.frame(0.016);
    assert!(!present(&rt, "crew-activity-crew-mia-limit"));
}

#[test]
fn activity_asks_for_the_notes_and_the_skills_once() {
    let asked = |s: &State, name: &str| {
        let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == name);
        s.session.sync.sent.iter().filter(asks).count()
    };
    for scene in [crew::activity_scene as fn(&mut State), crew::code_activity_scene] {
        let mut s = live(scene);
        s.crew.loaded = true;
        for _ in 0..2 {
            s.crew_remembered_tick();
            s.crew_skills_tick();
        }
        assert_eq!((asked(&s, "remembered"), asked(&s, "skills")), (1, 1));
    }
}
