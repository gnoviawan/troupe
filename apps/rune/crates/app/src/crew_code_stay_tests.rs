//! Crew in Code stays in Code: no control of its pages goes to the Crew workspace unless its words
//! say so, and a page of Crew opened from Code leads back to where it was opened.

use std::collections::BTreeSet;

use model::crew::WorkspaceMode;
use model::workspace::CrewTab;
use rune::{ElementInfo, Runtime};

use crate::crew::about_state::AboutTab;
use crate::crew::code_tabs::Shown;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

type Scene = fn(&mut State);

/// Tall enough that every control of a page is in reach of a press.
const DESKTOP: (f32, f32) = (1440.0, 2600.0);
const PHONE: (f32, f32) = (390.0, 3200.0);
const LEO: &str = "leo";

/// A crew with work in it, one with apps and rules, and one with nobody. Code shows a page of each.
const CREWS: [Scene; 3] = [crew::code_home_scene, crew::code_initiative_scene, crew::code_home_empty_scene];

/// Every page of Crew that Code can show, About being Leo's. A page added to `CrewTab` does not
/// compile here until it has its place, and then the walk below covers it.
fn pages() -> impl Iterator<Item = CrewTab> {
    std::iter::successors(Some(CrewTab::Home), |page| match page {
        CrewTab::Home => Some(CrewTab::Activity),
        CrewTab::Activity => Some(CrewTab::Hire),
        CrewTab::Hire => Some(CrewTab::About { member: LEO.into() }),
        CrewTab::About { .. } => None,
    })
}

fn scene(draw: Scene) -> State {
    let mut s = State::default();
    draw(&mut s);
    s
}

/// What the walk starts from: each page in each crew, About on each of its tabs, and a group.
struct Start {
    crew: Scene,
    page: Option<(CrewTab, AboutTab)>,
}

impl Start {
    fn all() -> Vec<Start> {
        let mut out = Vec::new();
        for crew in CREWS {
            for page in pages() {
                let about = matches!(page, CrewTab::About { .. });
                if about && !scene(crew).crew.members.iter().any(|m| m.id == LEO) {
                    continue;
                }
                let tabs: &[AboutTab] = if about { &AboutTab::ALL[..] } else { &[AboutTab::Job] };
                out.extend(tabs.iter().map(|tab| Start { crew, page: Some((page.clone(), *tab)) }));
            }
        }
        out.push(Start { crew: crew::code_group_scene, page: None });
        out.push(Start { crew: crew::code_group_settings_scene, page: None });
        out
    }

    fn runtime(&self, size: (f32, f32)) -> Runtime<State> {
        let mut s = scene(self.crew);
        if let Some((page, tab)) = &self.page {
            s.show_code_page(page);
            s.select_about_tab(*tab);
            assert_eq!(s.code_crew_in_front(), Some(Shown::Page(page)), "the page opens");
        }
        assert_eq!(s.crew.mode, WorkspaceMode::Code);
        runtime_with(s, size)
    }

    fn name(&self) -> String {
        self.page.as_ref().map_or_else(|| "a group".to_owned(), |(page, tab)| format!("{} {tab:?}", page.tab_id()))
    }
}

/// The controls a press can leave the page with. A choice in a list only sets something.
fn controls(rt: &Runtime<State>) -> Vec<ElementInfo> {
    let choice = ["radio", "option", "switch", "checkbox", "slider", "textbox", "searchbox", "combobox"];
    let pressable = |e: &ElementInfo| {
        let [_, _, w, h] = e.visible;
        e.focusable && !e.exiting && !e.disabled && !e.inert && !choice.contains(&e.role) && w > 1.0 && h > 1.0
    };
    rt.elements().into_iter().filter(pressable).collect()
}

/// Whether a control is on the page and not on what Code has around it on a computer: the rail, the
/// tabs and the tools.
fn on_page(e: &ElementInfo) -> bool {
    pages().any(|page| e.path.contains(&format!("{}-body", page.tab_id()))) || e.path.contains("crew-group-tab-")
}

/// The words of a control, as they are read out or drawn.
fn words(e: &ElementInfo) -> String {
    [&e.accessible_name, &e.label, &e.text].into_iter().flatten().cloned().collect::<Vec<_>>().join(" ")
}

