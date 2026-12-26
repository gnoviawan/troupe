//! The row under the launcher's composer: where the chat runs, picked with the keyboard, the
//! pointer or a finger, in a wide window and in a narrow split pane.

use std::rc::Rc;

use rune::{El, ElementInfo, Env, Key, Runtime, col};

use super::foot::{ComputerChoice, Foot, Mode, RepoChoice, StripMenu, Workspace, WorkspaceAct, working_copy};
use super::foot_fit::Row;

struct App {
    w: Workspace,
    branch: Option<&'static str>,
    width: f32,
    phone: bool,
    acts: Vec<WorkspaceAct>,
}

fn git() -> Workspace {
    Workspace { is_git_repo: true, ..Workspace::default() }
}

fn view(s: &App, _: &mut rune::Cx<App>) -> El {
    let t = theme::tokens("termul", true);
    let foot = Foot::Launcher { branch: s.branch.map(Into::into), workspace: Some(s.w.clone()) };
    let on: super::foot::OnWorkspace<App> = Rc::new(|s: &mut App, act| {
        if let WorkspaceAct::Open(menu) = act {
            s.w.open = menu;
        }
        s.acts.push(act);
    });
    let mut layer = Vec::new();
    let copy = working_copy(t, "c", &foot, false, s.phone, false, &on);
    let fit = Row { place: copy.line(), status: copy.status(), ..Row::default() }.fit(Some(s.width));
    let (picks, place) = copy.draw(&fit.place, fit.short_status, &mut layer);
    let row = rune::row().w_full().gap(super::foot::GAP).items_center().children(picks.items).children(place.items);
    // A split pane clips what it holds.
    crate::overlay::root(col().child(col().key("pane").w(s.width).h(60.0).clip_x().child(row)), layer)
}

fn draw(w: Workspace) -> Runtime<App> {
    draw_at(App { w, branch: Some("dev"), width: 680.0, phone: false, acts: Vec::new() })
}

fn draw_at(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, (800.0, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn find(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
    settle(rt);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = find(rt, key).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

fn computers() -> Workspace {
    let computer = |id: &str, status: &str, online| ComputerChoice { id: id.into(), label: id.into(), status: status.into(), online };
    Workspace { computers: vec![computer("build-box", "Online · Same Wi-Fi", true), computer("studio-mac", "Offline", false)], ..git() }
}

#[test]
fn return_and_space_both_open_a_picker_and_an_arrow_and_return_pick_from_it() {
    for key in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = draw(git());
        press(&mut rt, Key::Tab);
        press(&mut rt, key.clone());
        assert_eq!(rt.state.w.open, Some(StripMenu::Workspace), "{key:?}");
    }
    let mut rt = draw(git());
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    assert!(rt.state.acts.contains(&WorkspaceAct::Mode(Mode::New)), "{:?}", rt.state.acts);
}

#[test]
fn escape_closes_a_picker() {
    let mut rt = draw(Workspace { open: Some(StripMenu::Workspace), ..git() });
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.w.open, None);
}

#[test]
fn a_menu_outgrows_the_narrow_pane_it_opens_from() {
    let mut rt = draw_at(App { w: git(), branch: Some("dev"), width: 200.0, phone: false, acts: Vec::new() });
    tap(&mut rt, "c-workspace");
    let menu = find(&rt, "c-workspace-menu-menu");
    assert_eq!(menu.rect[2], 300.0);
    // The row lies under the pane's edge, where a clipped menu takes no press.
    tap(&mut rt, "c-workspace-menu-item2");
    assert!(rt.state.acts.contains(&WorkspaceAct::Mode(Mode::New)), "{:?}", rt.state.acts);
}

#[test]
fn every_chip_stays_inside_a_narrow_pane() {
    let w = Workspace { mode: Mode::New, base: Some("a-very-long-release-branch-name".into()), current_computer_label: "This computer".into(), ..computers() };
    let rt = draw_at(App { w, branch: None, width: 320.0, phone: false, acts: Vec::new() });
    let chips = ["c-computer", "c-workspace", "c-base"].map(|k| find(&rt, k).rect);
    assert!(chips.windows(2).all(|w| w[0][0] + w[0][2] <= w[1][0]), "{chips:?}");
    assert!(chips[2][0] + chips[2][2] <= 320.0, "{chips:?}");
}

#[test]
fn a_choice_that_is_off_says_why_and_takes_no_press() {
    let why = "No worktrees yet";
    let mut rt = draw(Workspace { open: Some(StripMenu::Workspace), existing_reason: Some(why.into()), ..git() });
    assert!(texts(&rt).iter().any(|t| t == why), "{:?}", texts(&rt));
    assert_eq!(find(&rt, "c-workspace-menu-item1").opacity, 1.0, "only its name fades, so the reason stays legible");
    tap(&mut rt, "c-workspace-menu-item1");
    assert_eq!(rt.state.acts, []);
}

#[test]
fn a_computer_shows_its_status_beside_its_name_and_an_offline_one_is_off() {
    let mut rt = draw(Workspace { open: Some(StripMenu::Computer), ..computers() });
    let shown = texts(&rt);
    for want in ["This computer", "Current", "build-box", "Online · Same Wi-Fi", "studio-mac", "Offline"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    tap(&mut rt, "c-computer-menu-item2");
    assert_eq!(rt.state.acts, [], "an offline computer takes no press");
    tap(&mut rt, "c-computer-menu-item1");
    assert!(rt.state.acts.contains(&WorkspaceAct::Computer(Some("build-box".into()))));
}

#[test]
fn the_computer_shown_has_one_row() {
    let shown = Workspace { current_computer: Some("build-box".into()), current_computer_label: "build-box".into(), ..computers() };
    let mut rt = draw(Workspace { open: Some(StripMenu::Computer), ..shown });
    find(&rt, "c-computer-menu-item1");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("c-computer-menu-item2")), "{:?}", texts(&rt));
    tap(&mut rt, "c-computer-menu-item0");
    assert!(rt.state.acts.contains(&WorkspaceAct::Computer(None)), "{:?}", rt.state.acts);
}

