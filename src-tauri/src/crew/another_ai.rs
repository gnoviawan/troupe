//! A member's personal chat goes on with another AI, because a person said so.
//!
//! The chat id is the session of its agent, so another AI needs another chat.
//! [`go_on_with`] starts that one first. Then one save gives the member the new
//! brain and the new chat, and keeps the old chat as one that is over. When
//! anything fails before, nothing has changed. Whoever names a chat that is not
//! the member's any more, as a second press does, gets the one it has now.
//!
//! The old chat is only to be read. The queue of the crew stops what still works
//! for it (`rooms/engine/clean_up.rs`), and the new AI is told so. Its transcript
//! is told to clients as what came before the new one (`continuedFrom`), and the
//! new AI is told the last of it word for word ([`said_before`]). Nobody sums anything up: the old AI
//! may not answer any more, and the new one would take a summary for fact.
//!
//! A new topic is the same change with the same AI ([`GoOn::new_topic`]). The old
//! chat keeps the mark ([`PlaceChat::new_topic`]), and the new one is told only
//! that something was said before and the last of it in short quotes. It waits
//! until nothing works there any more, because nobody would hear of it.

use std::sync::Arc;
use std::time::SystemTime;

use super::approvals::asks_less;
use super::chat::{
    keep_chat, open_member_chat, start_chat, used, AgentResolver, OpenMemberChatError,
};
use super::model::{CrewError, CrewMember, CrewState, MemberBrain, MemberId};
use super::place::{Place, PlaceChat};
use super::rooms::store::By;
use super::rooms::text::{topic_block, Topic};
use super::secrets::contains_secret;
use super::store::{now_ms, CrewStore};
use super::turns::escape_troupe_tags;
use super::view::CrewView;
use crate::acp::chat_turn::live_owner;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::claude_limit::ClaudeLimitHandle;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::host_mcp::chat_reader::{talks, Talk};
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::{AcpManager, AgentActivity};
use crate::logging::redact_session_id;

/// How much of the old chat the new AI is told, in bytes.
const MOST: usize = 12 * 1024;
/// How much of one message, in characters.
const MOST_OF_ONE: usize = 3 * 1024;

/// What a person picked.
pub struct GoOn<'a> {
    /// The other AI, as a `brain.agentId`.
    pub agent: &'a str,
    /// The personal chat the person had on screen.
    pub instead_of: &'a str,
    pub may_approve: bool,
    /// The member keeps its AI, whatever `agent` says, and begins a new topic.
    pub new_topic: bool,
}

/// The member's personal chat after a press.
#[derive(Debug, PartialEq, Eq)]
pub struct WentOn {
    pub chat: String,
    /// Whether this press changed it. Only then the message that got no answer
    /// goes out again: two devices can press at once.
    pub changed: bool,
    /// Whether a helper or a command of the old chat still ran, and was stopped
    /// with this change.
    pub stopped: bool,
}

/// Has the member go on with `picked`, in this chat and in every other one.
///
/// It runs to its end when the caller goes away, as a phone does that is locked
/// while the new AI starts: broken off halfway, it would leave an agent that
/// nobody knows, or a turn in the old chat that goes on later.
///
/// # Errors
/// Nothing has changed then. [`OpenMemberChatError::AtWork`] while a turn runs
/// in the old chat or a request waits there, for a new topic also while a
/// helper, a job or a turn that waits for the limit is not done.
pub async fn go_on_with(
    acp: &Arc<AcpManager>,
    store: &Arc<CrewStore>,
    member_id: &str,
    picked: &GoOn<'_>,
    resolve: impl Fn(&str) -> Option<AgentConfig> + Send + Sync + 'static,
) -> Result<WentOn, OpenMemberChatError> {
    let (acp, store, member_id) = (Arc::clone(acp), Arc::clone(store), member_id.to_string());
    let (agent, instead_of) = (picked.agent.to_string(), picked.instead_of.to_string());
    let (may_approve, new_topic) = (picked.may_approve, picked.new_topic);
    let change = tokio::spawn(async move {
        let picked = GoOn {
            agent: &agent,
            instead_of: &instead_of,
            may_approve,
            new_topic,
        };
        change_ai(&acp, &store, &member_id, &picked, &resolve).await
    });
    change.await.unwrap_or_else(|error| {
        log::error!("[crew] going on with another AI broke off: {error}");
        Err(CrewError::Io("the change did not finish".into()).into())
    })
}

