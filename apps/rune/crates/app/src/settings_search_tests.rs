use rune::{Runtime, TextEdit};

use crate::State;
use crate::tests::{present, runtime_at, tap};

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

fn settle(rt: &mut Runtime<State>, from: f64) {
    for n in 0..20 {
        rt.frame(from + f64::from(n) * 0.05);
    }
}

fn query(rt: &mut Runtime<State>, words: &str) {
    let words = words.to_owned();
    rt.update_if(move |s, _| {
        s.settings_ui.search = TextEdit::new(&words);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// The keys of the elements under the first element keyed `key`.
fn under(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let els = rt.elements();
    let Some(parent) = els
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
    else {
        return Vec::new();
    };
    let prefix = format!("{}/", parent.path);
    els.iter()
        .filter(|e| !e.exiting && e.path.starts_with(&prefix))
        .filter_map(|e| e.key.clone())
        .collect()
}

fn open_app(rt: &mut Runtime<State>) {
    tap(rt, "rail-settings");
    assert!(present(rt, "settings-page-preferences"));
}

#[test]
fn a_query_lists_its_results_with_a_count_in_place_of_the_pages() {
    let mut rt = desktop();
    open_app(&mut rt);
    assert!(present(&rt, "page-terminal"));
    query(&mut rt, "scrollback");
    assert!(
        !present(&rt, "page-terminal"),
        "the pages give way to the results"
    );
    assert!(shows(&rt, "1 result"));
    assert!(shows(&rt, "Scrollback"));
    assert!(
        shows(&rt, "Terminal · Terminal"),
        "the result names its group and page"
    );
    query(&mut rt, "font");
    let count = texts(&rt)
        .into_iter()
        .find(|t| t.ends_with(" results"))
        .expect("a count");
    let rows = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("settings-result-"))
        })
        .count();
    assert_eq!(count, format!("{rows} results"));
}

#[test]
fn no_match_says_so_and_clear_search_brings_the_pages_back() {
    let mut rt = desktop();
    open_app(&mut rt);
    query(&mut rt, "  zzqx ");
    assert!(shows(&rt, "No settings match \"zzqx\"."));
    assert!(!present(&rt, "settings-search-count"));
    tap(&mut rt, "settings-search-empty-clear");
    assert_eq!(rt.state.settings_ui.search.text, "");
    assert!(present(&rt, "page-terminal"));
    assert!(
        !present(&rt, "settings-search-clear"),
        "an empty field has no Clear search"
    );
}

#[test]
fn the_fields_clear_button_empties_the_query() {
    let mut rt = desktop();
    open_app(&mut rt);
    query(&mut rt, "theme");
    tap(&mut rt, "settings-search-clear");
    assert_eq!(rt.state.settings_ui.search.text, "");
    assert!(present(&rt, "page-about"));
}

#[test]
fn a_result_opens_its_page_and_marks_its_row_for_two_seconds() {
    let mut rt = desktop();
    open_app(&mut rt);
    query(&mut rt, "notify when a terminal");
    tap(&mut rt, "settings-result-0");
    assert_eq!(rt.state.settings_page().id, "preferences");
    assert!(
        under(&rt, "notify-terminal-idle").contains(&"settings-target".to_owned()),
        "the row is marked"
    );
    assert!(
        !under(&rt, "notify-turn-finished").contains(&"settings-target".to_owned()),
        "only that row"
    );
    assert_eq!(
        rt.state.settings_ui.search.text, "notify when a terminal",
        "the results stay"
    );
    // The test runtime runs no poll: step the clock and the tick as `poll` does.
    let at = |rt: &mut Runtime<State>, now: f64| {
        rt.update_if(move |s, _| {
            s.now = now;
            s.settings_target_tick(now).0
        });
        rt.frame(0.048);
    };
    let until = rt.state.settings_ui.target.expect("a mark").1;
    assert_eq!(
        rt.state.settings_target_tick(until - 1.0),
        (false, Some(until)),
        "the tick asks to wake when it ends"
    );
    at(&mut rt, until - 0.5);
    assert!(present(&rt, "settings-target"));
    at(&mut rt, until);
    assert!(
        !present(&rt, "settings-target"),
        "the mark goes after two seconds"
    );
    assert_eq!(rt.state.settings_ui.target, None);
}

#[test]
fn a_result_scrolls_its_row_into_view() {
    let mut rt = runtime_at((1280.0, 420.0));
    open_app(&mut rt);
    query(&mut rt, "reset all settings");
    tap(&mut rt, "settings-result-0");
    settle(&mut rt, 0.1);
    assert_eq!(rt.state.settings_page().id, "about");
    let [_, vy, _, vh] = rect(&rt, "settings-page-scroll");
    let [_, ry, _, rh] = rect(&rt, "reset-settings");
    assert!(
        ry >= vy && ry + rh <= vy + vh + 0.5,
        "row {ry}+{rh} in viewport {vy}+{vh}"
    );
}

#[test]
fn a_row_inside_a_closed_disclosure_opens_it_first() {
    let mut rt = desktop();
    open_app(&mut rt);
    assert!(!rt.state.settings_ui.open.contains(&"terminal-advanced"));
    query(&mut rt, "scrollback");
    tap(&mut rt, "settings-result-0");
    assert_eq!(rt.state.settings_page().id, "terminal");
    assert!(rt.state.settings_ui.open.contains(&"terminal-advanced"));
    assert!(under(&rt, "terminal-scrollback").contains(&"settings-target".to_owned()));
}

#[test]
fn project_settings_search_their_own_index() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.open_project_settings(Some("p-a"), Some("env-vars"));
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    query(&mut rt, "root directory");
    assert!(shows(&rt, "Root directory"));
    assert!(shows(&rt, "Project · General"));
    assert!(!shows(&rt, "Scrollback"));
    tap(&mut rt, "settings-result-0");
    assert_eq!(rt.state.project_ui.page, Some("general"));
    assert!(under(&rt, "project-root-row").contains(&"settings-target".to_owned()));
    query(&mut rt, "scrollback");
    assert!(
        shows(&rt, "No settings match \"scrollback\"."),
        "App Preferences rows are not in it"
    );
}

#[test]
fn a_phone_lists_results_in_the_strip_without_a_count() {
    let mut rt = runtime_at((390.0, 844.0));
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    rt.frame(0.016);
    query(&mut rt, "theme");
    assert!(present(&rt, "settings-result-0"));
    assert!(!present(&rt, "settings-search-count"));
    assert!(!present(&rt, "page-terminal"));
}

#[test]
fn return_opens_the_focused_result() {
    let mut rt = desktop();
    open_app(&mut rt);
    query(&mut rt, "scrollback");
    rt.update(|_, tx| tx.focus("settings-result-0", true));
    rt.frame(0.048);
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(0.064);
    rt.frame(0.08);
    assert_eq!(
        rt.state.settings_page().id,
        "terminal",
        "Return presses the result as a click does"
    );
}
