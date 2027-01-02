use rune::{Env, Runtime};

use super::*;

struct S {
    next: Next,
    dismissible: bool,
    acts: Vec<LimitAct>,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let dock = LimitDock {
        key: "n".into(),
        at_limit: true,
        title: "Personal reached its usage limit.".into(),
        body: Some("The reset time is unknown.".into()),
        scheduled: None,
        next: s.next.clone(),
        teammate: None,
        pick_ai: false,
        phone: false,
        dismissible: s.dismissible,
    };
    let on: OnLimit<S> = Rc::new(|s: &mut S, act| s.acts.push(act));
    rune::col().w(600.0).child(limit_dock(theme::tokens("termul", true), &dock, &on))
}

fn draw(next: Next, dismissible: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { next, dismissible, acts: Vec::new() }, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<S>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
}

#[test]
fn a_dismissible_notice_keeps_its_actions_and_offers_dismiss() {
    for (inner, action) in [
        (Next::NoRoom { add_account: true, resume: false, passed: false }, Some("n-add-account")),
        (Next::Switch { lead: None, menu: None, primary: "Switch".into(), primary_icon: true, target: "b".into() }, Some("n-switch")),
        (Next::NoRoom { add_account: false, resume: false, passed: false }, None),
    ] {
        assert_eq!(rect(&draw(inner.clone(), false), "n-dismiss"), None, "a plain notice has no Dismiss");
        let mut rt = draw(inner, true);
        if let Some(action) = action {
            assert!(rect(&rt, action).is_some());
        }
        let [x, y, w, h] = rect(&rt, "n-dismiss").expect("Dismiss");
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.016);
        assert_eq!(rt.state.acts, [LimitAct::Dismiss]);
    }
}