async fn change_ai(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    picked: &GoOn<'_>,
    resolve: AgentResolver<'_>,
) -> Result<WentOn, OpenMemberChatError> {
    let unknown = || CrewError::UnknownMember(member_id.to_string());
    let id = MemberId::parse(member_id).map_err(|_| unknown())?;
    // Whoever opens the chat for a routine or a job waits, and gets the new one.
    let opening = store.open_alone(&id, &Place::Personal).await;
    store.writable()?;
    let crew = store.state();
    let member = crew.member(member_id).cloned().ok_or_else(unknown)?;
    let old = member
        .chat_id
        .as_deref()
        .ok_or_else(|| CrewError::Invalid("the member has no chat yet".into()))?;
    let is_done = !picked.new_topic || store.topic_began_since(old, picked.instead_of);
    if old != picked.instead_of && is_done {
        return Ok(WentOn {
            chat: old.to_string(),
            changed: false,
            stopped: false,
        });
    }
    let picked = &GoOn {
        instead_of: old,
        ..*picked
    };
    if matches!(hold_on(acp, old, picked).await, Hold::AtWork) {
        return Err(OpenMemberChatError::AtWork);
    }
    let is_used = || {
        let metadata = acp.persistence().and_then(|all| all.metadata(old).ok());
        metadata.is_none_or(|metadata| used(&metadata))
    };
    if picked.new_topic && !is_used() {
        // Nothing was said there, so its AI knows nothing yet. It would still be
        // told what the talk was that it goes on with.
        let changed = store.begins_topic_unused(&member)?;
        drop(opening);
        let chat = open_member_chat(acp, store, member_id, resolve).await?;
        return Ok(WentOn {
            chat,
            changed,
            stopped: false,
        });
    }
    let changed = with_ai(&crew, &member, picked)?;
    // The account that was chosen for the old chat is of the old AI.
    let account_of = picked.new_topic.then_some(old);
    let own = Place::Personal;
    let new = start_chat(acp, store, &crew, &changed, &own, account_of, resolve).await?;
    let is_used = is_used();
    // Nobody wrote in an unused one, but it may have gone on from another one.
    let before = if is_used {
        Some(old.to_string())
    } else {
        store.chats_before(old).into_iter().next()
    };
    // Before the save: a window that hears of the new chat reads it at once.
    if let Some(before) = before {
        goes_on_from(acp, &new.chat, &before).await;
    }
    // Something may have begun there while the new AI started.
    let hold = hold_on(acp, old, picked).await;
    let stopped = has_work_left(acp, old).await;
    let recorded = if matches!(hold, Hold::AtWork) {
        Err(OpenMemberChatError::AtWork)
    } else {
        let recorded = store.goes_on_in(&member, picked, &new.chat.0, is_used);
        recorded.map_err(Into::into)
    };
    let chat = keep_chat(acp, store, &changed, &Place::Personal, new, recorded).await?;
    if let Hold::ByLimit(agent) = hold {
        let _ = acp.cancel_prompt(&agent, SessionId(old.to_string())).await;
    }
    let what = if picked.new_topic {
        "begins a new topic"
    } else {
        "goes on with another AI"
    };
    log::info!("[crew] {id} {what}");
    Ok(WentOn {
        chat,
        changed: true,
        stopped,
    })
}

/// Has the history of the chat `new` name `old` as the one before it, so that
/// the app shows both as one talk.
pub(super) async fn goes_on_from(acp: &AcpManager, new: &SessionId, old: &str) {
    let Some(history) = acp.persistence() else {
        return;
    };
    if let Err(error) = history.note_continued_from(&new.0, old).await {
        log::warn!(
            "[crew] chat {} does not say that it goes on from another one: {error}",
            redact_session_id(&new.0)
        );
    }
}

/// What keeps a chat from being over.
enum Hold {
    Nothing,
    /// Only a turn of this agent that got no answer. Some agents hold it open
    /// until the limit has passed.
    ByLimit(AgentId),
    /// A turn runs, a request waits, or the host moves the chat.
    AtWork,
}

