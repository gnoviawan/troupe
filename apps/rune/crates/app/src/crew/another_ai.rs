//! A teammate goes on with another AI in the chat on screen: from the notice that their AI is used
//! up, or from Brain. The computer opens a new chat for that and says which one (`crew_member_open_chat`
//! with `goOn`). Nothing on screen changes until that one is here: then it takes the place of the old
//! one, with the draft and what waited, and the message that got no answer goes out once more.
//!
//! What waits in the old chat is held back from the press on: the computer ends the turn it waits
//! for, and the old chat takes no message any more. In the new one it goes behind the message that
//! got no answer.
//!
//! A second press, another device and a lost answer all end in the same chat. Only the press that
//! changed it sends the message again. After a lost answer nobody knows whose press that was, so this
//! window counts it as its own unless the message is in the new chat already.
//!
//! A new topic goes the same way, on the AI they have (`new_topic`). What waited then was meant for the
//! topic before: it stays over the box, and only the person sends it.

use std::collections::BTreeMap;

use model::acp::Event;
use model::acp::queries::{last_own_user_prompt, opens_turn};
use model::acp::splice_origin;
use model::acp::types::{Role, SessionStatus};
use model::crew::{CrewMemberView, MemberChat};
use model::crew_places::Place;
use model::crew_requests::APPROVE_NOT_ALLOWED;
use model::crew_works::goes_on_from;
use model::workspace::{Event as WorkspaceEvent, Tab};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::field;
use ui::overlay::ToastKind;

use super::about::brain_agent;
use super::members::Call;
use crate::State;
use crate::chat_view::UserTurn;
use crate::composer::Host;
use crate::composer_drafts::add_below;
use crate::new_chat::QuickView;
use crate::sync::{CLOSED, Pending};

/// How long an answer that is lost may still come true, from the first word of the crew after it.
/// The computer goes on with the change by itself, and an AI needs up to a minute to start.
const MAY_STILL_LAND_S: f64 = 120.0;

/// What was pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Press {
    /// Another AI, in the chat's own notice, which also has the place for a reason.
    Notice,
    /// Another AI, in Brain.
    Brain,
    /// Send, with a new topic before the words. These are the words.
    Topic(String),
}

/// The computer was asked and has not answered.
struct Going {
    member: String,
    agent: String,
    /// What they thought with before.
    brain: Value,
    /// The last message, when it got no answer. The old chat stops with the change, and nobody can
    /// count on its messages after that.
    again: Option<UserTurn>,
    by: Press,
    /// The link closed on the answer.
    lost: bool,
    /// An answer to an earlier press was lost, for this AI: that press may be the one that counts.
    tried: Option<String>,
    /// Since when the crew names the old chat after the answer was lost.
    unchanged_since: Option<f64>,
}

/// `to` is their chat now. `from` stays on screen until it is read.
struct Over {
    member: String,
    from: String,
    to: String,
    agent: String,
    again: Option<UserTurn>,
    /// A new topic began with it, as far as this window did it. The crew knows of the others.
    topic: bool,
    /// The words in the box begin that topic.
    sends: bool,
}

/// Why a chat stayed as it is, and how the talk stood then. It says nothing of what comes later.
struct Refused {
    chat: String,
    /// A new topic was asked for, and not another AI.
    is_topic: bool,
    why: String,
    /// The message that began the last turn, and whether that turn still ran.
    at: (Option<String>, bool),
    /// They worked then, which can also be a job or a helper. When that is over nothing is refused.
    at_work: bool,
}

/// The way back to what somebody thought with.
struct Back {
    toast: u64,
    member: String,
    /// What was picked in its place.
    agent: String,
    brain: Value,
}

#[derive(Default)]
pub(crate) struct OtherAi {
    /// The chat whose list of AIs is open, and the button it hangs on.
    pub(super) open: Option<(String, String)>,
    /// By the chat they go on from.
    going: BTreeMap<String, Going>,
    over: Vec<Over>,
    /// What came into the box of a new chat from the one before it, while it stands there unchanged.
    /// Another window can have sent the same words, or this one before the app ended.
    brought: BTreeMap<String, String>,
    refused: Option<Refused>,
    back: Vec<Back>,
    /// Whose AI is on its way back, and the AIs they had and have in their chat.
    undone: Option<(String, String, String)>,
}

