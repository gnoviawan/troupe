//! What comes to the phone without being asked for there: a job that is over or
//! stands still, and the answer of a routine. What the crew asks the person is
//! in [`asks`](super::asks).
//!
//! It hears what a push hears ([`Listener`]) and nothing else, so a job of ten
//! rounds is told once. Everything else a push says of the crew is no news here:
//! answers to what was typed in Troupe, and what nobody on the crew did.
//!
//! News wait for [`patience_ms`] in the outbox, and only then somebody looks
//! whether they are still wanted and what there is to say ([`look`]). So whoever
//! reads them at the computer hears nothing, also when the host was started
//! again in between.
//!
//! News that arrived stay unread in Troupe until the person answers them there
//! or opens them: a message that arrived was not yet seen ([`About::seen`]).

use std::sync::{Arc, OnceLock};

use troupe_crew_words::work_words::{self, Reader};

use super::clock::patience_ms;
use super::link::Messenger;
use super::routing::{is_gone, name_of, To};
use super::store::{self, About, Happened, Happening, MessengerStore, Outbound, Parcel, Say};
use super::text::Answer;
use super::{installed, now, words, MessageRef};
use crate::crew::from_phone::is_from_phone;
use crate::crew::made::TurnsOf;
use crate::crew::rooms::model::chat_turn_id;
use crate::crew::rooms::works::Work;
use crate::crew::rooms::{self, began_on_phone, chat_turn_of, Limit, RoomsEngine, RoutineEnd};
use crate::crew::routine_chat::is_routine_turn;
use crate::crew::{CrewState, MemberId};
use crate::web::push::events::{self, Event, Kind, Listener};

/// News older than this say from when they are.
const LATE_AFTER_MS: i64 = 10 * 60 * 1000;
/// News older than this are not told any more. A daily routine has said something
/// newer by then or is about to, a talk is over by then too (`routing`), and in
/// Troupe they still stand as unread.
const TOO_OLD_AFTER_MS: i64 = 12 * 60 * 60 * 1000;
/// News that wait for nothing else wait so long until it is known what was made,
/// as an answer does.
const WAITS_FOR_FILES_MS: i64 = 2_000;
const LOOKS_FOR_FILES_MS: i64 = 200;

struct Hears;

impl Listener for Hears {
    fn event(&self, event: Event) {
        let Some(messenger) = installed() else {
            return;
        };
        if let Err(error) = hears(&messenger, &event) {
            log::error!("[crew-messenger] news are not kept: {error:?}");
        }
    }

    fn sends_pushes(&self) -> bool {
        false
    }
}

/// Hears from now on what a push hears, for the messenger that is installed.
pub(super) fn listen() {
    static HEARS: OnceLock<Arc<dyn Listener>> = OnceLock::new();
    HEARS.get_or_init(|| {
        let hears: Arc<dyn Listener> = Arc::new(Hears);
        events::register(&hears);
        hears
    });
}

/// Keeps `event`, when it is news. This runs after every turn of every chat, so
/// it asks first whether anybody would hear of it.
fn hears(messenger: &Messenger, event: &Event) -> store::Result<()> {
    let Ok(store) = messenger.store() else {
        return Ok(());
    };
    let Some(link) = store.link()?.filter(|link| link.person.is_some()) else {
        return Ok(());
    };
    if messenger.host.policy.is_off() {
        return Ok(());
    }
    let (Some(rooms), Some(chat)) = (rooms::installed(), event.chat.as_deref()) else {
        return Ok(());
    };
    let Some(to) = whose(&rooms, chat) else {
        return Ok(());
    };
    let (what, is_from_there) = if let Some(job) = rooms.job_told(&event.id) {
        let is_from_there = began_on_phone(job.goes_on_from());
        // What the person wrote there last is answered there, and with that the
        // job is told.
        let ended = job.ended_turn.as_deref().unwrap_or_else(|| job.last_turn());
        let is_round = job.round_turns.iter().any(|round| round == ended);
        if job.is_stopped() || is_from_phone(ended) || (is_from_there && !is_round) {
            return Ok(());
        }
        store.none_sent_of(&format!("{NEWS}:{}:", job.id))?;
        let (id, rev) = (job.id, job.rev);
        (Happening::Job { id, rev }, is_from_there)
    } else if let Some(run) = rooms.run_told(&event.id) {
        // In a group the chat has another id for it, and nothing goes on with it.
        let turn = run.chat_turn_id.unwrap_or_else(|| chat_turn_id(&run.id));
        let root = turn.clone();
        (Happening::Routine { turn, root }, false)
    } else if event.kind == Kind::TurnFinished {
        let turn = event.id.clone();
        let root = if is_routine_turn(&turn) {
            Some(turn.clone())
        } else {
            chat_turn_of(chat).filter(|root| is_routine_turn(root))
        };
        let Some(root) = root else {
            return Ok(());
        };
        (Happening::Routine { turn, root }, false)
    } else {
        return Ok(());
    };
    if !link.tells && !is_from_there {
        return Ok(());
    }
    let at = now();
    let say = Say {
        id: format!("{NEWS}:{}", event.id),
        about: About {
            to: Some(to.key()),
            seen: rooms.told_up_to(chat, to.group()),
            ..About::default()
        },
        parcel: Parcel::News(Happened {
            what,
            chat: chat.to_string(),
            at,
            is_from_there,
        }),
    };
    let wait = if is_from_there { 0 } else { patience_ms() };
    store.post_later(&say, at + wait, at).map(drop)
}