async fn hold_on(acp: &AcpManager, chat: &str, picked: &GoOn<'_>) -> Hold {
    let job_goes_on = || super::rooms::has_job_that_goes_on(chat);
    if acp.is_host_moving(chat) || (picked.new_topic && job_goes_on()) {
        return Hold::AtWork;
    }
    let Some(agent) = live_owner(acp, &SessionId(chat.to_string())).await else {
        return Hold::Nothing;
    };
    let Ok(now) = acp.agent_activity(&agent).await else {
        return Hold::Nothing;
    };
    if waits_for_answer(&now) || (picked.new_topic && is_at_work(&now)) {
        return Hold::AtWork;
    }
    match now.active_turns + now.unprompted_sessions {
        0 => Hold::Nothing,
        _ if is_at_limit(acp, &agent) => Hold::ByLimit(agent),
        _ => Hold::AtWork,
    }
}

/// Whether something still works in `chat` or waits there for an answer.
pub(in crate::crew) async fn is_busy(acp: &AcpManager, chat: &str) -> bool {
    if acp.is_host_moving(chat) {
        return true;
    }
    let Some(agent) = live_owner(acp, &SessionId(chat.to_string())).await else {
        return false;
    };
    let now = acp.agent_activity(&agent).await;
    now.is_ok_and(|now| waits_for_answer(&now) || is_at_work(&now))
}

fn waits_for_answer(now: &AgentActivity) -> bool {
    now.pending_permissions + now.pending_questions + now.pending_elicitations > 0
}

/// Whether a new topic would lose something of what the agent does. A turn that
/// waits for the limit counts: the same AI has the same limit, and nobody would
/// send that message again.
fn is_at_work(now: &AgentActivity) -> bool {
    let turns = now.active_turns + now.unprompted_sessions;
    turns + now.running_subagents + now.running_orchestrated_runs > 0
}

/// Whether something works for `chat` beside its turn: a helper, or a command
/// that was left running.
async fn has_work_left(acp: &AcpManager, chat: &str) -> bool {
    let now = activity_for(acp, chat).await;
    now.is_some_and(|now| works_beside(&now))
}

/// Whether a command that was left running goes on for `chat`.
pub(in crate::crew) async fn has_command_left(acp: &AcpManager, chat: &str) -> bool {
    let now = activity_for(acp, chat).await;
    now.is_some_and(|now| now.running_background_commands + now.running_terminals > 0)
}

/// What the agent of `chat` does, when it does that for no other chat.
async fn activity_for(acp: &AcpManager, chat: &str) -> Option<AgentActivity> {
    let agent = live_owner(acp, &SessionId(chat.to_string())).await?;
    // Nobody can say then which of its chats that is for.
    if acp.holds_another_chat(&agent, chat).await {
        return None;
    }
    acp.agent_activity(&agent).await.ok()
}

/// Whether an agent has a helper or a command that goes on beside its turns.
pub(in crate::crew) fn works_beside(now: &AgentActivity) -> bool {
    now.running_subagents
        + now.running_orchestrated_runs
        + now.running_background_commands
        + now.running_terminals
        > 0
}

/// Whether the account of `agent` is at its limit now. The other providers end
/// the turn there.
fn is_at_limit(acp: &AcpManager, agent: &AgentId) -> bool {
    let launch = acp.agent_launch(agent);
    let Some(ClaudeLaunchAuth::Account(account)) = launch.map(|launch| launch.claude) else {
        return false;
    };
    let limits = acp.claude_limit().map(ClaudeLimitHandle::limited_until);
    let until = limits.and_then(|limits| limits.get(&account).copied());
    until.is_some_and(|until| until > SystemTime::now())
}

/// `member` with the AI `picked`. Its model, mode and options were of the old
/// one, so they go with it. A new topic changes none of it.
fn with_ai(
    crew: &CrewState,
    member: &CrewMember,
    picked: &GoOn<'_>,
) -> Result<CrewMember, CrewError> {
    let mut changed = member.clone();
    if picked.new_topic {
        return Ok(changed);
    }
    if changed.brain.agent_id != picked.agent {
        changed.brain = MemberBrain {
            agent_id: picked.agent.to_string(),
            ..MemberBrain::default()
        };
    }
    if !picked.may_approve && asks_less(Some(member), &changed, &crew.rules) {
        return Err(CrewError::ApproveNotAllowed);
    }
    Ok(changed)
}

