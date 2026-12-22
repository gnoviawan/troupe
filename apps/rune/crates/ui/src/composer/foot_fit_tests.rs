//! What the row under the card shows as it narrows, with the longest labels it meets.

use rune::{ElementInfo, Runtime};

use super::foot::{ComputerChoice, Foot, Mode, RepoChoice, Workspace};
use super::foot_fit::text_width;
use super::selector::samples::{Fields, Sample};
use super::view::Place;
use super::view_tests::{App, draw, rect};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

const REPO: &str = "acme-industries/customer-portal-frontend";
const COMPUTER: &str = "build-server-frankfurt-02";
const DOWNLOAD: &str = "Download & start";
const DETACHED: &str = "Detached HEAD - pick a base";
const PICKERS: [&str; 4] = ["Target computer", "GitHub repository", "Workspace", "Base branch"];

/// Every picker, a repository to download and no base to start from.
fn crowded() -> Workspace {
    Workspace {
        is_git_repo: true,
        computers: vec![ComputerChoice { id: "b".into(), label: COMPUTER.into(), status: "Online".into(), online: true }],
        computer: Some("b".into()),
        repos: vec![RepoChoice { full_name: REPO.into(), cloned: false }],
        repo: Some(REPO.into()),
        mode: Mode::New,
        detached: true,
        ..Workspace::default()
    }
}

fn launcher(w: Workspace, width: f32) -> App {
    let foot = Foot::Launcher { branch: Some("feat/composer-row-under-the-card".into()), workspace: Some(w) };
    let mut app = App::default();
    (app.place, app.foot, app.width, app.narrow) = (Place::Start, foot, Some(width), width < super::view::NARROW_PX);
    (app.mode, app.used, app.selector) = ("acceptEdits", 85.0, Some(Fields::of(Sample::Main)));
    app
}

fn phone(w: Workspace, width: f32) -> App {
    let mut app = launcher(w, width);
    (app.place, app.narrow) = (Place::Phone, false);
    app
}

/// The foot row at rest: it takes a frame to learn its width.
fn foot(app: App) -> (Runtime<App>, Vec<ElementInfo>) {
    let mut rt = draw(app);
    rt.frame(0.016);
    rt.frame(0.032);
    let [x, y, w, h] = rect(&rt, "c-foot");
    let inside = |e: &ElementInfo| e.rect[1] + e.rect[3] / 2.0 >= y && e.rect[1] + e.rect[3] / 2.0 <= y + h && e.rect[0] < x + w + 400.0;
    let shown = rt.elements().into_iter().filter(|e| !e.exiting && inside(e)).collect();
    (rt, shown)
}

fn text<'a>(shown: &'a [ElementInfo], words: &str) -> Option<&'a ElementInfo> {
    shown.iter().find(|e| e.text.as_deref() == Some(words))
}

/// Nothing in the row runs past its edge or over its neighbour, and no name is cut to a stub.
fn assert_tidy(rt: &Runtime<App>, shown: &[ElementInfo], at: &str) {
    let [x, _, w, _] = rect(rt, "c-foot");
    let buttons: Vec<_> = shown.iter().filter(|e| e.role == "button").collect();
    for (n, a) in buttons.iter().enumerate() {
        let label = a.label.as_deref().unwrap_or_default();
        assert!(a.rect[0] >= x && a.rect[0] + a.rect[2] <= x + w + 0.5, "{at}: {label} leaves the row: {:?} in {w}: {:?}", a.rect, shown.iter().map(|e| (e.key.clone(), e.text.clone(), e.rect)).collect::<Vec<_>>());
        for b in &buttons[n + 1..] {
            let apart = a.rect[0] + a.rect[2] <= b.rect[0] + 0.5 || b.rect[0] + b.rect[2] <= a.rect[0] + 0.5 || a.rect[1] + a.rect[3] <= b.rect[1] || b.rect[1] + b.rect[3] <= a.rect[1];
            assert!(apart, "{at}: {label} covers {:?}: {:?}", b.label, shown.iter().map(|e| (e.key.clone(), e.text.clone(), e.rect)).collect::<Vec<_>>());
        }
    }
    for e in shown {
        let Some(words) = e.text.as_deref() else { continue };
        let font = if e.rect[3] > 20.0 { TEXT_TOUCH } else { TEXT_XS };
        assert!(e.rect[2] + 1.0 >= text_width(words, font).min(56.0), "{at}: {words} is cut to {}", e.rect[2]);
    }
}

