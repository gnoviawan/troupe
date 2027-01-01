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
use super::rooms::model::{chat_turn_id, Turn};
use super::rooms::{self, RoomsEngine};
use super::CrewStore;
use crate::web::push::events::{Event, Kind, TurnEnd};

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

/// [`words`] of what happened in `chat` of `crew`. What a group that keeps to
/// itself says and asks in its chats is told as on a device that hides it, also
/// while a turn of somebody who was let go still runs there.
pub(super) fn words_in(
    crew: &CrewStore,
    rooms: Option<&RoomsEngine>,
    chat: &str,
    event: &Event,
) -> Words {
    let place = crew.place_of(chat);
    let group = place.as_ref().and_then(|place| place.group());
    let is_kept = group.is_some_and(|group| is_kept(crew, group));
    let member = crew.member_working_in(chat).map(|member| member.name);
    let name = match member {
        Some(name) => name,
        None if is_kept => "A teammate".to_string(),
        // Without a name today's words stay.
        None => return Words::AsEver,
    };
    let words = words_of(crew, rooms, &name, chat, event);
    if !is_kept {
        return words;
    }
    match words {
        Words::Are(says) => Words::Are(says.kept()),
        Words::Waits(says) => Words::Waits(says.kept()),
        Words::AsEver => Words::AsEver,
    }
}

/// Whether nothing of `group` is told outside it. Nobody knows any more how a
/// group was that is gone.
fn is_kept(crew: &CrewStore, group: &str) -> bool {
    let crew = crew.state();
    crew.group(group).is_none_or(|group| group.keeps_to_itself)
}

/// [`words_in`] of the teammate `name`, whatever the chat is for.
fn words_of(
    crew: &CrewStore,
    rooms: Option<&RoomsEngine>,
    name: &str,
    chat: &str,
    event: &Event,
) -> Words {
    match event.kind {
        Kind::PermissionNeeded => return Words::Are(of_request(crew, name, event)),
        Kind::DevicePaired | Kind::DeviceChangesRequested => return Words::AsEver,
        Kind::TurnFinished | Kind::QuestionWaiting => {}
    }
    if let Some(job) = rooms.and_then(|rooms| rooms.job_told(&event.id)) {
        let says = notices::job(name, &job.card());
        let is_kept = job.group_id.is_some_and(|id| is_kept(crew, &id));
        return Words::Are(if is_kept { says.kept() } else { says });
    }
    if let Some(turn) = rooms.and_then(|rooms| rooms.run_told(&event.id)) {
        return of_run(crew, name, chat, event, turn);
    }
    if event.kind == Kind::QuestionWaiting {
        let asked = rooms.and_then(|rooms| asked_in(rooms, chat, &event.id));
        return Words::Are(notices::question(name, asked.as_deref()));
    }
    let said = crew.opening_of(chat, &event.id);
    of_turn(crew, name, (chat, event.id.as_str()), event.end, said)
}

/// The `turn` that answered a run of a group's routine. The queue has kept what
/// it said, also when the chat has gone on since.
fn of_run(crew: &CrewStore, name: &str, chat: &str, event: &Event, turn: Turn) -> Words {
    let group = turn.group_id.as_deref();
    let is_kept = group.is_none_or(|id| is_kept(crew, id));
    let routine = turn.routine.map(|by| by.name).unwrap_or_default();
    let of_routine = |says: Says| {
        let says = notices::routine(&routine, says);
        if is_kept {
            says.kept()
        } else {
            says
        }
    };
    let in_chat = turn.chat_turn_id;
    let in_chat = in_chat.unwrap_or_else(|| chat_turn_id(&turn.id));
    let said = Some(turn.text.unwrap_or_default());
    match of_turn(crew, name, (chat, in_chat.as_str()), event.end, said) {
        Words::Are(says) => Words::Are(of_routine(says)),
        Words::Waits(says) => Words::Waits(of_routine(says)),
        Words::AsEver => Words::AsEver,
    }
}

/// How the turn `turn` of `chat` ended, which began with `said`. `None` when
/// nobody knows that any more.
fn of_turn(
    crew: &CrewStore,
    name: &str,
    (chat, turn): (&str, &str),
    end: Option<TurnEnd>,
    said: Option<String>,
) -> Words {
    match end {
        Some(TurnEnd::Limit) => return Words::Are(notices::at_limit(name)),
        Some(TurnEnd::InCircles(times)) => return Words::Are(notices::in_circles(name, times)),
        Some(TurnEnd::Failed) => return Words::Are(notices::failed(name)),
        Some(TurnEnd::Done) | None => {}
    }
    let Some(said) = said else {
        return Words::Are(notices::unknown(name));
    };
    if let Some(says) = notices::answer(name, &said) {
        return Words::Are(says);
    }
    match crew.made_in_push(chat, turn) {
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