/// The web client keeps the computer picked for a Send when the user opens that computer.
#[test]
fn a_pick_of_the_computer_shown_marks_its_current_row() {
    let current_row = |pick: Option<&str>| {
        let w = Workspace { computer: pick.map(Into::into), current_computer: Some("build-box".into()), open: Some(StripMenu::Computer), ..computers() };
        find(&draw(w), "c-computer-menu-item0").fill
    };
    assert_eq!(current_row(Some("build-box")), current_row(None));
    assert_ne!(current_row(Some("build-box")), current_row(Some("studio-mac")));
}

#[test]
fn a_repository_to_download_says_so_on_the_chip() {
    let repo = |name: &str, cloned| RepoChoice { full_name: name.into(), cloned };
    let w = Workspace { repos: vec![repo("a/here", true), repo("a/there", false)], repo: Some("a/there".into()), current_project_label: Some("troupe".into()), ..Workspace::default() };
    let shown = texts(&draw(Workspace { open: Some(StripMenu::Repo), ..w.clone() }));
    for want in ["a/there", "· Download & start", "Current folder (troupe)", "a/here · Ready", "a/there · Download on start"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    assert!(!shown.iter().any(|t| t == "Current checkout"), "a folder without git has no workspace to pick");
    let cloned = texts(&draw(Workspace { repo: Some("a/here".into()), ..w }));
    assert!(cloned.iter().any(|t| t == "a/here"), "{cloned:?}");
}

#[test]
fn a_detached_head_asks_for_a_base_and_an_empty_list_says_so() {
    let rt = draw(Workspace { mode: Mode::New, detached: true, open: Some(StripMenu::Base), ..git() });
    let shown = texts(&rt);
    for want in ["Base branch", "Detached HEAD - pick a base", "No branches yet"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    let picked = draw(Workspace { mode: Mode::New, detached: true, base: Some("dev".into()), ..git() });
    assert!(texts(&picked).iter().any(|t| t == "from dev"));
    assert!(!texts(&picked).iter().any(|t| t.starts_with("Detached")), "a picked base settles it");
}

#[test]
fn on_the_phone_a_picker_is_a_44_point_target() {
    let mut rt = draw_at(App { w: git(), branch: Some("dev"), width: 361.0, phone: true, acts: Vec::new() });
    assert_eq!(find(&rt, "c-strip-workspace").rect[3], 44.0);
    tap(&mut rt, "c-strip-workspace");
    assert_eq!(rt.state.w.open, Some(StripMenu::Workspace));
}

#[test]
fn the_detached_notice_is_whole_beside_readable_names() {
    let detached = || Workspace { mode: Mode::New, detached: true, ..git() };
    let wide = draw(detached());
    let tight = draw_at(App { w: detached(), branch: None, width: 410.0, phone: false, acts: Vec::new() });
    let notice = find(&tight, "c-detached").rect;
    assert_eq!(notice[2], find(&wide, "c-detached").rect[2]);
    assert!(notice[0] + notice[2] <= 410.0, "{notice:?}");
    assert!(texts(&tight).iter().any(|t| t == "New worktree") && find(&tight, "c-workspace").rect[2] >= 100.0, "a name to read");
}

#[test]
fn a_phones_detached_notice_has_touch_text() {
    for (phone, key, line) in [(false, "c-detached", 16.0), (true, "c-strip-detached", 24.0)] {
        let notice = find(&draw_at(App { w: Workspace { mode: Mode::New, detached: true, ..git() }, branch: None, width: 680.0, phone, acts: Vec::new() }), key);
        assert_eq!(notice.rect[3], line, "{key}");
    }
}
