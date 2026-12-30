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

use std::sync::Arc;
use std::time::SystemTime;

use super::approvals::asks_less;
use super::chat::{keep_chat, start_chat, used, AgentResolver, OpenMemberChatError};
use super::model::{CrewError, CrewMember, CrewState, MemberBrain, MemberId};
use super::place::{Place, PlaceChat};
use super::secrets::contains_secret;
use super::store::{now_ms, CrewStore, CrewView};
use super::turns::escape_troupe_tags;
use crate::acp::chat_turn::live_owner;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::claude_limit::ClaudeLimitHandle;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::host_mcp::chat_reader::{talks, Talk};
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
/// in the old chat or a request waits there.
pub async fn go_on_with(
    acp: &Arc<AcpManager>,
    store: &Arc<CrewStore>,
    member_id: &str,
    picked: &GoOn<'_>,
    resolve: impl Fn(&str) -> Option<AgentConfig> + Send + Sync + 'static,
) -> Result<WentOn, OpenMemberChatError> {
    let (acp, store, member_id) = (Arc::clone(acp), Arc::clone(store), member_id.to_string());
    let (agent, instead_of) = (picked.agent.to_string(), picked.instead_of.to_string());
    let may_approve = picked.may_approve;
    let change = tokio::spawn(async move {
        let picked = GoOn {
            agent: &agent,
            instead_of: &instead_of,
            may_approve,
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
    let _opening = store.open_alone(&id, &Place::Personal).await;
    store.writable()?;
    let crew = store.state();
    let member = crew.member(member_id).cloned().ok_or_else(unknown)?;
    let old = member
        .chat_id
        .as_deref()
        .ok_or_else(|| CrewError::Invalid("the member has no chat yet".into()))?;
    if old != picked.instead_of {
        return Ok(WentOn {
            chat: old.to_string(),
            changed: false,
            stopped: false,
        });
    }
    if matches!(hold_on(acp, old).await, Hold::AtWork) {
        return Err(OpenMemberChatError::AtWork);
    }
    let changed = with_ai(&crew, &member, picked)?;
    let new = start_chat(acp, store, &crew, &changed, &Place::Personal, resolve).await?;
    let history = acp.persistence();
    let metadata = history.as_ref().and_then(|all| all.metadata(old).ok());
    let is_used = metadata.is_none_or(|metadata| used(&metadata));
    // Before the save: a window that hears of the new chat reads it at once.
    if let Some(history) = history.filter(|_| is_used) {
        if let Err(error) = history.note_continued_from(&new.chat.0, old).await {
            log::warn!(
                "[crew] chat {} does not say that it goes on from another one: {error}",
                redact_session_id(&new.chat.0)
            );
        }
    }
    // Something may have begun there while the new AI started.
    let hold = hold_on(acp, old).await;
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
    log::info!("[crew] {id} goes on with another AI");
    Ok(WentOn {
        chat,
        changed: true,
        stopped,
    })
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

async fn hold_on(acp: &AcpManager, chat: &str) -> Hold {
    if acp.is_host_moving(chat) {
        return Hold::AtWork;
    }
    let Some(agent) = live_owner(acp, &SessionId(chat.to_string())).await else {
        return Hold::Nothing;
    };
    let Ok(now) = acp.agent_activity(&agent).await else {
        return Hold::Nothing;
    };
    let waits = now.pending_permissions + now.pending_questions + now.pending_elicitations;
    if waits > 0 {
        return Hold::AtWork;
    }
    match now.active_turns + now.unprompted_sessions {
        0 => Hold::Nothing,
        _ if is_at_limit(acp, &agent) => Hold::ByLimit(agent),
        _ => Hold::AtWork,
    }
}

/// Whether something works for `chat` beside its turn: a helper, or a command
/// that was left running.
async fn has_work_left(acp: &AcpManager, chat: &str) -> bool {
    let Some(agent) = live_owner(acp, &SessionId(chat.to_string())).await else {
        return false;
    };
    // Nobody can say then which of its chats that is for.
    if acp.holds_another_chat(&agent, chat).await {
        return false;
    }
    let now = acp.agent_activity(&agent).await;
    now.is_ok_and(|now| works_beside(&now))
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
/// one, so they go with it.
fn with_ai(
    crew: &CrewState,
    member: &CrewMember,
    picked: &GoOn<'_>,
) -> Result<CrewMember, CrewError> {
    let mut changed = member.clone();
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
    pub(super) fn goes_on_in(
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
        });
        for stored in &mut next.members {
            if stored.id == changed.id {
                stored.clone_from(&changed);
            }
        }
        self.finish(next)
    }

    /// Whether the talk with `member` in its own chat has `chat` in it: it is
    /// that chat, or one from before the member went on with another AI.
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
        let state = self.state.lock();
        let is_its = |member: &&CrewMember| member.chat_id.as_deref() == Some(chat);
        let Some(member) = state.members.iter().find(is_its) else {
            return Vec::new();
        };
        let mut before: Vec<_> = state
            .place_chats
            .iter()
            .filter(|old| old.place.is_personal() && !old.gone)
            .filter(|old| old.member_id == member.id && old.hire == member.created_at)
            .collect();
        before.sort_by_key(|old| std::cmp::Reverse(old.ended_at));
        before.iter().map(|old| old.chat_id.clone()).collect()
    }

    /// What was said last before `chat`, for a session that knows nothing yet.
    async fn said_before(&self, acp: &AcpManager, chat: &str) -> Option<String> {
        let history = acp.persistence()?;
        let mut told = Vec::new();
        let mut room = MOST;
        'all: for old in self.chats_before(chat) {
            let said = match talks(&history, &old).await {
                Ok(said) => said,
                Err(error) => {
                    log::warn!("[crew] an earlier chat could not be read: {error:?}");
                    continue;
                }
            };
            for line in said.iter().rev().flat_map(lines) {
                let Some(left) = room.checked_sub(line.len()) else {
                    break 'all;
                };
                room = left;
                told.push(line);
            }
        }
        (!told.is_empty()).then(|| envelope(told))
    }
}

/// [`CrewStore::said_before`] on this host.
pub(crate) async fn said_before(acp: &AcpManager, chat: &str) -> Option<String> {
    super::installed()?.said_before(acp, chat).await
}

/// The two messages of `talk` as they are told, the newer one first.
fn lines(talk: &Talk) -> Vec<String> {
    let asked_by = if talk.origin.is_some() {
        "Troupe"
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
