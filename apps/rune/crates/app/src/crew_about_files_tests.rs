//! What a teammate made, as About shows it: how much there is, what each file is, and what a press on
//! it and on its "⋯" does.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use rune::Runtime;
use troupe_protocol::ws::WsRequestType;

use crate::composer::Host;
use crate::crew_initiative_tests::rect;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1600.0);
const PHONE: (f32, f32) = (390.0, 2000.0);
/// The newest file, by name first of those of today.
const NEWEST: &str = "Customers who asked for wholesale prices in December.csv";
const MENU: &str = "crew-memory-file-menu-0";

fn memory() -> State {
    let mut s = State::default();
    crew::about_memory_scene(&mut s);
    // Known while the chat opens too.
    for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
        mia.chat_id = Some("crew-mia".into());
    }
    s
}

/// The same on the computer that has the files.
fn at_the_computer() -> State {
    crate::explorer_host_tests::install_openers();
    let mut s = memory();
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The row of the file or the folder called `name`.
fn row_of(rt: &Runtime<State>, name: &str) -> String {
    let all = rt.elements();
    let more = all.iter().find(|e| !e.exiting && e.label.as_deref() == Some(&*format!("More for {name}")));
    let key = more.and_then(|e| e.key.clone()).unwrap_or_else(|| panic!("no {name}"));
    key.replace("crew-memory-made-more-", "crew-memory-made-")
}

fn presses(rt: &Runtime<State>, name: &str) -> bool {
    let key = row_of(rt, name);
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(&*key) && e.role == "button")
}

/// What is in the box of Mia's chat, or waits for the draft that is read first.
fn in_the_box(s: &State) -> String {
    let host = Host::Chat("crew-mia".into());
    let typed = s.draft(&host).map(|draft| draft.edit.text.clone()).unwrap_or_default();
    let waits = s.session.composer.saved.by_host.get(&host).and_then(|saved| saved.add.clone()).unwrap_or_default();
    format!("{typed}{waits}")
}

#[test]
fn the_folder_says_how_much_is_in_it() {
    for size in [DESKTOP, PHONE] {
        assert!(says(&runtime_with(memory(), size), "6"), "five files and a folder, at {size:?}");
        let mut s = State::default();
        crew::about_memory_empty_scene(&mut s);
        assert!(!says(&runtime_with(s, size), "0"), "{size:?}");
    }
}

#[test]
fn what_cannot_be_opened_from_here_says_why_and_is_no_button() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(memory(), size);
        for name in [NEWEST, "December invoices.pdf", "Reply templates.md", "Storefront.png"] {
            assert!(presses(&rt, name), "{name} at {size:?}");
        }
        assert!(!presses(&rt, "Price list.xlsx") && !presses(&rt, "Photos"), "{size:?}");
        assert!(says(&rt, "Changed yesterday · Troupe can't show this kind of file"), "{size:?}");
        let why = |e: &rune::ElementInfo| e.text.as_deref().is_some_and(|text| text.ends_with(" · opens only in the app on your computer"));
        assert!(rt.elements().iter().any(why), "{size:?}");
    }
    let rt = runtime_with(at_the_computer(), DESKTOP);
    assert!(presses(&rt, "Price list.xlsx") && presses(&rt, "Photos"), "the computer has an app for them");
}

#[test]
fn a_press_on_a_file_opens_it_in_code() {
    let mut rt = runtime_with(memory(), DESKTOP);
    let row = row_of(&rt, "Reply templates.md");
    tap(&mut rt, &row);
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
}

#[test]
fn asking_about_a_file_puts_its_name_in_the_box_and_sends_nothing() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(memory(), size);
        tap_settled(&mut rt, "crew-memory-made-more-0");
        assert!(says(&rt, "Ask Mia about it") && !says(&rt, "Delete"), "{size:?}");
        assert!(rt.state.crew_ui.about, "the \u{22ef} is not the row");
        tap_settled(&mut rt, &format!("{MENU}-item0"));
        let s = &rt.state;
        assert!(!s.crew_ui.about && !s.overlays.is_open(MENU));
        assert_eq!(s.crew.crew_page, CrewPage::Member { id: "mia".into() });
        let words = format!("About \u{201c}{NEWEST}\u{201d}: ");
        assert_eq!(in_the_box(s), words, "{size:?}");
        let sends = |c: &Command| matches!(c, Command::Call { kind: WsRequestType::SendPrompt, .. });
        assert!(!s.session.sync.sent.iter().any(sends), "nothing goes out by itself");

        // Asked again, it stands there once.
        rt.update(|s, _| {
            s.open_crew_about("mia");
            s.select_about_tab(crate::crew::about_state::AboutTab::Memory);
        });
        rt.settle_all();
        rt.frame(0.016);
        tap_settled(&mut rt, "crew-memory-made-more-0");
        tap_settled(&mut rt, &format!("{MENU}-item0"));
        assert_eq!(in_the_box(&rt.state), words, "{size:?}");
    }
}

#[test]
fn only_the_computer_itself_shows_a_file_in_its_folder() {
    let shown = "crew-memory-file-menu-0-item1";
    let mut rt = runtime_with(at_the_computer(), DESKTOP);
    tap_settled(&mut rt, "crew-memory-made-more-0");
    assert!(present(&rt, shown));
    let mut rt = runtime_with(memory(), DESKTOP);
    tap_settled(&mut rt, "crew-memory-made-more-0");
    assert!(present(&rt, &format!("{MENU}-item0")) && !present(&rt, shown));
}

#[test]
fn every_row_ends_in_the_same_place() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(memory(), size);
        let side = if size == PHONE { 44.0 } else { 24.0 };
        let (job, spare) = (rect(&rt, "crew-memory-file-role"), rect(&rt, "no-more"));
        assert_eq!(spare[2], side, "{size:?}");
        for n in 0..6 {
            let (row, more) = (rect(&rt, &format!("crew-memory-made-{n}")), rect(&rt, &format!("crew-memory-made-more-{n}")));
            assert_eq!((row[0], row[2]), (job[0], job[2]));
            // With a pointer it is reached past its drawing, the same on both sides.
            assert!((more[0] + more[2] / 2.0 - spare[0] - side / 2.0).abs() < 0.6, "{more:?} over {spare:?}");
        }
    }
}