/// What stands before the id of the event in the outbox.
pub(super) const NEWS: &str = "news";

/// Who on the crew works in `chat`, when it is their own chat or one for a
/// group. What teammates do for each other or by themselves is no news.
pub(super) fn whose(rooms: &RoomsEngine, chat: &str) -> Option<To> {
    let (member, place) = rooms.crew_store().member_and_place(chat)?;
    let member = member.as_str().to_string();
    match place.group() {
        Some(group) => Some(To::Group {
            id: group.to_string(),
            members: vec![member],
        }),
        None if place.is_personal() => Some(To::Member(member)),
        None => None,
    }
}

/// What becomes of news whose time has come.
pub(super) enum Look {
    /// In this order.
    Goes(Vec<Say>),
    /// Until then, in epoch ms.
    Waits(i64),
    Not(Why),
}

/// Why news are not told. For the log, so it holds nothing of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    /// The person does not want to be told what they did not ask for.
    SwitchedOff,
    TooOld,
    Read,
    /// Whoever it is from is not there any more.
    Gone,
    /// It goes on, or something newer is told instead.
    Newer,
    NothingToSay,
}

/// Whether the person still wants to hear of `happened`, and with which words.
pub(super) async fn look(
    store: &MessengerStore,
    rooms: &RoomsEngine,
    next: &Outbound,
    happened: &Happened,
    at: i64,
) -> store::Result<Look> {
    if !happened.is_from_there {
        if !store.link()?.is_some_and(|link| link.tells) {
            return Ok(Look::Not(Why::SwitchedOff));
        }
        if at - happened.at >= TOO_OLD_AFTER_MS {
            return Ok(Look::Not(Why::TooOld));
        }
        let seen = next.about.seen.as_ref();
        if seen.is_some_and(|seen| rooms.has_read(seen)) {
            return Ok(Look::Not(Why::Read));
        }
        // This computer slept, or there was no line. Whoever just opened it
        // reads it there first.
        let patience = patience_ms();
        if patience > 0 && at - next.not_before > patience {
            return Ok(Look::Waits(at + patience));
        }
    }
    let crew = rooms.crew_now();
    let to = next.about.to.as_deref().map(To::of_key);
    let Some(to) = to.filter(|to| is_gone(to, &crew).is_none()) else {
        return Ok(Look::Not(Why::Gone));
    };
    let whom = Whom::of(&to, &crew);
    let said_in = turns_of(rooms, happened);
    let files = &rooms.crew_store().made;
    let is_new = (0..WAITS_FOR_FILES_MS).contains(&(at - happened.at));
    if is_new && files.is_looked_for(&said_in) {
        return Ok(Look::Waits(at + LOOKS_FOR_FILES_MS));
    }
    let made = files.under(&said_in).sentence(&whom.name);
    let told = match &happened.what {
        Happening::Routine { turn, root } => {
            routine(
                rooms,
                happened,
                (turn.as_str(), root.as_str()),
                &whom,
                made,
                at,
            )
            .await
        }
        Happening::Job { id, rev } => {
            let Some(job) = rooms.job(id) else {
                return Ok(Look::Not(Why::Gone));
            };
            let is_newer =
                job.rev != *rev && store.was_posted(&format!("{NEWS}:{}", job.notice_id()))?;
            if job.is_running() || job.is_stopped() || is_newer {
                return Ok(Look::Not(Why::Newer));
            }
            let mut told = of_job(rooms, &job, &whom, made, at).await;
            if happened.is_from_there {
                let asked = store.asked_in(&job.turn_id)?;
                told.answers = asked.and_then(|(_, message)| message);
            }
            Ok(told)
        }
    };
    let told = match told {
        Ok(told) => told,
        Err(why) => return Ok(Look::Not(why)),
    };
    let late = (at - happened.at >= LATE_AFTER_MS).then(|| words::from_then(happened.at, at));
    let text: Vec<String> = late.into_iter().chain(told.parts).collect();
    let text = text.join("\n\n");
    let home = MemberId::parse(whom.id).ok();
    let home = home.and_then(|member| rooms.crew_store().homes().checked_home(&member).ok());
    let (_, event) = next.id.split_once(':').unwrap_or(("", &next.id));
    let answer = Answer {
        id: event,
        who: &whom.name,
        group: whom.group.as_deref(),
        to: &to,
        turn_id: event,
        answers: told.answers,
        text: Some(&text),
        read: None,
        home,
        made: files,
        said_in,
    };
    Ok(Look::Goes(answer.says(&crew)))
}