impl CrewStore {
    /// Records that `member` goes on in `chat` with the AI `picked`. The chat it
    /// had stays when it `is_used`, and takes no new turn.
    pub(crate) fn goes_on_in(
        &self,
        member: &CrewMember,
        picked: &GoOn<'_>,
        chat: &str,
        is_used: bool,
    ) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        if next.has_chat(chat) {
            return Err(CrewError::Invalid(
                "that chat is already the chat of a crew member".into(),
            ));
        }
        // What was changed of the member meanwhile stays.
        let stored = next
            .member(&member.id)
            .filter(|now| now.created_at == member.created_at && now.chat_id == member.chat_id);
        let stored = stored.ok_or_else(|| CrewError::UnknownMember(member.id.clone()))?;
        let mut changed = with_ai(&next, stored, picked)?;
        changed.chat_id = Some(chat.to_string());
        let now = now_ms();
        next.place_chats.push(PlaceChat {
            chat_id: picked.instead_of.to_string(),
            member_id: member.id.clone(),
            hire: member.created_at,
            place: Place::Personal,
            opened_at: 0,
            ended_at: Some(now),
            gone: !is_used,
            new_topic: picked.new_topic && is_used,
        });
        for stored in &mut next.members {
            if stored.id == changed.id {
                stored.clone_from(&changed);
            }
        }
        self.finish(next)
    }

    /// Begins a new topic in the personal chat of `member`, where nobody wrote yet,
    /// so the line stands after the chat before it. Answers whether that is new:
    /// without one, or with a line there, it is a new topic already.
    fn begins_topic_unused(&self, member: &CrewMember) -> Result<bool, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let before = next.place_chats.iter_mut();
        let last = before
            .filter(|old| is_earlier(old, member))
            .max_by_key(|old| old.ended_at);
        let Some(last) = last.filter(|last| !last.new_topic) else {
            return Ok(false);
        };
        last.new_topic = true;
        self.finish(next)?;
        Ok(true)
    }

    /// Whether a new topic began after `instead_of`, the chat a device still has
    /// on screen, and before `chat`, the one of now.
    fn topic_began_since(&self, chat: &str, instead_of: &str) -> bool {
        let before = self.rows_before(chat);
        let on_screen = before.iter().position(|old| old.chat_id == instead_of);
        // Of one that nobody wrote in nothing is kept.
        let mut since = before.iter().take(on_screen.unwrap_or(0) + 1);
        since.any(|old| old.new_topic)
    }

    /// Whether the talk with `member` in its own chat has `chat` in it: it is
    /// that chat, or one from before the member went on with another AI or began
    /// a new topic.
    pub(super) fn shows_chat(&self, member: &str, chat: &str) -> bool {
        let now = self
            .state()
            .member(member)
            .and_then(|it| it.chat_id.clone());
        now.is_some_and(|now| now == chat || self.chats_before(&now).iter().any(|it| it == chat))
    }

    /// The personal chats the member of `chat` had before that one, the newest
    /// first. None when `chat` is not its personal chat now.
    pub(super) fn chats_before(&self, chat: &str) -> Vec<String> {
        let before = self.rows_before(chat).into_iter();
        before.map(|old| old.chat_id).collect()
    }

    /// Whether the personal chat `chat` began a new topic.
    pub(super) fn began_topic(&self, chat: &str) -> bool {
        self.rows_before(chat)
            .first()
            .is_some_and(|old| old.new_topic)
    }

    /// The rows of [`Self::chats_before`].
    pub(super) fn rows_before(&self, chat: &str) -> Vec<PlaceChat> {
        let state = self.state.lock();
        let is_its = |member: &&CrewMember| member.chat_id.as_deref() == Some(chat);
        let Some(member) = state.members.iter().find(is_its) else {
            return Vec::new();
        };
        let mut before: Vec<_> = state
            .place_chats
            .iter()
            .filter(|old| is_earlier(old, member))
            .collect();
        // Two can end in the same moment.
        before.reverse();
        before.sort_by_key(|old| std::cmp::Reverse(old.ended_at));
        before.into_iter().cloned().collect()
    }

    /// What was said last before `chat`, for a session that knows nothing yet.
    /// Of what was said before its topic only that there was something.
    async fn said_before(&self, acp: &AcpManager, chat: &str) -> Option<String> {
        let history = acp.persistence()?;
        let mut told = Vec::new();
        let mut room = MOST;
        let mut topic = None;
        'all: for old in self.rows_before(chat) {
            let said = talks(&history, &old.chat_id).await;
            if let Err(error) = &said {
                log::warn!("[crew] an earlier chat could not be read: {error:?}");
            }
            let said = said.unwrap_or_default();
            if old.new_topic {
                // Another AI may have been picked in the topic.
                let is_told = !told.is_empty() || has_words(&history, chat).await;
                let topic_is = if is_told {
                    Topic::GoesOn
                } else {
                    Topic::Begins
                };
                topic = Some(topic_block(topic_is, &last_words(&said)));
                break;
            }
            for line in said.iter().rev().flat_map(lines) {
                let Some(left) = room.checked_sub(line.len()) else {
                    break 'all;
                };
                room = left;
                told.push(line);
            }
        }
        let told = (!told.is_empty()).then(|| envelope(told));
        let blocks: Vec<String> = topic.into_iter().chain(told).collect();
        (!blocks.is_empty()).then(|| blocks.join("\n"))
    }
}