/// Where a control is. The panes get new ids in every runtime.
fn place(e: &ElementInfo) -> String {
    e.path.split('/').map(|part| if part.starts_with("pane-") { "pane" } else { part }).collect::<Vec<_>>().join("/")
}

/// Presses what is at `at`, a [`place`]. False when it is not there.
fn press(rt: &mut Runtime<State>, at: &str) -> bool {
    let Some(e) = controls(rt).into_iter().find(|e| place(e) == at) else { return false };
    let [x, y, w, h] = e.visible;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.2);
    true
}

/// Code is still there, or the control said Crew. One that opens a page there has a way back; one
/// that opens the whole workspace goes to the page that was last open in it.
fn stayed(rt: &Runtime<State>, said: &str, start: &str) -> bool {
    if rt.state.crew.mode == WorkspaceMode::Code {
        return true;
    }
    assert!(said.contains("Crew"), "\"{said}\" on {start} leaves Code without a word");
    assert!(rt.state.page_from_code().is_some() || said.contains("Crew workspace"), "\"{said}\" on {start} has no way back to Code");
    false
}

/// Presses every control of every page, and on a computer every control that the press brought:
/// a menu's rows and a dialog's buttons. Returns the keys that went to the Crew workspace.
fn walk(size: (f32, f32)) -> BTreeSet<String> {
    let mut left = BTreeSet::new();
    let mut pressed = BTreeSet::new();
    for start in Start::all() {
        let name = start.name();
        let first = controls(&start.runtime(size));
        let known: BTreeSet<String> = first.iter().map(place).collect();
        let page: Vec<_> = first.into_iter().filter(|e| size == PHONE || on_page(e)).collect();
        assert!(!page.is_empty(), "{name} has controls");
        for e in page {
            // What stands over every tab of About is pressed once.
            if !pressed.insert(place(&e)) {
                continue;
            }
            let mut rt = start.runtime(size);
            let front = rt.state.code_crew_in_front().map(|shown| format!("{shown:?}"));
            assert!(press(&mut rt, &place(&e)), "{} on {name}", e.path);
            if !stayed(&rt, &words(&e), &name) {
                left.insert(e.key.clone().unwrap_or_default());
                continue;
            }
            let moved = rt.state.code_crew_in_front().map(|shown| format!("{shown:?}")) != front;
            if size == PHONE || moved {
                continue;
            }
            for then in controls(&rt).into_iter().filter(|then| !known.contains(&place(then))) {
                if !pressed.insert(place(&then)) {
                    continue;
                }
                let mut rt = start.runtime(size);
                press(&mut rt, &place(&e));
                if press(&mut rt, &place(&then)) && !stayed(&rt, &words(&then), &name) {
                    left.insert(then.key.clone().unwrap_or_default());
                }
            }
        }
    }
    left
}

#[test]
fn no_control_of_crews_pages_leaves_code_unless_its_words_say_crew() {
    let left = walk(DESKTOP);
    for key in ["crew-own-all", "code-crew-settings"] {
        assert!(left.contains(key), "the walk reaches {key}: {left:?}");
    }
}

#[test]
fn no_control_of_crews_pages_on_a_phone_leaves_code_unless_its_words_say_crew() {
    let left = walk(PHONE);
    assert!(left.contains("crew-own-all"), "the walk reaches it: {left:?}");
}

#[test]
fn an_app_added_from_code_leads_back_to_the_teammates_abilities_there() {
    for (size, back, other) in [((1440.0, 900.0), "crew-apps-back", "crew-phone-back"), ((390.0, 844.0), "crew-phone-back", "crew-apps-back")] {
        let mut rt = runtime_with(scene(crew::apps_from_code_scene), size);
        assert!(present(&rt, back) && !present(&rt, other), "one way back at {size:?}");
        assert!(rt.state.in_crew() && rt.state.crew_apps_open());
        tap_settled(&mut rt, back);
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code, "{size:?}");
        let about = CrewTab::About { member: LEO.into() };
        assert_eq!(rt.state.code_crew_in_front(), Some(Shown::Page(&about)), "{size:?}");
        assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Abilities);
    }

    // Opened inside Crew it stays there.
    let mut s = scene(crew::apps_scene);
    s.open_crew_apps(Some(LEO));
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap_settled(&mut rt, "crew-apps-back");
    assert!(rt.state.in_crew() && rt.state.crew_ui.about);
}