impl OtherAi {
    pub(crate) fn relink(&mut self) {
        self.open = None;
        for going in self.going.values_mut() {
            going.lost = true;
            going.unchanged_since = None;
        }
    }
}

impl State {
    /// Whether the teammate of this chat can go on with another AI in it, from this device.
    pub(super) fn takes_another_ai(&self, chat: &str) -> bool {
        self.crew.is_own_talk(chat) && self.crew.takes.another_ai && self.groups_locked().is_none()
    }

    /// Whether they are on their way from this chat to another one.
    pub(crate) fn goes_on_elsewhere(&self, chat: &str) -> bool {
        let ui = &self.crew_ui.other_ai;
        ui.going.get(chat).is_some_and(|going| !going.lost) || ui.over.iter().any(|over| over.from == chat)
    }

    /// Whether the chat of a new topic is on its way, with the words in this box for it.
    pub(super) fn topic_comes(&self, chat: &str) -> bool {
        let asked = self.crew_ui.other_ai.going.get(chat).is_some_and(|going| !going.lost && matches!(going.by, Press::Topic(_)));
        asked || self.crew_ui.other_ai.over.iter().any(|over| over.from == chat && over.sends)
    }

    /// The AI they go on with, on that way. None for a new topic, which changes no AI.
    pub(crate) fn goes_on_with(&self, chat: &str) -> Option<String> {
        let ui = &self.crew_ui.other_ai;
        let going = ui.going.get(chat).filter(|going| !going.lost && !matches!(going.by, Press::Topic(_))).map(|going| &going.agent);
        let agent = going.or_else(|| ui.over.iter().find(|over| over.from == chat && !over.sends).map(|over| &over.agent))?;
        Some(self.ai_name(agent))
    }

    /// Why this chat stayed with its AI after a press.
    pub(crate) fn another_ai_refused(&self, chat: &str) -> Option<&str> {
        self.went_nowhere(chat, false)
    }

    /// Why no new topic began in this chat after a press on Send.
    pub(super) fn new_topic_refused(&self, chat: &str) -> Option<&str> {
        self.went_nowhere(chat, true)
    }

    fn went_nowhere(&self, chat: &str, is_topic: bool) -> Option<&str> {
        let refused = self.crew_ui.other_ai.refused.as_ref().filter(|refused| refused.chat == chat && refused.is_topic == is_topic)?;
        let still = refused.at == self.talk_stands_at(chat) && (!refused.at_work || self.works_in(chat));
        still.then_some(refused.why.as_str())
    }

    /// See [`Refused::at`].
    fn talk_stands_at(&self, chat: &str) -> (Option<String>, bool) {
        let busy = self.session.chat.acp.sessions.get(chat).is_some_and(|session| session.turn_busy());
        (self.last_turn(chat).map(|message| message.id.clone()), busy)
    }

    /// Whether the person can only read this chat. One that is on its way to another still counts as
    /// the teammate's own.
    pub(crate) fn only_reads(&self, chat: &str) -> bool {
        self.crew.only_to_read(chat) && !self.goes_on_elsewhere(chat)
    }

    /// An AI by the name its user knows.
    pub(super) fn ai_name(&self, id: &str) -> String {
        let listed = self.session.composer.agents.iter().find(|agent| agent.id == id);
        let name = model::setup::agents::crew_name(id, listed.map_or("", |agent| agent.name.as_str()));
        if name.is_empty() { "another AI".to_owned() } else { name }
    }

    /// "Pick another AI", the button `anchor` of a chat's notice: the list of them there, or Brain
    /// where this chat cannot change.
    pub(crate) fn ask_which_ai(&mut self, chat: &str, anchor: String) {
        if !self.takes_another_ai(chat) {
            if let Some(id) = self.crew_member_for_chat(chat).map(|m| m.id.clone()) {
                self.open_member_brain(&id);
            }
            return;
        }
        self.read_agents();
        let agents: Vec<String> = self.session.composer.agents.iter().map(|agent| agent.id.clone()).collect();
        for agent in agents {
            self.sign_in_read(&agent);
        }
        self.crew_ui.other_ai.open = Some((chat.to_owned(), anchor));
    }

