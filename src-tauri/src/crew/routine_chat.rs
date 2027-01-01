//! Turns the host starts in a member's home chat for a routine, and the turn
//! a person's routine sentence starts. Both go through [`super::post`];
//! neither logs what the turn says.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::StopReason;
use futures::future::{BoxFuture, FutureExt};
use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::{PromptOrigin, PromptOriginKind};

use super::asking::CannotAsk;
use super::chat::AgentResolver;
use super::group_routine;
use super::initiative::IdeaHost;
use super::model::{CrewGroup, MemberId};
use super::place::Place;
use super::post::{host_agent, paused, start, OwnedResolver, StartError, Turn};
use super::store::CrewStore;
use super::turns::escape_troupe_tags;
use crate::acp::config::AgentConfig;
use crate::acp::provider_errors::{in_circles, WENT_IN_CIRCLES};
use crate::acp::AcpManager;
use crate::automation::engine::{
    GroupPost, LookRule, Looker, MemberChats, Notes, RoutinePost, RoutinePostError, RoutineTurn,
    TurnStarted,
};
use crate::automation::initiative::{Hire, KeptIdea, PlanReading, StartOutcome};
use crate::web::prompt_turn::{complete_prompt_turn, TurnOrigin};
use crate::web::WsRelaySink;

/// How long a routine waits for a busy chat.
const ROUTINE_BUSY_WAIT: Duration = Duration::from_secs(10 * 60);
/// How long a person's sentence waits for a busy chat.
pub const ASK_BUSY_WAIT: Duration = Duration::from_secs(120);
const MAX_SUMMARY_CHARS: usize = 160;

/// What the transcript shows, and the agent reads, for one routine turn. The
/// first line is the marker clients draw.
#[must_use]
pub fn routine_text(name: &str, message: &str) -> String {
    format!(
        "{MARKER}{}\n\n{}",
        escape_troupe_tags(name),
        escape_troupe_tags(message)
    )
}

/// Starts the first line of [`routine_text`].
const MARKER: &str = "Routine · ";
/// Starts the id of the turn of a run.
const TURN: &str = "routine-";
/// Starts the id of the turn in which a person asked for a routine.
const ASK_TURN: &str = "routine-ask-";

/// The id of the turn of `run` in a member's own chat. In a group the turn has
/// another one, and this is what the news of its end are known by: the app makes
/// the same of the run it reads.
pub(super) fn turn_of_run(run: &str) -> String {
    format!("{TURN}{run}")
}

/// The run whose [`turn_of_run`] `turn` is. A person's sentence about a routine
/// is none.
pub(super) fn run_of(turn: &str) -> Option<&str> {
    let run = turn.strip_prefix(TURN)?;
    (!turn.starts_with(ASK_TURN)).then_some(run)
}

/// Whether `turn` is a run of a routine, and not a person's sentence about one.
pub(super) fn is_routine_turn(turn: &str) -> bool {
    run_of(turn).is_some()
}

/// The line over what the routine `name` brought.
pub(super) fn routine_title(name: &str) -> String {
    format!("{MARKER}{name}")
}

/// The first line of [`routine_text`] when `asked` is one: "Routine · Prices".
pub(super) fn routine_line(asked: &str) -> Option<&str> {
    let line = asked.lines().next()?.trim_end();
    line.starts_with(MARKER).then_some(line)
}

/// A person's sentence about a routine, and the group it is meant for when it is
/// not the member's own.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    pub sentence: &'a str,
    pub group: Option<&'a CrewGroup>,
}

/// What the agent reads for a person's routine sentence: a hidden block that
/// says what to do with it, then the sentence.
#[must_use]
pub fn ask_text(asked: Asked<'_>) -> String {
    let (wants, gets) = match asked.group {
        None => (
            "The user wants this to happen on a schedule, when something new shows up in one of \
             your apps, or when a web page changes or a price on it falls."
                .to_string(),
            "the message you will get each time",
        ),
        Some(group) => (
            format!(
                "The user wants this to happen on a schedule in the group \"{}\". Set for_group \
                 to true.",
                escape_troupe_tags(&flat(&group.name))
            ),
            "the message that is posted in the group each time and that you answer there",
        ),
    };
    format!(
        "<troupe-routine-request>\n{wants} Turn it into one routine with the \
         crew_routine_propose tool: a short name, when it runs, and {gets}. If when or what is \
         unclear, ask one short question first. Do not \
         do the task now. The user turns the routine on after you propose it, and does not see \
         this block.\n</troupe-routine-request>\n{}",
        escape_troupe_tags(asked.sentence)
    )
}

