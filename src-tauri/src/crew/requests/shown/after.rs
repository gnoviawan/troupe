//! Between a yes and the moment the app reads the file, the file can change. The
//! host cannot stop that. So it looks once more when the call is done, and the
//! card says when the file is another one by then.

use std::sync::Arc;

use super::disk::{self, At, Mark};
use super::{in_time, Kind, RequestStore, State, LOOK};
use crate::acp::events;
use crate::crew::requests::ApprovalRequest;
use crate::crew::CrewStore;
use crate::web::sink::AcpEvent;

/// The most of each that is kept.
const MOST_KEPT: usize = 50;

/// A yes with files, whose call is not done yet.
pub(super) struct Given {
    request: String,
    chat: String,
    call: String,
    files: Vec<(At, Mark, Kind)>,
    is_post: bool,
}

impl Given {
    fn of(request: &ApprovalRequest) -> Self {
        let files = &request.found.files;
        let seen = files.list.iter().filter_map(|file| match &file.state {
            State::Ready(kept) => Some((files.at(file)?, kept.mark.clone(), file.kind)),
            _ => None,
        });
        Self {
            request: request.request_id.clone(),
            chat: request.session_id.clone(),
            call: request.tool_call_id.clone(),
            files: seen.collect(),
            is_post: request.always_asks.as_deref() == Some("public_posting"),
        }
    }
}

impl RequestStore {
    /// The agent has `option` as the answer to the request `id`, which still
    /// has its files.
    pub(in crate::crew) fn note_given(&self, id: &str, option: Option<&str>) {
        let given = |r: &ApprovalRequest| r.is_yes(option).then(|| Given::of(r));
        let Some(given) = self.read_waiting(id, given).flatten() else {
            return;
        };
        if !given.files.is_empty() {
            let mut all = self.shown.given.lock();
            all.push_back(given);
            while all.len() > MOST_KEPT {
                all.pop_front();
            }
        }
    }

    /// What the card of the answered request `id` says of its files.
    pub(in crate::crew::requests) fn changed_after(&self, id: &str) -> Option<String> {
        let changed = self.shown.changed.lock();
        let found = changed.iter().find(|(request, _)| request == id);
        found.map(|(_, says)| says.clone())
    }

    fn note_changed(&self, id: String, says: String) {
        {
            let mut changed = self.shown.changed.lock();
            changed.push_back((id, says));
            while changed.len() > MOST_KEPT {
                changed.pop_front();
            }
        }
        // Only tells the watchers.
        self.apply_live(|_| {});
    }
}

/// `event` of `chat` may end a call that somebody said yes to.
pub(in crate::crew) fn look_after(store: &Arc<CrewStore>, chat: &str, event: &AcpEvent) {
    let tool = match event.type_ {
        events::EVENT_TOOL_CALL => Some(&event.payload["toolCall"]),
        events::EVENT_TOOL_CALL_UPDATE => Some(&event.payload["update"]),
        // A call that never said that it was done is over with its turn.
        events::EVENT_PROMPT_COMPLETE | events::EVENT_SESSION_CLOSED => None,
        _ => return,
    };
    let went = match tool.map(|tool| tool["status"].as_str()) {
        Some(Some("completed")) => true,
        Some(Some("failed")) => false,
        Some(_) => return,
        None => event.type_ == events::EVENT_PROMPT_COMPLETE,
    };
    let call = tool.and_then(|tool| tool["toolCallId"].as_str());
    if tool.is_some() && call.is_none() {
        return;
    }
    let is_done = |given: &Given| given.chat == chat && call.is_none_or(|call| given.call == call);
    let mut done = Vec::new();
    {
        let mut all = store.requests.shown.given.lock();
        for given in std::mem::take(&mut *all) {
            if is_done(&given) {
                done.push(given);
            } else {
                all.push_back(given);
            }
        }
    }
    if !went {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    for given in done {
        let store = Arc::clone(store);
        let Given {
            request,
            files,
            is_post,
            ..
        } = given;
        runtime.spawn(async move {
            let changed = move |until| {
                let mut files = files.into_iter();
                let is_other = |(at, mark, _): &(At, Mark, Kind)| {
                    disk::is_same(at, mark, until) == Some(false)
                };
                files.find(is_other).map(|(_, _, kind)| kind)
            };
            if let Some(kind) = in_time(LOOK, changed).await.flatten() {
                log::info!("[crew-approvals] a file was changed after the yes to its request");
                store.requests.note_changed(request, says(kind, is_post));
            }
        });
    }
}

fn says(kind: Kind, is_post: bool) -> String {
    let what = match kind {
        Kind::Picture => "picture",
        Kind::Pdf | Kind::File => "file",
    };
    let check = if is_post { "the post" } else { "what was sent" };
    format!("The {what} was changed after you said yes. Check {check}.")
}
