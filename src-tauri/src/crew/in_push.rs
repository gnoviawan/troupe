//! What a push says of a teammate: how the answer begins, what became of a job,
//! and what the teammate needs. The sentences are those of
//! [`troupe_crew_words::notices`], which the app takes for its own notices too.
//!
//! It is looked up in the moment the push goes, so one that waited still tells
//! the truth. The words of an answer are in no log, no error and no file.

use serde_json::{json, Value};
use troupe_crew_words::notices::{self, Says};
use troupe_crew_words::requests::ApprovalRequest;

use super::made::InPush;
use super::rooms::{self, RoomsEngine};
use super::CrewStore;
use crate::web::push::events::{End, Event, Kind};

/// The words of a push.
#[derive(Debug)]
pub(crate) enum Words {
    /// Those that every other chat has: it is of nobody on the crew.
    AsEver,
    /// What the turn made is still looked for. These are for a push that cannot
    /// wait for that any longer.
    Waits(Says),
    Are(Says),
}

/// What a push says of `event`.
pub(crate) fn words(event: &Event) -> Words {
    let rooms = rooms::installed();
    match super::installed().zip(event.chat.as_deref()) {
        Some((crew, chat)) => words_in(&crew, rooms.as_deref(), chat, event),
        None => Words::AsEver,
    }
}

/// [`words`] of what happened in `chat` of `crew`.
pub(super) fn words_in(
    crew: &CrewStore,
    rooms: Option<&RoomsEngine>,
    chat: &str,
    event: &Event,
) -> Words {
    // Without a name today's words stay.
    let Some(member) = crew.member_working_in(chat) else {
        return Words::AsEver;
    };
    match event.kind {
        Kind::PermissionNeeded => return Words::Are(of_request(crew, &member.name, event)),
        Kind::DevicePaired | Kind::DeviceChangesRequested => return Words::AsEver,
        Kind::TurnFinished | Kind::QuestionWaiting => {}
    }
    if let Some(job) = rooms.and_then(|rooms| rooms.job_told(&event.id)) {
        let says = notices::job(&member.name, &job.card());
        let is_kept = job.group_id.is_some_and(|id| {
            let crew = crew.state();
            crew.group(&id).is_none_or(|group| group.keeps_to_itself)
        });
        return Words::Are(if is_kept { says.kept() } else { says });
    }
    if event.kind == Kind::QuestionWaiting {
        let asked = rooms.and_then(|rooms| asked_in(rooms, chat, &event.id));
        return Words::Are(notices::question(&member.name, asked.as_deref()));
    }
    of_turn(crew, &member.name, chat, event)
}

fn of_turn(crew: &CrewStore, name: &str, chat: &str, event: &Event) -> Words {
    match event.end {
        End::AtLimit => return Words::Are(notices::at_limit(name)),
        End::InCircles => return Words::Are(notices::in_circles(name)),
        End::Failed => return Words::Are(notices::failed(name)),
        End::Well => {}
    }
    let Some(opening) = crew.opening_of(chat, &event.id) else {
        return Words::Are(notices::unknown(name));
    };
    if let Some(says) = notices::answer(name, &opening) {
        return Words::Are(says);
    }
    match crew.made_in_push(chat, &event.id) {
        InPush::NotYet => Words::Waits(notices::unknown(name)),
        InPush::Files(says) => Words::Are(says),
        InPush::Nothing => Words::Are(notices::silent(name)),
    }
}

/// The request of `event`, as its card says it. One that the list of requests
/// does not have is told by the title that came with it. Where that title was
/// changed for a push, its words are not all of what a yes allows.
fn of_request(crew: &CrewStore, name: &str, event: &Event) -> Says {
    let details = event.permission.as_ref();
    let title = details.and_then(|details| details.tool_title.as_deref());
    let known = crew
        .requests
        .card(&event.id)
        .and_then(|card| serde_json::from_value(card).ok());
    let request = known.unwrap_or_else(|| ApprovalRequest {
        title: title.unwrap_or_default().to_string(),
        ..ApprovalRequest::default()
    });
    let says = notices::request(name, &request, title);
    match details.and_then(|details| details.look_first.as_deref()) {
        Some(first) => Says::new(first, says.hidden),
        None => Says {
            is_all: says.is_all && details.is_some_and(|details| details.is_as_written),
            ..says
        },
    }
}

/// The question `id` that waits in `chat`.
fn asked_in(rooms: &RoomsEngine, chat: &str, id: &str) -> Option<String> {
    let all = rooms
        .screens()
        .question_rendezvous()?
        .pending_requests(chat);
    let one = all.iter().find(|one| one["questionId"] == json!(id))?;
    one.get("question")
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
#[path = "in_push_tests.rs"]
mod tests;