fn flat(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sends a person's routine sentence to `member`'s home chat and answers the
/// chat once the member's agent accepted it. From then on the member may suggest
/// one for the group the person picked.
pub async fn ask(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    resolve: AgentResolver<'_>,
    asked: Asked<'_>,
    max_wait: Duration,
) -> Result<String, StartError> {
    let sentence = asked.sentence;
    // With its turn and not before: the chat may still be on another request.
    let (noted, of) = (Arc::clone(store), member.clone());
    let picked = asked.group.map(|group| group.id.clone());
    let on_taken = move || noted.asks_routine_for(&of, picked.as_deref());
    let turn = Turn {
        content: ask_text(asked),
        pictures: Vec::new(),
        record: sentence.to_string(),
        turn_id: format!("{ASK_TURN}{}", uuid::Uuid::new_v4()),
        origin: TurnOrigin::User,
        sent_for: None,
        said: None,
        max_wait,
        still_wanted: None,
        from_phone: None,
        on_taken: Some(Arc::new(on_taken)),
    };
    store.user_wrote(None, sentence, "");
    let never = CancellationToken::new();
    let started = start(acp, relay, store, member, resolve, turn, &never).await?;
    if let Some(running) = started.running {
        let acp = Arc::clone(acp);
        tokio::spawn(async move {
            if complete_prompt_turn(&acp, running).await.is_err() {
                log::warn!("[crew-routines] a routine request turn failed");
            }
        });
    }
    log::info!("[crew-routines] a routine request went to {member}");
    Ok(started.chat.0)
}

/// The host's [`MemberChats`]: the installed crew's home chats.
pub struct HostMemberChats {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    resolve: OwnedResolver,
}

impl HostMemberChats {
    #[must_use]
    pub fn new(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>) -> Arc<Self> {
        Arc::new(Self {
            acp,
            relay,
            resolve: Box::new(host_agent),
        })
    }

    async fn run(
        &self,
        member: MemberId,
        post: RoutinePost,
        on_start: TurnStarted,
        cancel: CancellationToken,
    ) -> Result<RoutineTurn, RoutinePostError> {
        let store = super::installed().ok_or(RoutinePostError::Unavailable("crew_unavailable"))?;
        let text = routine_text(&post.routine_name, &post.text);
        let turn_id = turn_of_run(post.run_id.as_str());
        let turn = Turn {
            content: text.clone(),
            pictures: Vec::new(),
            record: text,
            turn_id: turn_id.clone(),
            origin: TurnOrigin::Host,
            sent_for: Some(PromptOrigin {
                kind: PromptOriginKind::Routine,
                id: post.routine_id.to_string(),
            }),
            said: None,
            max_wait: ROUTINE_BUSY_WAIT,
            still_wanted: None,
            from_phone: None,
            on_taken: None,
        };
        let started = start(
            &self.acp,
            &self.relay,
            &store,
            &member,
            self.resolve.as_ref(),
            turn,
            &cancel,
        )
        .await
        .map_err(|error| match error {
            StartError::Paused => RoutinePostError::Paused,
            StartError::Busy | StartError::KeepsApp | StartError::NoRoom => RoutinePostError::Busy,
            StartError::MemberGone => RoutinePostError::MemberGone,
            StartError::CannotAsk(_) => RoutinePostError::Unavailable(CannotAsk::REASON),
            StartError::Unavailable(reason) => RoutinePostError::Unavailable(reason),
            StartError::Cancelled => RoutinePostError::Cancelled,
        })?;
        let chat_id = started.chat.0.clone();
        on_start(&chat_id);
        let Some(running) = started.running else {
            return Err(RoutinePostError::Unavailable("turn_already_sent"));
        };
        // Detached: a turn that outlives the wait still ends and frees the
        // chat.
        let acp = Arc::clone(&self.acp);
        let mut ended = tokio::spawn(async move { complete_prompt_turn(&acp, running).await });
        let stopped = tokio::select! {
            // A turn that ended is not cancelled: the chat may already run
            // the user's next one.
            biased;
            ended = &mut ended => ended,
            () = tokio::time::sleep(post.timeout) => {
                log::info!("[crew-routines] run {} is still working at its time limit", post.run_id);
                return Err(RoutinePostError::TimedOut);
            }
            () = cancel.cancelled() => {
                // The turn has not ended, so it is the one the chat runs.
                if self.acp.cancel_prompt(&started.agent, started.chat).await.is_err() {
                    log::warn!("[crew-routines] the turn of run {} did not take the cancel", post.run_id);
                }
                return Err(RoutinePostError::Cancelled);
            }
        };
        match stopped {
            // Someone stopped the turn in the chat itself.
            Ok(Ok(StopReason::Cancelled)) => Err(RoutinePostError::Cancelled),
            Ok(Ok(_)) => Ok(RoutineTurn {
                summary: self.summary(&chat_id, turn_id).await,
                chat_id,
            }),
            Ok(Err(error)) if in_circles(&error).is_some() => {
                Err(RoutinePostError::Unavailable(WENT_IN_CIRCLES))
            }
            Ok(Err(_)) | Err(_) => Err(RoutinePostError::Unavailable("turn_failed")),
        }
    }

    /// What the turn said, not an earlier reply in the same chat.
    async fn summary(&self, chat_id: &str, turn_id: String) -> Option<String> {
        let persistence = self.acp.persistence()?;
        match crate::acp::host_mcp::chat_reader::turn_reply(&persistence, chat_id, turn_id).await {
            Ok(reply) => summary_line(&reply?),
            Err(_) => {
                log::warn!("[crew-routines] the reply of a routine turn could not be read");
                None
            }
        }
    }
}

/// The first line of `reply` that says something, secrets removed, at most
/// [`MAX_SUMMARY_CHARS`] characters.
pub(super) fn summary_line(reply: &str) -> Option<String> {
    let line = reply.lines().map(str::trim).find(|line| !line.is_empty())?;
    let safe = super::approvals::redact_title(line, None, None);
    if safe.chars().count() <= MAX_SUMMARY_CHARS {
        return Some(safe);
    }
    let mut cut: String = safe.chars().take(MAX_SUMMARY_CHARS - 1).collect();
    cut.push('…');
    Some(cut)
}

impl MemberChats for HostMemberChats {
    fn home(&self, member: &MemberId) -> Option<PathBuf> {
        let store = super::installed()?;
        // `checked_home` makes a missing folder, so a member who is gone is
        // refused first.
        store.state().member(member.as_str())?;
        store
            .homes()
            .checked_home(member)
            .map_err(|error| {
                log::warn!("[crew-routines] the home of {member} is unusable: {error}")
            })
            .ok()
    }

    fn paused(&self, member: &MemberId) -> bool {
        super::installed().is_some_and(|store| paused(&store, member))
    }

    fn looker(&self, member: &MemberId) -> Option<Looker> {
        let crew = super::installed()?.state();
        let member = crew.member(member.as_str())?;
        Some(Looker {
            hire: super::initiative::hire(member)?,
            name: member.name.clone(),
            agent_id: member.brain.agent_id.clone(),
        })
    }

    fn notes(&self, member: &MemberId) -> Notes {
        let Some(store) = super::installed() else {
            return Notes::default();
        };
        let memory = store.homes().read_memory(member).inspect_err(|error| {
            log::warn!("[crew] the memory of {member} was not read: {error}");
        });
        // A look is no chat, so it is told what every place is told.
        let memory = memory.ok().zip(store.hire_of(member));
        let memory =
            memory.map(|(memory, hire)| store.tellable(&hire, &Place::Initiative, &memory).0);
        Notes {
            role: store.homes().read_role(member).text,
            memory: memory.unwrap_or_default(),
        }
    }

    fn agent(&self, agent_id: &str) -> Option<AgentConfig> {
        (self.resolve)(agent_id)
    }

    fn plan_used<'a>(&'a self, agent: &'a AgentConfig) -> BoxFuture<'a, Option<PlanReading>> {
        super::initiative::plan_used(&self.acp, agent).boxed()
    }

    fn find_turn(&self, hire: &Hire, turn_id: String) -> BoxFuture<'static, StartOutcome> {
        let Some(crew) = super::installed().map(|crew| crew.state()) else {
            return futures::future::ready(StartOutcome::Unknown).boxed();
        };
        let chats = super::initiative::idea_chats(&crew, hire);
        super::initiative::find_turn(self.acp.persistence(), chats, turn_id).boxed()
    }

    fn rules(&self, hire: &Hire) -> Vec<LookRule> {
        super::installed().map_or_else(Vec::new, |crew| super::act::rules(&crew.state(), hire))
    }

    fn act(&self, hire: Hire, ideas: Vec<KeptIdea>) -> BoxFuture<'static, ()> {
        let installed = (super::installed(), crate::automation::service::installed());
        let (Some(crew), Some(service)) = installed else {
            return futures::future::ready(()).boxed();
        };
        let host = IdeaHost {
            acp: Arc::clone(&self.acp),
            relay: Arc::clone(&self.relay),
            crew,
            service,
            busy_wait: Duration::ZERO,
        };
        super::act::start_one(host, hire, ideas).boxed()
    }

    fn post(
        &self,
        member: &MemberId,
        post: RoutinePost,
        started: TurnStarted,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<RoutineTurn, RoutinePostError>> {
        self.run(member.clone(), post, started, cancel).boxed()
    }

    fn crew_folder(&self) -> Option<PathBuf> {
        // It may not be made yet: no step of a group's run opens it.
        Some(super::installed()?.homes().root().to_path_buf())
    }

    fn post_in_group(
        &self,
        to: GroupPost,
        post: RoutinePost,
        started: TurnStarted,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<RoutineTurn, RoutinePostError>> {
        async move {
            let crew = super::installed().ok_or(group_routine::NO_CREW)?;
            let rooms = super::rooms::installed().ok_or(group_routine::NO_CREW)?;
            group_routine::run(&rooms, &crew, to, post, started, cancel).await
        }
        .boxed()
    }
}

#[cfg(test)]
#[path = "routine_chat_tests.rs"]
mod tests;
