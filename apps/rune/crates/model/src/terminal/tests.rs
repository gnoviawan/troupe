use super::*;

fn spawned(id: &str) -> Spawned {
    Spawned { id: id.into(), shell: "/bin/bash".into(), cwd: "/repo".into(), pid: 41, cols: 80, rows: 24, claim: "c".repeat(64) }
}

#[test]
fn a_spawn_reply_opens_a_session_in_the_asking_pane() {
    let mut t = Terminals::default();
    t.spawn(7, "alpha", Some("pane-1".into()));
    let (session, pane) = t.spawned(7, spawned("pty-1")).expect("the reply to call 7");
    assert_eq!((session.project_id.as_str(), session.pid, pane.as_deref()), ("alpha", 41, Some("pane-1")));
    assert!(t.spawned(7, spawned("pty-2")).is_none(), "a second reply to the same call is ignored");
}

#[test]
fn sessions_outlive_project_switches_and_only_close_removes_them() {
    let mut t = Terminals::default();
    t.spawn(1, "alpha", None);
    t.spawned(1, spawned("pty-a"));
    t.spawn(2, "beta", None);
    t.spawned(2, spawned("pty-b"));
    assert_eq!(t.of_project("alpha").map(|s| s.id.as_str()).collect::<Vec<_>>(), ["pty-a"]);
    assert_eq!(t.of_project("beta").count(), 1);
    assert_eq!(t.close("pty-a").map(|s| s.pid), Some(41));
    assert!(t.get("pty-a").is_none() && t.get("pty-b").is_some());
}

#[test]
fn resize_asks_only_for_a_changed_size_of_a_live_terminal() {
    let mut t = Terminals::default();
    t.spawn(1, "alpha", None);
    t.spawned(1, spawned("pty-a"));
    assert!(!t.resize("pty-a", 80, 24), "same size");
    assert!(t.resize("pty-a", 120, 40));
    assert_eq!(t.get("pty-a").map(|s| (s.cols, s.rows)), Some((120, 40)));
    t.exited("pty-a", Some(0));
    assert!(!t.resize("pty-a", 100, 30), "an exited PTY takes no resize");
    assert_eq!(t.get("pty-a").map(|s| s.status.clone()), Some(Status::Exited { code: Some(0) }));
}

#[test]
fn a_restored_tab_asks_once_and_adopts_the_preserved_pty() {
    let mut t = Terminals::default();
    assert!(t.should_restore("pty-r"));
    t.restore(9, "alpha", "pty-r");
    assert!(!t.should_restore("pty-r"), "asked once");
    let session = t.restored(9, Some(spawned("pty-r"))).expect("the preserved PTY");
    assert_eq!((session.id.as_str(), session.project_id.as_str(), session.status.clone()), ("pty-r", "alpha", Status::Live));
    assert!(t.restored(9, Some(spawned("pty-r"))).is_none(), "a second reply is ignored");
}

#[test]
fn a_restored_tab_whose_pty_is_gone_holds_no_session() {
    let mut t = Terminals::default();
    t.restore(3, "alpha", "pty-gone");
    assert!(t.restored(3, None).is_none());
    t.restore(4, "alpha", "pty-x");
    assert!(t.restored(4, Some(spawned("pty-other"))).is_none(), "an entry for another PTY is not this tab's");
    assert!(t.get("pty-gone").is_none() && t.get("pty-x").is_none());
    assert!(!t.should_restore("pty-gone"), "not asked again");
}

#[test]
fn a_restored_tab_closed_before_the_reply_attaches_nothing_later() {
    let mut t = Terminals::default();
    t.restore(5, "alpha", "pty-r");
    assert!(t.close("pty-r").is_none(), "this client held no session to kill");
    assert!(t.restoring.is_empty(), "the pending ask is dropped");
    assert!(t.restored(5, Some(spawned("pty-r"))).is_none(), "the late reply adopts nothing");
    assert!(t.get("pty-r").is_none());
}