#[test]
fn a_status_stays_whole_and_every_picker_reachable_at_any_width() {
    for width in (320..=900).step_by(4).chain([368, 480, 680, 816]) {
        for (kind, app) in [("desktop", launcher(crowded(), width as f32)), ("touch", launcher(crowded(), width as f32)), ("phone", phone(crowded(), width as f32))] {
            let at = format!("{kind} at {width}");
            crate::pointer::sync_coarse(kind != "desktop");
            let (rt, shown) = foot(app);
            crate::pointer::sync_coarse(false);
            assert_tidy(&rt, &shown, &at);
            let font = if kind == "phone" { TEXT_TOUCH } else { TEXT_XS };
            let named = format!("· {DOWNLOAD}");
            for words in [if text(&shown, DOWNLOAD).is_some() { DOWNLOAD } else { &named }, if text(&shown, DETACHED).is_some() { DETACHED } else { "Detached HEAD" }] {
                let e = text(&shown, words).unwrap_or_else(|| panic!("{at}: no {words}"));
                assert!(e.rect[2] + 1.0 >= text_width(words, font), "{at}: {words} is cut to {}", e.rect[2]);
            }
            for name in PICKERS {
                assert!(shown.iter().any(|e| e.label.as_deref() == Some(name) && e.focusable), "{at}: no {name}");
            }
        }
    }
}

#[test]
fn the_row_gives_up_the_effort_then_the_names_from_the_first() {
    let plain = || Workspace { detached: false, repos: Vec::new(), repo: None, ..crowded() };
    let shows = |width: f32, words: &str| text(&foot(launcher(plain(), width)).1, words).is_some();
    assert!(shows(816.0, COMPUTER) && shows(816.0, "New worktree"));
    assert!(shows(740.0, COMPUTER) && !shows(740.0, "High"), "the effort goes before a name");
    assert!(!shows(680.0, COMPUTER) && shows(680.0, "New worktree"));
    assert!(!shows(480.0, "New worktree") && shows(480.0, "Opus 4.5"), "the model goes last");
}

#[test]
fn a_picker_without_its_name_says_it_in_a_tooltip() {
    let (_, shown) = foot(launcher(crowded(), 480.0));
    assert!(text(&shown, REPO).is_none());
    let tip = format!("GitHub repository: {REPO} · {DOWNLOAD}");
    let chip = shown.iter().find(|e| e.key.as_deref() == Some("c-repo")).expect("the chip");
    assert_eq!(chip.help.as_deref(), Some(tip.as_str()));
}

#[test]
fn a_chats_working_copy_gives_way_to_its_chips() {
    for width in [320.0, 368.0, 480.0, 680.0, 816.0] {
        let mut app = launcher(crowded(), width);
        app.place = Place::Chat;
        app.foot = Foot::Chat { worktree: Some("charming-hamilton-composer".into()), branch: Some("feat/composer-row-under-the-card".into()) };
        let (rt, shown) = foot(app);
        assert_tidy(&rt, &shown, &width.to_string());
        assert_eq!(rect(&rt, "c-foot")[3], 32.0, "one line at {width}");
    }
}

/// Board 95: the short status frees the room, so every name stays.
#[test]
fn a_status_shortens_before_a_name_goes() {
    let detached = Workspace { computers: Vec::new(), computer: None, repos: Vec::new(), repo: None, ..crowded() };
    let short_with_every_name = (400..816).step_by(4).any(|width| {
        let (_, shown) = foot(launcher(detached.clone(), width as f32));
        ["New worktree", "Base branch", "Detached HEAD", "Opus 4.5"].iter().all(|words| text(&shown, words).is_some())
    });
    assert!(short_with_every_name);
}