    /// The teammate goes on with `agent`, in this chat and in every other one.
    pub(super) fn go_on_with(&mut self, chat: &str, agent: &str, in_notice: bool) {
        self.crew_ui.other_ai.open = None;
        if self.takes_another_ai(chat) {
            self.go_over(chat, agent, if in_notice { Press::Notice } else { Press::Brain });
        }
    }

    /// Asks the computer for the chat in which the talk goes on.
    pub(super) fn go_over(&mut self, chat: &str, agent: &str, by: Press) {
        if self.goes_on_elsewhere(chat) {
            return;
        }
        let Some(member) = self.crew.seat(chat).and_then(|seat| seat.member) else { return };
        let (member, brain) = (member.id.clone(), member.rest.get("brain").cloned().unwrap_or(Value::Null));
        // Brain shows no message, so nobody there asked for one to go out.
        let again = self.last_user_turn(chat).filter(|_| by == Press::Notice && self.is_unanswered(chat));
        let before = self.crew_ui.other_ai.going.remove(chat);
        let is_topic = matches!(by, Press::Topic(_));
        let going = Going { member, agent: agent.to_owned(), brain, again, by, lost: false, tried: None, unchanged_since: None };
        // What was read at the first press counts: since then the old chat may have been closed. A new
        // topic leaves an old message without an answer behind.
        let going = match before {
            Some(Going { agent, tried, brain, again, .. }) => Going { tried: tried.or(Some(agent)), brain, again: again.filter(|_| !is_topic), ..going },
            None => going,
        };
        log::info!("[crew] a teammate goes on {}", if is_topic { "with a new topic" } else { "with another AI" });
        let mut go_on = json!({ "agentId": agent, "insteadOf": chat });
        if is_topic {
            go_on["newTopic"] = json!(true);
        }
        let payload = json!({ "memberId": going.member, "goOn": go_on });
        let ui = &mut self.crew_ui.other_ai;
        ui.refused = None;
        ui.going.insert(chat.to_owned(), going);
        self.acp_step(Event::HoldForLaunch(chat.to_owned()));
        self.call(WsRequestType::CrewMemberOpenChat, payload, Pending::Crew(Call::GoOn(chat.to_owned())));
    }

    /// Whether the last words of the person in this chat got no whole answer. None of a turn that the
    /// computer began: that one goes on by itself. One that the person stopped is over, as far as this
    /// window saw the stop.
    pub(super) fn is_unanswered(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        let Some(session) = acp.sessions.get(chat) else { return false };
        let failed = session.last_error.as_ref().and_then(Option::as_deref).is_some_and(|error| !error.is_empty());
        let mut after = acp.messages.get(chat).into_iter().flatten().rev().take_while(|message| !opens_turn(message));
        let alone = after.all(|message| message.role == Role::User);
        failed || session.turn_busy() || session.status == SessionStatus::Error || alone && !self.was_stopped(chat)
    }

    /// Whether the last turn of this chat ended here because somebody stopped it.
    fn was_stopped(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        let last = self.last_turn(chat).and_then(|message| model::crew_posts::turn_id(&message.id));
        let reason = acp.turn_end_notices.get(chat).map(|end| &end["stopReason"]);
        last.is_some() && last.as_deref() == acp.ended_turn(chat) && reason == Some(&json!("cancelled"))
    }

