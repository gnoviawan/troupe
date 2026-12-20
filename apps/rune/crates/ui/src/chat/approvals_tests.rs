use super::approvals::{APPROVAL_GUARD_MS, Picks};

#[test]
fn the_guard_holds_for_400_ms_from_when_the_request_showed() {
    let mut picks = Picks::default();
    assert!(!picks.too_early("perm-1", 1_000.0), "a request never stamped is not held");
    picks.stamp_shown(&["perm-1".to_owned()], 1_000.0);
    assert!(picks.too_early("perm-1", 1_000.0 + APPROVAL_GUARD_MS - 1.0));
    assert!(!picks.too_early("perm-1", 1_000.0 + APPROVAL_GUARD_MS));
    assert!(!picks.too_early("perm-1", 900.0), "a clock that stepped back opens the guard");
    picks.stamp_shown(&["perm-1".to_owned()], 5_000.0);
    assert!(!picks.too_early("perm-1", 5_000.0), "staying on screen keeps the first stamp");
    picks.stamp_shown(&[], 6_000.0);
    picks.stamp_shown(&["perm-1".to_owned()], 7_000.0);
    assert!(picks.too_early("perm-1", 7_100.0), "showing again restarts it");
}

#[test]
fn forgetting_a_question_clears_its_picks_text_and_fold() {
    let mut picks = Picks::default();
    picks.toggle("q-1", "main", false);
    picks.other("q-1").text = "something else".into();
    picks.set_minimized("q-1", true);
    assert!(picks.is_minimized("q-1"));
    picks.forget("q-1");
    assert!(!picks.is_minimized("q-1"));
    assert!(picks.of("q-1").is_empty(), "the pick goes");
    assert!(picks.other_of("q-1").is_none(), "the typed answer goes");
}

/// The command a permission asks for wraps inside its card, as React's `break-all` code element
/// does, instead of widening the card or painting past it. The command here is far wider than the
/// 300 pt column the reporter measured.
#[test]
fn a_long_permission_command_stays_inside_a_narrow_card() {
    use model::acp;
    use model::acp::approvals::PendingPermission;
    use rune::{Cx, El, Env, Runtime, col};
    use serde_json::json;

    use super::{Lenses, Reader};

    const NEEDLE: &str = "git -C /workspaces/a-very-long-path-segment";

    fn command() -> String {
        format!(
            "git -C /workspaces/{} status --short --branch",
            "a-very-long-path-segment/".repeat(36)
        )
    }

    #[derive(Default)]
    struct S {
        acp: acp::State,
        reader: Reader,
    }

    fn lenses() -> Lenses<S> {
        Lenses {
            acp: |s: &S| &s.acp,
            reader: |s: &S| &s.reader,
            reader_mut: |s: &mut S| &mut s.reader,
            step: |_, _| {},
            stop_subagent: |_, _, _| {},
            open_file: |_, _, _, _| {},
            agent_glyph: |_, t, agent_id, _, name, size| {
                crate::agent_icon::fallback_view_or_bot(
                    t,
                    crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() },
                    size,
                )
            },
            session_glyph: |_, t, session_id, size| {
                crate::agent_icon::fallback_view(
                    t,
                    crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() },
                    size,
                )
            },
            edit_message: |_, _, _, _| {},
            can_retry: |_, _| false,
            retry: |_, _| {},
            worktree_card: |_, _, _| None,
            select: |_, _, _| {},
            note_flash: |_, _| None,
            note_marks: |_, _| Default::default(),
            message_sheet: |_, _, _| {},
            keeps_notes: |_, _| false,
            has_selection: |_, _| false,
            save_selection: |_, _| false,
            chat_scope: |_, _| None,
            exit_select: |_| {},
        }
    }

    fn view(_: &S, _cx: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let pending: PendingPermission = serde_json::from_value(json!({
            "requestId": "perm-overflow",
            "agentId": "agent-1",
            "sessionId": "session-1",
            "options": [
                { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
                { "optionId": "deny", "name": "Reject", "kind": "reject_once" }
            ],
            "toolCall": {
                "toolCallId": "call-1",
                "kind": "execute",
                "title": command(),
                "rawInput": { "command": command() }
            }
        }))
        .expect("permission request");
        col().w_full().items_start().child(
            col()
                .key("chat-column")
                .w(300.0)
                .child(super::approvals::permission_prompt(t, &pending, None, false, lenses())),
        )
    }

    let mut rt = Runtime::new(S::default(), view, (300.0, 360.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let rect = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} drawn"))
            .rect
    };
    let column = rect("chat-column");
    let card = rect("permission-perm-overflow");
    let column_right = column[0] + column[2];
    assert_eq!(column[2], 300.0, "the fixture keeps the chat column narrow: {column:?}");
    assert!(
        card[0] + card[2] <= column_right + 0.5,
        "the permission card stays inside the column: card {card:?} column {column:?}"
    );
    let command_texts: Vec<_> = elements
        .iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| t.contains(NEEDLE)))
        .collect();
    assert!(!command_texts.is_empty(), "the command text draws");
    for e in command_texts {
        assert!(
            e.rect[3] > 20.0,
            "the command wraps onto more than one line instead of staying one long row: {:?}",
            e.rect
        );
        assert!(
            e.rect[0] + e.rect[2] <= card[0] + card[2] + 0.5,
            "the command stays inside its card: text {:?} rect {:?} card {card:?}",
            e.text,
            e.rect
        );
    }
}