/// The turns whose files go with news of `happened`.
fn turns_of(rooms: &RoomsEngine, happened: &Happened) -> TurnsOf {
    match &happened.what {
        Happening::Routine { turn, .. } => rooms.routine_made_in(&happened.chat, turn),
        Happening::Job { id, .. } => rooms.job(id).map_or_else(TurnsOf::default, |job| {
            // What the person wrote there was answered there, with its files.
            let first = (!happened.is_from_there).then_some(job.turn_id);
            let rounds = job.round_turns.into_iter().chain(job.ended_turn);
            TurnsOf {
                chat: job.chat_id,
                turns: first.into_iter().chain(rounds).collect(),
            }
        }),
    }
}

/// Who tells it.
struct Whom<'a> {
    id: &'a str,
    name: String,
    group: Option<String>,
}

impl<'a> Whom<'a> {
    fn of(to: &'a To, crew: &CrewState) -> Self {
        let (id, group) = match to {
            To::Member(id) => (id.as_str(), None),
            To::Group { id, members } => {
                let member = members.first().map_or("", String::as_str);
                (member, crew.group(id).map(|group| group.name.clone()))
            }
        };
        let name = name_of(id, crew).unwrap_or_else(|| "A teammate".to_string());
        Self { id, name, group }
    }
}

/// The words of news, a paragraph each.
struct Told {
    parts: Vec<String>,
    /// The person's message there that it answers.
    answers: Option<MessageRef>,
}

impl Told {
    fn of(parts: impl IntoIterator<Item = String>) -> Self {
        Self {
            parts: parts.into_iter().collect(),
            answers: None,
        }
    }
}

/// What the routine `root` brought in `turn`, under its name. `made` says it for
/// an answer without words.
async fn routine(
    rooms: &RoomsEngine,
    happened: &Happened,
    (turn, root): (&str, &str),
    whom: &Whom<'_>,
    made: Option<String>,
    at: i64,
) -> Result<Told, Why> {
    let Some(ran) = rooms.routine_said(&happened.chat, turn, root).await else {
        return Err(Why::NothingToSay);
    };
    if ran.has_newer && at - happened.at >= LATE_AFTER_MS {
        return Err(Why::Newer);
    }
    let who = &whom.name;
    let limit = || match whom.group {
        Some(_) => rooms.limit_of(&happened.chat),
        None => rooms.own_limit(whom.id),
    };
    let end = match (&ran.text, ran.end) {
        (_, RoutineEnd::InCircles(times)) => Some(words::went_in_circles(who, times)),
        (_, RoutineEnd::Failed) => Some(match limit() {
            Limit::Until(until) => words::can_go_on(who, until, at),
            Limit::Reached => words::reached_limit(who),
            Limit::No => words::did_not_work(who),
        }),
        (Some(_), RoutineEnd::Well) => None,
        (None, RoutineEnd::Well) if made.is_some() => made,
        // It went on behind its answer, and that was told.
        (None, RoutineEnd::Well) if turn != root => return Err(Why::NothingToSay),
        (None, RoutineEnd::Well) => Some(words::said_nothing(who)),
    };
    let parts = [ran.title, ran.text, end];
    Ok(Told::of(parts.into_iter().flatten()))
}

/// How `job` stands, with the words of its card, and what was said last, or what
/// was `made` when nothing was said.
async fn of_job(
    rooms: &RoomsEngine,
    job: &Work,
    whom: &Whom<'_>,
    made: Option<String>,
    at: i64,
) -> Told {
    let about = work_words::About {
        name: &whom.name,
        ai: None,
        paused: false,
        now: at,
        next: None,
    };
    // The card has a button for the rest; here the words have to do.
    let reader = Reader {
        asks: job.is_asking(),
        phone: false,
    };
    let card = work_words::words(&job.card(), &about, reader);
    let ended = job.ended_turn.as_deref().unwrap_or_else(|| job.last_turn());
    let said = rooms.said_in_job(&job.chat_id, ended).await;
    let parts = [
        Some(job.goal.clone()),
        Some(card.line),
        card.more,
        said.or(made),
    ];
    Told::of(parts.into_iter().flatten())
}