    pub(super) fn crew_go_on_reply(&mut self, from: &str, result: Result<Option<Value>, WsError>) {
        if !self.crew_ui.other_ai.going.contains_key(from) {
            return;
        }
        match result {
            Ok(answer) => {
                let answer = answer.unwrap_or_default();
                match answer["chatId"].as_str() {
                    // An older host does not know what was asked, and names the chat there is.
                    Some(to) if to != from => {
                        let is = |field: &str| answer[field].as_bool().unwrap_or(false);
                        self.went_over(from, to, is("changed"), is("stopped"));
                    }
                    // Nothing was said in this chat yet, so it is a new topic already.
                    Some(_) if self.begins_topic_from(from) => {
                        self.crew_ui.other_ai.going.remove(from);
                        self.session.chat.acp.leave_queue_to_person(from);
                        self.acp_step(Event::LetQueueGo(from.to_owned()));
                        self.send_first_of_topic(from);
                    }
                    Some(_) => {
                        let member = self.crew_ui.other_ai.going.get(from).map_or("", |going| going.member.as_str());
                        let name = self.crew_name(member);
                        let why = super::member_view::older_words(self, &format!("let {name} go on with another AI here"));
                        self.stays_with_its_ai(from, why);
                    }
                    None => self.stays_with_its_ai(from, "Something went wrong. Try again.".to_owned()),
                }
            }
            Err(error) if error.code == CLOSED => {
                log::warn!("[crew] going on with another AI unanswered: the link closed");
                let Some(going) = self.crew_ui.other_ai.going.get_mut(from) else { return };
                going.lost = true;
                self.tell_refused(from, "Your computer did not answer. If nothing changes here soon, try again.".to_owned());
            }
            Err(error) => {
                log::warn!("[crew] a teammate stays with their AI: {}", error.code);
                let Some(going) = self.crew_ui.other_ai.going.get(from) else { return };
                let (name, ai) = (self.crew_name(&going.member), self.ai_name(&going.agent));
                let is_topic = matches!(going.by, Press::Topic(_));
                let why = match error.code.as_str() {
                    "CREW_MEMBER_BUSY" if is_topic => super::new_topic::still_at_work(&name),
                    "CREW_CHAT_FAILED" if is_topic => format!("{ai} did not start. Try again."),
                    "CREW_MEMBER_BUSY" => format!("{name} is still at work here. Press Stop or wait, then pick {ai} again."),
                    "CREW_CHAT_FAILED" => format!("{ai} did not start. Try again, or pick another one."),
                    "not_found" => format!("{ai} is not on your computer any more. Pick another one."),
                    APPROVE_NOT_ALLOWED => format!("With {ai}, {name} would ask you less. Pick it on a device that can approve."),
                    _ => super::refusals::lasting(&error, "change", &name).unwrap_or_else(|| "Something went wrong. Try again.".to_owned()),
                };
                self.stays_with_its_ai(from, why);
            }
        }
    }

    fn stays_with_its_ai(&mut self, chat: &str, why: String) {
        self.tell_refused(chat, why);
        self.crew_ui.other_ai.going.remove(chat);
        self.acp_step(Event::LetQueueGo(chat.to_owned()));
    }

    /// Whether the way that is open from this chat is the one of a new topic.
    fn begins_topic_from(&self, chat: &str) -> bool {
        self.crew_ui.other_ai.going.get(chat).is_some_and(|going| matches!(going.by, Press::Topic(_)))
    }

    /// Says why, in the notice that was pressed or in the strip over the words. Brain has none.
    fn tell_refused(&mut self, chat: &str, why: String) {
        let Some(going) = self.crew_ui.other_ai.going.get(chat) else { return };
        if going.by == Press::Brain {
            let title = format!("{} did not change here", self.crew_name(&going.member));
            self.toast_error(&title, &why);
        } else {
            self.stays_here(chat, why, matches!(going.by, Press::Topic(_)));
        }
    }

    pub(super) fn stays_here(&mut self, chat: &str, why: String, is_topic: bool) {
        let (at, at_work) = (self.talk_stands_at(chat), self.works_in(chat));
        self.crew_ui.other_ai.refused = Some(Refused { chat: chat.to_owned(), is_topic, why, at, at_work });
    }

