use std::rc::Rc;

use rune::{Cx, El, Env, Runtime};

use super::*;
use crate::composer::controls::mode_chip;
use crate::overlay::{Placement, root};

fn model(current: &str) -> ModeView {
    let mode = |id: &str, name: &str| ModeRow { id: id.into(), name: name.into(), description: None };
    ModeView {
        current: current.into(),
        modes: vec![mode("build", "Build"), mode("plan", "Plan"), mode("bypassPermissions", "Wild"), mode("default", "Mine"), mode(ASK_MODE, ASK_MODE)],
        agent_name: Some("OpenCode".into()),
        open: true,
        disabled: false,
        opencode: true,
    }
}

fn view(_: &(), _: &mut Cx<()>) -> El {
    let on: OnControl<()> = Rc::new(|_, _| {});
    let mut layer = Vec::new();
    let chip = mode_chip(theme::tokens("termul", true), "c", &model("default"), true, Placement::BottomStart, &on, &mut layer);
    root(rune::col().padding(20.0).child(chip), layer)
}

#[test]
fn agents_keep_their_order_and_names() {
    let mut rt = Runtime::new((), view, (800.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let mut rows: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitemradio").collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let names: Vec<_> = rows.into_iter().filter_map(|r| r.label).collect();
    assert_eq!(names, ["Build", "Plan", "Wild", "Mine", "Ask first"]);
    let count = |w: &str| rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(w)).count();
    assert_eq!(count("Ask first"), 1, "only the asking mode says it");
    assert_eq!(count("Other modes") + count("Let OpenCode act"), 0);
    assert_eq!(count(HEADING), 1);
    assert_eq!(count(ASK_ABOUT), 1);
    assert_eq!(count(CYCLE_HINT), 1);
}

#[test]
fn cycling_wraps_around() {
    assert_eq!(next(&model("build")).unwrap().id, "plan");
    assert_eq!(next(&model(ASK_MODE)).unwrap().id, "build");
    let mut one = model("build");
    one.modes.truncate(1);
    assert!(next(&one).is_none());
}

#[test]
fn a_name_the_host_gave_stays() {
    assert_eq!(name(ASK_MODE, "Ask me"), "Ask me");
    assert_eq!(description(ASK_MODE, Some("Custom")).as_deref(), Some("Custom"));
    assert_eq!(description("plan", Some(" ")), None);
}
