//! The list a subscribing client gets, against clients that saw every event.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use super::*;
use crate::browser_automation::core::ports::CanonicalOrigin;
use crate::web::sink::AcpEvent;

const SESSIONS: [&str; 2] = ["s1", "s2"];

#[derive(Clone, Debug)]
enum Step {
    Raise {
        session: usize,
        comu: bool,
    },
    /// Some client answers one of the open tickets.
    Answer(prop::sample::Index, bool),
    /// The waiting call goes away.
    Drop(prop::sample::Index),
    CancelSession(usize),
    CancelComu(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => (0..2usize, any::<bool>()).prop_map(|(session, comu)| Step::Raise { session, comu }),
        2 => (any::<prop::sample::Index>(), any::<bool>()).prop_map(|(which, allow)| Step::Answer(which, allow)),
        2 => any::<prop::sample::Index>().prop_map(Step::Drop),
        1 => (0..2usize).prop_map(Step::CancelSession),
        1 => (0..2usize).prop_map(Step::CancelComu),
    ]
}

/// What a client that was there all along shows, per session, oldest first.
#[derive(Default)]
struct Watcher(Mutex<Vec<Value>>);

impl EventSink for Watcher {
    fn emit(&self, event: &AcpEvent) {
        let mut shown = self.0.lock();
        match event.type_ {
            EVENT_PERMISSION_REQUEST => shown.push(event.payload.clone()),
            EVENT_TICKET_CLOSED => {
                shown.retain(|request| request["requestId"] != event.payload["requestId"]);
            }
            other => panic!("unexpected event {other}"),
        }
    }
}

fn browser(session: &str) -> TicketRequest {
    TicketRequest {
        id: TicketId::mint(),
        session_id: session.into(),
        project_id: "p1".into(),
        origin: CanonicalOrigin::parse("https://example.com")
            .unwrap()
            .into(),
        target_url: "https://example.com".into(),
        action: ActionClass::Navigate,
        element: None,
        file: None,
        profile: TabProfile::Global,
        options: &ConsentOption::ALL,
    }
}

fn comu(session: &str) -> ComuTicketRequest {
    ComuTicketRequest {
        id: TicketId::mint(),
        session_id: session.into(),
        project_id: "p1".into(),
        app_name: "Notes".into(),
        app_id: "com.example.notes".into(),
        action: ComuConsentAction::DriveApp,
        tool_name: "click".into(),
        options: &ConsentOption::ALL,
    }
}

proptest! {
    /// Whatever is raised, answered, dropped or canceled: a client that
    /// subscribes now gets the requests a client that was there all along
    /// shows, with the same payloads and in the same order. A request whose
    /// call is over is not among them.
    #[test]
    fn a_late_client_gets_what_a_present_one_shows(steps in prop::collection::vec(step(), 0..40)) {
        let watcher = Arc::new(Watcher::default());
        let sinks: Vec<Arc<dyn EventSink>> = vec![watcher.clone()];
        let tickets = HostTickets::new(sinks, Box::new(|_| true)).with_answer_floor(Duration::ZERO);
        let mut open: Vec<(String, usize, bool, PortFuture<'_, TicketOutcome>)> = Vec::new();
        for step in steps {
            match step {
                Step::Raise { session, comu: true } => {
                    let request = comu(SESSIONS[session]);
                    let id = request.id.as_str().to_string();
                    open.push((id, session, true, tickets.request_comu(request, Duration::from_secs(5))));
                }
                Step::Raise { session, comu: false } => {
                    let request = browser(SESSIONS[session]);
                    let id = request.id.as_str().to_string();
                    open.push((id, session, false, tickets.request(request, Duration::from_secs(5))));
                }
                Step::Answer(which, allow) if !open.is_empty() => {
                    let (id, _, _, _call) = open.remove(which.index(open.len()));
                    let option = if allow { "allow_session" } else { "deny" };
                    prop_assert!(tickets.answer(Approver::Desktop, &id, Some(option)).is_ok());
                }
                Step::Drop(which) if !open.is_empty() => drop(open.remove(which.index(open.len()))),
                Step::Answer(..) | Step::Drop(_) => {}
                Step::CancelSession(session) => {
                    tickets.cancel_session(SESSIONS[session]);
                    open.retain(|(_, of, ..)| *of != session);
                }
                Step::CancelComu(session) => {
                    tickets.cancel_comu_session(SESSIONS[session]);
                    open.retain(|(_, of, comu, _)| *of != session || !comu);
                }
            }
            for (at, session) in SESSIONS.iter().enumerate() {
                let shown: Vec<Value> = watcher.0.lock().iter().filter(|request| request["sessionId"] == *session).cloned().collect();
                let listed = tickets.pending_requests(session);
                let ids: Vec<&str> = listed.iter().map(|request| request["requestId"].as_str().unwrap()).collect();
                let expected: Vec<&str> = open.iter().filter(|(_, of, ..)| *of == at).map(|(id, ..)| id.as_str()).collect();
                prop_assert_eq!(ids, expected);
                prop_assert_eq!(&listed, &shown);
            }
        }
    }
}