    /// The computer has the teammate in another chat now, after a press here. `changed`: the press
    /// that was answered did it. `stopped`: something still ran in the old chat.
    fn went_over(&mut self, from: &str, to: &str, changed: bool, stopped: bool) {
        let ui = &mut self.crew_ui.other_ai;
        let Some(Going { member, agent, brain, again, by, lost, tried, .. }) = ui.going.remove(from) else { return };
        ui.refused = None;
        let ours = changed || lost || tried.is_some();
        let theirs = self.crew.members.iter().find(|m| m.id == member && m.chat_id.as_deref() == Some(to)).map(brain_agent);
        // Another press counted, and it can have been for another AI.
        let agent = if changed { agent } else { theirs.map(str::to_owned).or(tried).unwrap_or(agent) };
        let ended = stopped.then(|| model::crew_room_words::background_stopped(&self.crew_name(&member)));
        if let Press::Topic(words) = by {
            if let Some(ended) = ended {
                self.toasts.push(self.now, ToastKind::Message, "A new topic began".to_owned(), Some(&ended));
            }
            // An answer that was lost can come true a while later. By then the words may be others.
            let sends = !lost || self.topic_begins_with(from).as_ref() == Some(&words);
            return self.take_over(Over { member, from: from.to_owned(), to: to.to_owned(), agent, again: None, topic: true, sends });
        }
        if ours && brain["agentId"].as_str() != Some(agent.as_str()) {
            let name = self.crew_name(&member);
            let title = format!("{name} thinks with {} now, in every chat.", self.ai_name(&agent));
            let toast = self.toasts.push(self.now, ToastKind::Message, title, ended.as_deref());
            self.toasts.action(toast, "Undo");
            self.crew_ui.other_ai.back.push(Back { toast, member: member.clone(), agent: agent.clone(), brain });
        }
        self.take_over(Over { member, from: from.to_owned(), to: to.to_owned(), agent, again: again.filter(|_| ours), topic: false, sends: false });
    }

