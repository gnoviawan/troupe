#![allow(clippy::unwrap_used)]
//! The phone of a person, for tests of what a feature pushes.

use std::sync::Arc;

use super::dispatcher::{Dispatcher, DispatcherConfig, SystemClock};
use super::dispatcher_tests::{add_device, policy_unrestricted, subscribe_device, FakeSender};
use super::events::Event;
use super::payload::Payload;
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::{Access, Approval};

/// A device whose name has `name` in it is paired with the host that keeps its
/// state in `dir`, and gets its pushes.
pub(crate) fn pairs(dir: &std::path::Path, name: &str) {
    let auth = RemoteAuth::shared(dir.to_path_buf()).unwrap();
    let full = Access::FullControl;
    add_device(&auth, name, full.clone(), Approval::Approved);
    let endpoint = format!("https://8.8.8.8/{name}");
    subscribe_device(&auth, name, full, &endpoint, true);
}

/// The ids of what a phone is sent when a host pushes `events`, by the rules of
/// the real queue.
pub(crate) async fn shows(events: Vec<Event>) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let full = Access::FullControl;
    add_device(&auth, "phone", full.clone(), Approval::Approved);
    subscribe_device(&auth, "phone", full, "https://8.8.8.8/phone", true);
    let sender = FakeSender::delivered();
    let queue = Dispatcher::with_parts(
        auth,
        sender.clone(),
        Arc::new(SystemClock),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    for event in events {
        queue.enqueue(Event {
            // The host of the test is another one than that of the phone.
            state_dir: None,
            ..event
        });
    }
    queue.process_due().await;
    let sent = sender.sent().into_iter().map(|request| {
        let payload: Payload = serde_json::from_slice(&request.payload).unwrap();
        payload.event_id
    });
    sent.collect()
}
