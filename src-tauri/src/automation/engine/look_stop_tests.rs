//! What ends a look before it leaves an idea, and what the engine finds out
//! about a start a crash cut short.

use std::time::Duration;

use super::look_tests::{
    ana, ended, host, items, nowhere, reading, source, vip, Host, Thinker, EVERY, HOUR, T0,
};
use crate::acp::config::AgentConfig;
use crate::automation::engine::RoutinePostError;
use crate::automation::initiative::{
    HoldReason, IdeaState, Level, PlanReading, SettingsChange, StartOutcome,
};
use crate::automation::looks::LookOutcome;
use crate::automation::model::{Automation, RunStatus};
use crate::automation::routines::RoutineRef;

#[tokio::test]
async fn an_agent_that_may_keep_its_tools_is_not_started_nor_is_the_app_asked() {
    let host = host();
    let look = host.looking().await;
    *host.chats.agent.lock() = Some(AgentConfig {
        command: "/nonexistent/other-agent".to_string(),
        ..nowhere()
    });
    host.inbox(&["b", "a"]);
    host.check(1).await;
    assert_eq!((host.calls(), host.runs(&look).len()), (1, 0));
    assert_eq!(host.holding(), Some(HoldReason::AgentNotSupported));

    // The item is still new once the member has another agent.
    *host.chats.agent.lock() = Some(nowhere());
    assert_eq!(host.holding(), None);
    host.check(2).await;
    assert_eq!(items(&host.runs(&look)[0]), ["b"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_tool_call_ends_a_look_and_its_ideas() {
    // It asks first, or it does not.
    for tool in ["ask", "act"] {
        let host = host();
        let Some(thinker) = Thinker::install(&host).await else {
            return;
        };
        thinker.answers(tool);
        let look = host.looking().await;
        host.inbox(&["b", "a"]);
        host.check(1).await;
        assert_eq!(
            ended(&host.runs(&look)[0]),
            (RunStatus::Failed, Some("agent_used_tool")),
            "{tool}"
        );
        assert_eq!(thinker.logged("session").len(), 1, "{tool}");
        assert_eq!(thinker.logged("prompt").len(), 1, "{tool}: no second try");
        assert!(host.service.member_ideas(&ana()).unwrap().is_empty());
        let last = &host.view().last_looks[0];
        assert_eq!(last.outcome, LookOutcome::Failed);
        assert_eq!(host.te.store.initiative(&ana()).unwrap().failures, 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_cannot_be_made_to_ask_does_not_look() {
    let host = host();
    let Some(thinker) = Thinker::install(&host).await else {
        return;
    };
    thinker.offers("bypassPermissions,acceptEdits");
    let look = host.looking().await;
    host.inbox(&["b", "a"]);
    host.check(1).await;
    assert_eq!(
        ended(&host.runs(&look)[0]),
        (RunStatus::Failed, Some("agent_cannot_ask"))
    );
    assert_eq!(thinker.logged("session").len(), 1);
    assert!(thinker.logged("prompt").is_empty());
}

/// Its first answer is no JSON, so the look would ask again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_stops_asking_gets_no_second_prompt() {
    let host = host();
    let Some(thinker) = Thinker::install(&host).await else {
        return;
    };
    thinker.answers("approve");
    let look = host.looking().await;
    host.inbox(&["b", "a"]);
    host.check(1).await;
    assert_eq!(
        ended(&host.runs(&look)[0]),
        (RunStatus::Failed, Some("agent_cannot_ask"))
    );
    assert_eq!(thinker.logged("prompt").len(), 1);
}

#[derive(Debug, Clone, Copy)]
enum Stop {
    Quiet,
    Off,
    OtherSource,
    Pause,
}

impl Stop {
    async fn by(self, host: &Host, look: &Automation) {
        let change = Some(RoutineRef {
            id: look.id.clone(),
            base_revision: look.revision,
        });
        let (service, hire) = (&host.service, ana());
        match self {
            Self::Quiet => host.set(SettingsChange {
                level: Some(Level::Quiet),
                ..SettingsChange::default()
            }),
            Self::Off => {
                let saved = service.save_look(&hire, change, Some(false), source());
                saved.await.unwrap();
            }
            Self::OtherSource => {
                let saved = service.save_look(&hire, change, None, vip());
                saved.await.unwrap();
            }
            Self::Pause => {
                *host.chats.reply.lock() = Some(Err(RoutinePostError::Paused));
                service.stop_looks(&hire).unwrap();
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_look_that_thinks_stops_when_a_person_no_longer_wants_it() {
    for stop in [Stop::Quiet, Stop::Off, Stop::OtherSource, Stop::Pause] {
        let host = host();
        let Some(thinker) = Thinker::install(&host).await else {
            return;
        };
        thinker.answers("hang");
        let look = host.looking().await;
        host.inbox(&["b", "a"]);
        host.tick(1);
        host.until(|| !thinker.logged("prompt").is_empty()).await;
        stop.by(&host, &look).await;
        // Well before the look would give up by itself.
        tokio::time::timeout(
            Duration::from_secs(20),
            host.until(|| host.te.engine.tasks.is_empty()),
        )
        .await
        .unwrap();
        let expected = match stop {
            Stop::Pause => (RunStatus::Skipped, Some("paused")),
            _ => (RunStatus::Cancelled, Some("cancelled")),
        };
        assert_eq!(ended(&host.runs(&look)[0]), expected, "{stop:?}");
        assert!(host.service.member_ideas(&ana()).unwrap().is_empty());
        if let Stop::Pause = stop {
            *host.chats.reply.lock() = Some(Err(RoutinePostError::Busy));
            thinker.answers(r#"{"ideas": []}"#);
            host.check(2).await;
            assert_eq!(items(&host.runs(&look)[1]), ["b"], "given back");
        }
    }
}

#[tokio::test]
async fn a_failed_reading_opens_no_gate_and_an_old_one_shuts_none() {
    let host = host();
    let look = host.looking().await;
    *host.chats.agent.lock() = Some(nowhere());
    host.inbox(&["b", "a"]);
    *host.chats.plan.lock() = Some(reading(90.0, 1));
    host.check(1).await;
    *host.chats.plan.lock() = None;
    for n in 2..=3 {
        host.check(n).await;
        assert_eq!((host.calls(), host.runs(&look).len()), (1, 0));
        assert_eq!(host.holding(), Some(HoldReason::PlanLimit));
        assert!(!host.view().plan_unknown);
    }
    // An hour after the last reading that worked nobody knows.
    host.check(4).await;
    assert_eq!(host.runs(&look).len(), 1);
    assert!(host.view().plan_unknown);

    // So it is with what an account service kept for longer.
    *host.chats.plan.lock() = Some(PlanReading {
        percent: 100.0,
        at: T0 + 5 * EVERY - HOUR - 1,
    });
    host.check(5).await;
    assert_eq!(host.runs(&look).len(), 2);
}

#[tokio::test]
async fn a_start_a_crash_cut_short_ends_the_way_the_chat_says() {
    for (turn, state, chat) in [
        (
            StartOutcome::Found("chat-ana".to_string()),
            IdeaState::Started,
            Some("chat-ana"),
        ),
        (StartOutcome::NotSent, IdeaState::New, None),
        (StartOutcome::Unknown, IdeaState::New, None),
    ] {
        let host = host();
        let look = host.looking().await;
        host.leave(&look, &["Answer Sam"]);
        let id = host.service.member_ideas(&ana()).unwrap().remove(0).id;
        let edited = Some("Answer Sam in Dutch".to_string());
        host.service.claim_idea(&id, edited).unwrap();
        *host.chats.turn.lock() = turn.clone();

        host.te.engine.boot();
        host.until(|| host.te.engine.tasks.is_empty()).await;
        let idea = host.te.store.idea(&id).unwrap().unwrap();
        assert_eq!(idea.state, state, "{turn:?}");
        assert_eq!(idea.body.chat_id.as_deref(), chat, "{turn:?}");
        assert_eq!(idea.body.text, "Answer Sam in Dutch", "{turn:?}");
    }
}