    /// A toast's button was pressed; it does something here when the toast is one of these.
    pub(crate) fn run_brain_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.other_ai.back.iter().position(|back| back.toast == toast) else { return };
        if self.crew.read_only {
            let why = self.crew.read_only_reason.clone();
            self.toast_error("Not changed back", why.as_deref().unwrap_or(super::member_view::READ_ONLY));
            return;
        }
        if self.crew_ui.mutation_pending {
            // It lies over the one that was pressed, so it takes its place and has the button.
            self.toasts.dismiss(toast);
            self.crew_ui.other_ai.back[at].toast = self.toast_try_again("Not changed back", "Another change is being saved.");
            return;
        }
        let Back { member, agent, brain, .. } = self.crew_ui.other_ai.back.remove(at);
        self.toasts.dismiss(toast);
        let now = self.crew.members.iter().find(|m| m.id == member);
        if now.is_some_and(|m| brain_agent(m) == agent) {
            let had = brain["agentId"].as_str().unwrap_or_default().to_owned();
            self.crew_ui.other_ai.undone = Some((member.clone(), had, agent));
            self.set_member_field(&member, "brain", brain);
        } else {
            self.toast_error("Not changed back", "What they think with was changed since.");
        }
    }

    /// What was undone is saved: only what they think with went back, and not the chat that began
    /// with the other AI.
    fn tell_undone(&mut self) {
        let Some((member, had, has)) = self.crew_ui.other_ai.undone.take() else { return };
        let Some(m) = self.crew.members.iter().find(|m| m.id == member) else { return };
        if brain_agent(m) == had {
            let stays = format!("{}'s own chat stays with {}.", m.name, self.ai_name(&has));
            let title = format!("Groups use {} again.", self.ai_name(&had));
            self.toasts.push(self.now, ToastKind::Message, title, Some(&stays));
        } else if self.crew_ui.mutation_pending {
            self.crew_ui.other_ai.undone = Some((member, had, has));
        }
    }

    /// The crew as the computer has it now came in. `before` is what stood here. A chat that is not a
    /// teammate's own any more gives way to the one that is, whoever changed it.
    pub(super) fn other_ai_watched(&mut self, before: &[CrewMemberView]) {
        self.tell_undone();
        let members = &self.crew.members;
        let chat_of = |id: &str| members.iter().find(|m| m.id == id).map(|m| m.chat_id.clone());
        let ui = &mut self.crew_ui.other_ai;
        let let_go: Vec<String> = ui.going.extract_if(.., |_, going| chat_of(&going.member).is_none()).map(|(from, _)| from).collect();
        // An answer that is lost can be read from the crew. One that still comes says more.
        let landed = ui.going.iter().filter(|(_, going)| going.lost).filter_map(|(from, going)| {
            let to = chat_of(&going.member).flatten().filter(|to| to != from)?;
            Some((from.clone(), to))
        });
        let landed: Vec<_> = landed.collect();
        for going in ui.going.values_mut().filter(|going| going.lost) {
            going.unchanged_since.get_or_insert(self.now);
        }
        for from in let_go {
            self.acp_step(Event::LetQueueGo(from));
        }
        for (from, to) in landed {
            self.went_over(&from, &to, false, false);
        }
        let mut left = Vec::new();
        for m in self.crew.members.iter().filter(|_| self.crew.takes.another_ai || self.crew.takes.new_topic) {
            let Some(to) = &m.chat_id else { continue };
            let was = before.iter().find(|old| old.id == m.id).and_then(|old| old.chat_id.as_deref()).filter(|was| was != to);
            let was = was.filter(|was| self.left_something(was));
            // A link that was away saw no change.
            let earlier = self.crew.chats_of(&m.id).filter(|seat| seat.place == Place::Earlier && self.waits_in(seat.chat));
            let theirs = was.into_iter().chain(earlier.map(|seat| seat.chat));
            for from in theirs.filter(|chat| !self.crew_ui.other_ai.going.contains_key(*chat)) {
                left.push((m.id.clone(), brain_agent(m).to_owned(), from.to_owned(), to.clone()));
            }
        }
        for (member, agent, from, to) in left {
            self.take_over(Over { member, from, to, agent, again: None, topic: false, sends: false });
        }
        // A link that dropped ended the read.
        let unread = self.crew_ui.other_ai.over.iter().map(|over| over.to.clone());
        for to in unread.collect::<Vec<_>>() {
            self.read_new_chat(&to);
        }
    }

    /// Whether words of the person wait in this chat, typed or queued.
    fn waits_in(&self, chat: &str) -> bool {
        let typed = self.draft(&Host::Chat(chat.to_owned())).is_some_and(|draft| !draft.edit.text.is_empty() || !draft.attachments.is_empty());
        typed || self.session.chat.acp.prompt_queues.get(chat).is_some_and(|queue| !queue.is_empty())
    }

    /// Whether the person has something in a chat that was a teammate's own until now, or sees it.
    fn left_something(&self, chat: &str) -> bool {
        let shown = matches!(&self.crew.member_chat, MemberChat::Open { chat_id, .. } if chat_id == chat);
        self.waits_in(chat) || shown || self.has_tab(chat)
    }

    /// Whether a tab of the project on screen holds this chat. One that is only read is in none.
    fn has_tab(&self, chat: &str) -> bool {
        let is_it = |tab: &Tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == chat);
        model::workspace::leaves(self.session.workspace.root()).into_iter().any(|leaf| leaf.tabs.iter().any(is_it))
    }

    fn read_new_chat(&mut self, chat: &str) {
        let read = self.session.chat.loaded.contains(chat) || self.session.chat.restore.error(chat).is_some();
        if !read && !self.session.chat.acp.history_opening(chat) {
            self.restore_chat(chat);
        }
    }

    /// The words that were left in `from` are in its box again, and the teammate talks in `to` by now.
    /// True when they are on their way there since this call.
    pub(super) fn bring_words(&mut self, member: &str, from: &str, to: &str) -> bool {
        let ui = &self.crew_ui.other_ai;
        if ui.going.contains_key(from) || ui.over.iter().any(|over| over.from == from) {
            return false;
        }
        let Some(agent) = self.crew.members.iter().find(|m| m.id == member).map(brain_agent) else { return false };
        let (member, from, to, agent) = (member.to_owned(), from.to_owned(), to.to_owned(), agent.to_owned());
        self.take_over(Over { member, from, to, agent, again: None, topic: false, sends: false });
        true
    }

    /// What is in the box of `chat`, as a message says it. None with files, which nobody can compare.
    fn words_in(&self, chat: &str) -> Option<String> {
        let draft = self.draft(&Host::Chat(chat.to_owned())).filter(|draft| draft.attachments.is_empty() && !draft.edit.text.is_empty())?;
        let typed = field::doc_of(&draft.edit).display_text();
        Some(draft.reply.as_ref().map_or_else(|| typed.clone(), |reply| reply.over(&typed)))
    }

    /// Takes words that were brought into a box out of it again once they are a message there.
    fn leave_out_what_was_said(&mut self) -> bool {
        let mut brought = std::mem::take(&mut self.crew_ui.other_ai.brought);
        brought.retain(|chat, words| self.words_in(chat).as_ref() == Some(words));
        let said: Vec<String> = brought.extract_if(.., |chat, words| self.is_said_in(words, chat)).map(|(chat, _)| chat).collect();
        self.crew_ui.other_ai.brought = brought;
        for chat in &said {
            log::info!("[crew] the words in the box of {chat} were sent already", chat = model::log_ids::redact_session_id(chat));
            let host = Host::Chat(chat.clone());
            *self.draft_mut(&host) = Default::default();
            self.composer_changed(&host);
        }
        !said.is_empty()
    }

    /// Whether the person said `words` in `chat`.
    fn is_said_in(&self, words: &str, chat: &str) -> bool {
        let said = self.session.chat.acp.messages.get(chat).into_iter().flatten();
        let mut own = said.filter(|message| message.role == Role::User && splice_origin(&message.id).is_none());
        own.any(|message| ui::chat::message_text(message).trim() == words.trim())
    }

    fn take_over(&mut self, over: Over) {
        if self.crew_ui.other_ai.over.iter().any(|known| known.from == over.from) {
            return;
        }
        // The new chat has no row in the chat list yet that names its AI.
        self.session.composer.namespaces.insert(over.to.clone(), format!("config:{}", over.agent));
        // What waited goes out behind the message that goes first, or not by itself: that a new topic
        // began can be known only when the chat is read.
        self.session.chat.acp.move_prompt_queue(&over.from, &over.to);
        if over.again.is_some() || self.session.chat.acp.queued_to_go(&over.to) > 0 {
            self.acp_step(Event::HoldForLaunch(over.to.clone()));
        }
        self.read_new_chat(&over.to);
        self.crew_ui.other_ai.over.push(over);
        self.crew_other_ai_tick();
    }

    /// Puts a new chat in the place of the old one, once it is read. A change that never came after a
    /// lost answer holds nothing back any more.
    pub(crate) fn crew_other_ai_tick(&mut self) -> bool {
        let now = self.now;
        let is_over = |going: &Going| going.unchanged_since.is_some_and(|since| now - since >= MAY_STILL_LAND_S);
        let never: Vec<String> = self.crew_ui.other_ai.going.extract_if(.., |_, going| is_over(going)).map(|(from, _)| from).collect();
        for from in never {
            log::info!("[crew] going on with another AI came to nothing");
            self.acp_step(Event::LetQueueGo(from));
        }
        let chats = &self.session.chat;
        let is_here = |to: &str| chats.loaded.contains(to) && !chats.acp.history_opening(to) || chats.restore.error(to).is_some();
        let here: Vec<Over> = self.crew_ui.other_ai.over.extract_if(.., |over| is_here(&over.to)).collect();
        let changed = !here.is_empty();
        for over in here {
            self.put_in_place(over);
        }
        self.leave_out_what_was_said() || changed
    }

    fn put_in_place(&mut self, over: Over) {
        let Over { member, from, to, again, topic, sends, .. } = over;
        let (from, to) = (from.as_str(), to.as_str());
        log::info!("[crew] the chat {to} takes the place of {from}", to = model::log_ids::redact_session_id(to), from = model::log_ids::redact_session_id(from));
        if let MemberChat::Open { chat_id, .. } = &mut self.crew.member_chat
            && chat_id == from
        {
            to.clone_into(chat_id);
        }
        if matches!(&self.new_chat.quick, Some(QuickView::Chat(chat)) if chat == from) {
            self.new_chat.quick = Some(QuickView::Chat(to.to_owned()));
        }
        if self.has_tab(from) {
            self.session.workspace.step(WorkspaceEvent::RemapAgentChatSession(from.to_owned(), to.to_owned(), None));
        }
        self.move_session_temps(from, to);
        self.session.composer.replaced.insert(from.to_owned(), to.to_owned());
        let topic = topic || self.crew.seat(from).is_some_and(|seat| seat.new_topic) || self.began_topic(to);
        if !sends && let Some(words) = self.words_in(from) {
            if self.is_said_in(&words, to) {
                *self.draft_mut(&Host::Chat(from.to_owned())) = Default::default();
            } else {
                self.crew_ui.other_ai.brought.insert(to.to_owned(), words);
            }
        }
        self.move_draft(from, to, topic);
        self.session.chat.acp.move_prompt_queue(from, to);
        if topic {
            self.session.chat.acp.leave_queue_to_person(to);
        }
        self.acp_step(Event::LetQueueGo(from.to_owned()));
        if sends {
            self.acp_step(Event::LetQueueGo(to.to_owned()));
            return self.send_first_of_topic(to);
        }
        // Another device can have been first.
        let said = self.session.chat.acp.messages.get(to).and_then(|messages| last_own_user_prompt(messages));
        let said = said.is_some_and(|message| !self.not_typed(to, &message.id));
        // The computer goes on with a job by itself, and a job has all that its first message asked for.
        let by_job = |turn: &UserTurn| {
            let works = self.crew_ui.works.list.all();
            turn.turn.as_ref().is_some_and(|began| works.iter().any(|work| goes_on_from(work, began)))
        };
        let Some(turn) = again.filter(|turn| !said && !by_job(turn)) else { return self.acp_step(Event::LetQueueGo(to.to_owned())) };
        if !self.send_unanswered(turn, to) {
            let title = format!("{} did not get your last message again", self.crew_name(&member));
            self.toast_error(&title, "It is still in the chat. Send it once more.");
            self.acp_step(Event::LetQueueGo(to.to_owned()));
        }
    }

    fn send_unanswered(&mut self, turn: UserTurn, to: &str) -> bool {
        let open = self.session.chat.acp.sessions.get(to).is_some_and(|chat| !matches!(chat.status, SessionStatus::Closed | SessionStatus::Error));
        open && self.send_turn_again(turn, to)
    }

    /// What is typed and attached in `from`, now in `to`, under what is there. That a new topic is to
    /// begin with it goes along too, unless one began with the change (`topic`).
    fn move_draft(&mut self, from: &str, to: &str, topic: bool) {
        let Some(old) = self.session.composer.drafts.get_mut(&Host::Chat(from.to_owned())) else { return };
        let begins_next = std::mem::take(&mut old.new_topic) && !topic;
        let (edit, attachments, reply) = (std::mem::take(&mut old.edit), std::mem::take(&mut old.attachments), old.reply.take());
        if edit.text.is_empty() && attachments.is_empty() && reply.is_none() && !begins_next {
            return;
        }
        let from_ai = std::mem::take(&mut old.from_ai);
        let host = Host::Chat(to.to_owned());
        // The copy in the store stays until the one of `to` is written, which happens once a page shows
        // that chat. Until then the old copy is found again (`left_words`).
        if let Some(old) = self.session.composer.saved.by_host.get_mut(&Host::Chat(from.to_owned())) {
            old.follows = Some(host.clone());
        }
        let draft = self.draft_mut(&host);
        draft.from_ai.extend(from_ai);
        if draft.edit.text.is_empty() {
            draft.edit = edit;
        } else {
            add_below(&mut draft.edit, &field::doc_of(&edit).display_text());
        }
        draft.attachments.extend(attachments);
        draft.reply = draft.reply.take().or(reply);
        draft.new_topic |= begins_next;
        self.composer_changed(&host);
    }
}

#[cfg(test)]
#[path = "another_ai_tests.rs"]
mod tests;