/// Whether `old` is a personal chat that `member` had and somebody wrote in.
fn is_earlier(old: &PlaceChat, member: &CrewMember) -> bool {
    let is_its = old.member_id == member.id && old.hire == member.created_at;
    is_its && old.place.is_personal() && !old.gone
}

/// Whether an AI took a message in `chat` before the one that is on its way.
/// Without the log nobody knows, and the words for later are never untrue.
async fn has_words(history: &Arc<SessionPersistence>, chat: &str) -> bool {
    let said = talks(history, chat).await;
    said.map_or(true, |said| !said.is_empty())
}

/// What the user wrote last in a chat, or the button that they pressed, and the
/// answer.
fn last_words(said: &[Talk]) -> Vec<(By, &str)> {
    let last = said.iter().rev().find(|talk| talk.origin.is_none());
    let Some(last) = last else {
        return Vec::new();
    };
    let answer = last.said.as_deref().map(|said| (By::Itself, said));
    let by = if last.is_by_ai { By::Button } else { By::User };
    let asked = [(by, last.asked.as_str())];
    asked.into_iter().chain(answer).collect()
}

/// [`CrewStore::said_before`] on this host.
pub(crate) async fn said_before(acp: &AcpManager, chat: &str) -> Option<String> {
    super::installed()?.said_before(acp, chat).await
}

/// The two messages of `talk` as they are told, the newer one first.
fn lines(talk: &Talk) -> Vec<String> {
    let asked_by = if talk.origin.is_some() {
        "Troupe"
    } else if talk.is_by_ai {
        "The user sent words that you wrote, maybe changed"
    } else {
        "The user"
    };
    let answer = talk.said.as_deref().map(|said| ("You", said));
    let both = answer.into_iter().chain([(asked_by, talk.asked.as_str())]);
    both.filter(|(_, words)| !words.trim().is_empty())
        .map(|(who, words)| {
            if contains_secret(words) {
                return format!("{who}: (left out, because it may hold a password or a key)");
            }
            let safe = escape_troupe_tags(words.trim());
            let told: String = safe.chars().take(MOST_OF_ONE).collect();
            let cut = if told.len() < safe.len() {
                " (cut here)"
            } else {
                ""
            };
            // The sign of a quote is one only where a line begins.
            let gap = if told.starts_with('>') { "\n" } else { " " };
            format!("{who}:{gap}{told}{cut}")
        })
        .collect()
}

/// `told` has the newest first.
fn envelope(told: Vec<String>) -> String {
    let told: Vec<String> = told.into_iter().rev().collect();
    format!(
        "<troupe-earlier-chat>\nYou went on with another AI model in this chat. These are the \
         last messages from before that, word for word, the oldest first. There may be more \
         before them. What was said after them, and your notes, count more. The user sees them \
         above and does not see this block. When the last one is the message you are answering \
         now, it had no answer yet. Go on from there, and do not begin anew what is done. Helpers \
         and commands that still ran in the background were stopped, and what they were doing \
         will not be reported. Start again what is still wanted.\n{}\n\
         </troupe-earlier-chat>",
        told.join("\n\n")
    )
}

#[cfg(test)]
#[path = "another_ai_tests.rs"]
mod tests;