#[test]
fn a_restore_retried_is_asked_about_again() {
    let mut t = Terminals::default();
    t.restore(6, "alpha", "pty-r");
    assert!(t.restored(6, None).is_none());
    t.retry_restore("pty-r");
    assert!(t.should_restore("pty-r"), "asked again once its project is settled");
}

/// After a fresh claim was refused too, only a new look at the terminal asks again. A claim refused after a lost link is like
/// the first one.
#[test]
fn a_terminal_refused_twice_is_asked_for_when_it_is_looked_at_anew_or_the_link_was_lost() {
    let shown = BTreeSet::from(["pty-a".to_owned()]);
    let twice = |between: &dyn Fn(&mut Terminals)| {
        let mut t = Terminals::default();
        t.spawn(1, "alpha", None);
        t.spawned(1, spawned("pty-a"));
        t.refused("pty-a", "no", reclaim::Cursor::default());
        assert_eq!(t.to_reclaim(&shown), [("pty-a".to_owned(), "alpha".to_owned())]);
        t.reclaim(2, "pty-a");
        assert!(t.reclaimed(2, Some(spawned("pty-a"))).is_some());
        between(&mut t);
        t.refused("pty-a", "no", reclaim::Cursor::default());
        t
    };
    let mut t = twice(&|_| {});
    assert!(t.to_reclaim(&shown).is_empty() && !t.may_come_back("pty-a"), "two windows would go on for ever");
    assert!(t.to_reclaim(&BTreeSet::new()).is_empty(), "it is out of sight");
    assert_eq!(t.to_reclaim(&shown).len(), 1, "and looked at again");
    assert_eq!(twice(&Terminals::linked).to_reclaim(&shown).len(), 1, "the link was lost in between");
    assert_eq!(twice(&|t| t.attached("pty-a")).to_reclaim(&shown).len(), 1, "the host had accepted the fresh claim");
}

/// The host refuses a submit just as a program takes the whole screen, for example one that another
/// device started. The program keeps the keys, and the draft is there again when it ends.
#[test]
fn a_refused_submit_does_not_open_the_editor_over_a_full_screen_program() {
    use super::session::{Mode, Phase};
    use super::store::{Lifecycle, RpcResult, Store};
    let frame = |kind: &str, generation| Lifecycle {
        kind: kind.into(),
        session_id: Some("s1".into()),
        nonce: Some(Some("n1".into())),
        prompt_generation: generation,
        line_empty: Some(true),
        prompt_suppressed: Some(true),
        cwd: Some("/repo".into()),
        exit_code: None,
    };
    for (newer_prompt, shown) in [(false, 1), (true, 2)] {
        let mut store = Store::default();
        store.apply("t1", &frame("InitShell", None));
        store.apply("t1", &frame("PromptReady", Some(1)));
        store.offer("t1", Mode::Editor, "ls");
        let token = store.begin_submit("t1").expect("a mounted editor");
        store.apply_screen("t1", true);
        if newer_prompt {
            store.apply("t1", &frame("PromptReady", Some(2)));
        }
        assert!(store.record_submit("t1", RpcResult::NotStarted, token.epoch));
        assert_eq!(store.read("t1").mode, Mode::Pty, "the program has the screen");

        store.apply_screen("t1", false);
        let session = store.read("t1");
        assert_eq!((session.mode, session.phase, session.prompt_generation), (Mode::Editor, Phase::AtPrompt, Some(shown)));
        assert_eq!(store.draft("t1"), "ls", "nothing was sent");
        assert!(store.begin_submit("t1").is_some(), "Return works again");
    }
}

/// Nobody knows whether the shell got the command: it is not offered again, or Return would run it
/// a second time.
#[test]
fn a_submit_with_an_unknown_outcome_may_have_run() {
    use super::routes::read_result;
    use super::store::RpcResult;
    assert_eq!(read_result(&Err("OUTCOME_UNKNOWN".into())), RpcResult::Partial);
    assert_eq!(read_result(&Ok(serde_json::Value::Null)), RpcResult::Partial);
    assert_eq!(read_result(&Err("UNAUTHORIZED".into())), RpcResult::PreWrite, "the host refused it");
}
