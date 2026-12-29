//! What a turn wants from the person: its requests, its question, or something only the member's
//! own chat can show.

use model::acp::answer::Answer;
use model::acp::approvals::PendingQuestion;
use model::acp::Event;
use model::crew_groups::CrewGroupView;
use model::crew_requests::ApprovalRequest;
use model::crew_rooms::{Question, Turn, TurnState};
use serde_json::{json, Value};

use crate::State;

impl State {
    /// The approval requests one turn made: those that wait, and those answered while this
    /// window watched.
    pub(super) fn turn_requests<'a>(
        &'a self,
        turn: &'a Turn,
    ) -> impl Iterator<Item = &'a ApprovalRequest> {
        let of = move |r: &&ApprovalRequest| turn.asked_for(r);
        self.crew_ui
            .approvals
            .requests
            .iter()
            .filter(of)
            .filter(move |r| r.is_pending() || self.crew_result_shown(&r.request_id))
    }

    /// Requests of this group's turns that no loaded entry holds. One from a teammate's chat for a
    /// group is that group's. The host does not say it of any other, so one is only taken here when
    /// it can be nowhere else: this page lacks older entries, and the crew's hand-offs say that it
    /// is this group's, or more turns of the group run than it shows running, or its member is in
    /// no other group and every hand-off between two members is known.
    pub(super) fn stray_requests<'a>(
        &'a self,
        group: &'a CrewGroupView,
    ) -> impl Iterator<Item = &'a ApprovalRequest> {
        let rooms = &self.crew_ui.rooms;
        let shown = rooms.group(&group.id);
        let older = shown.is_some_and(|shown| shown.room.has_more);
        let missing = shown.is_some_and(|shown| {
            let here = shown
                .room
                .turns()
                .filter(|turn| turn.state == TurnState::Running)
                .count();
            rooms.running(&group.id) as usize > here
        });
        let hand_offs = &self.crew_ui.hand_offs;
        let only_here = move |member: &str| {
            hand_offs.complete()
                && !self
                    .crew
                    .groups
                    .iter()
                    .any(|g| g.id != group.id && g.members.iter().any(|id| id == member))
        };
        self.crew_ui.approvals.pending().filter(move |r| {
            if let Some(ours) = self.in_chat_of_group(r, &group.id) {
                return ours && !shown.is_some_and(|shown| super::places::made_in(&shown.room, r));
            }
            let Some(turn) = r.turn_id.as_deref().and_then(|id| id.strip_prefix("crew-")) else {
                return false;
            };
            if !older || rooms.group_of(turn).is_some() {
                return false;
            }
            match hand_offs.group_of(turn) {
                Some(listed) => listed == Some(group.id.as_str()),
                None => self.crew_approval_member(r).is_some_and(|m| {
                    group.members.contains(&m.id) && (missing || only_here(&m.id))
                }),
            }
        })
    }

    /// The question a turn waits on, until it is answered here.
    pub(super) fn turn_question<'a>(&self, turn: &'a Turn) -> Option<&'a Question> {
        let asks = turn.question.as_ref().filter(|_| turn.open())?;
        let answered = self.crew_ui.rooms.answered.get(&turn.id);
        answered
            .is_none_or(|(id, _)| *id != asks.question_id)
            .then_some(asks)
    }

    /// What was answered here to the turn's question, while the turn goes on.
    pub(super) fn turn_answer(&self, turn: &Turn) -> Option<&str> {
        let (id, words) = self
            .crew_ui
            .rooms
            .answered
            .get(&turn.id)
            .filter(|_| turn.open())?;
        turn.question
            .as_ref()
            .is_none_or(|asks| asks.question_id == *id)
            .then_some(words.as_str())
    }

    /// The turn's chat waits for something only that chat can show. A member can also ask once
    /// their turn is done, when a sub-agent reported and they went on. The host says that only of
    /// the chat, so it stands by the last turn of that chat. It can also be about something the person
    /// asked there since, so the words for a turn that is done name the chat.
    pub(super) fn turn_blocked(&self, turn: &Turn) -> bool {
        let Some(chat) = turn
            .chat_id
            .as_deref()
            .filter(|chat| self.chat_needs_you(chat, false))
        else {
            return false;
        };
        match turn.state {
            TurnState::Running => {
                turn.question.is_none()
                    && !self.asks_for_group(chat)
                    && !self.turn_requests(turn).any(ApprovalRequest::is_pending)
            }
            TurnState::Done => {
                let rooms = &self.crew_ui.rooms;
                // What their own chat asks since they have one for this group is not about it.
                if self.has_moved_to_group(turn) {
                    return false;
                }
                let same =
                    |other: &&Turn| other.chat_id.as_deref() == Some(chat) && other.id != turn.id;
                let newer = |other: &Turn| other.started_at > turn.started_at;
                let asked = self
                    .crew_ui
                    .approvals
                    .pending()
                    .any(|request| request.session_id == chat);
                !asked
                    && !rooms
                        .groups
                        .values()
                        .flat_map(|room| room.room.turns())
                        .filter(same)
                        .any(newer)
            }
            _ => false,
        }
    }

    /// Whether a turn waits for the user, in whatever way.
    pub(super) fn turn_needs(&self, turn: &Turn) -> bool {
        self.turn_requests(turn).any(ApprovalRequest::is_pending)
            || self.turn_question(turn).is_some()
            || self.turn_blocked(turn)
    }

    /// Whether a turn has something of the user's to show: what it waits for, what was answered
    /// here, which stays where it was, or what it left behind.
    pub(super) fn turn_shows(&self, turn: &Turn) -> bool {
        self.turn_needs(turn)
            || self.turn_requests(turn).next().is_some()
            || self.turn_answer(turn).is_some()
            || self.turn_remembered(turn)
            || self.turn_learned(turn)
            || self.turn_offers_skill(turn)
            || self.turn_suggested(turn)
            || self.turn_has_work(turn)
    }

    /// Answer a member's question through the way every chat's question is answered.
    pub(crate) fn answer_turn_question(
        &mut self,
        turn: &str,
        chat: Option<&str>,
        question: &Question,
        values: Vec<String>,
    ) {
        let answered = &self.crew_ui.rooms.answered;
        let id = question.question_id.clone();
        if values.is_empty()
            || answered.get(turn).is_some_and(|(done, _)| *done == id)
            || self.groups_locked().is_some()
        {
            return;
        }
        let said = |value: &String| {
            let picked = question
                .options
                .iter()
                .find(|choice| choice.answer() == value);
            picked.map_or_else(|| value.clone(), |choice| choice.label.clone())
        };
        let words = values.iter().map(said).collect::<Vec<_>>().join(", ");
        self.crew_ui
            .rooms
            .answered
            .insert(turn.to_owned(), (id.clone(), words));
        self.session.chat.reader.picks.forget(&id);
        log::info!("[crew.rooms] answer question {id}");
        // The member's chat may be loaded here too: answering through it drops its own card.
        if self.session.chat.acp.pending_questions.contains_key(&id) {
            self.acp_step(Event::AnswerQuestion(id, values));
            return;
        }
        let options: Vec<Value> = question
            .options
            .iter()
            .map(|o| json!({"value": o.answer(), "label": o.label, "description": o.description}))
            .collect();
        let pending = PendingQuestion {
            question_id: id,
            agent_id: question.agent_id.clone(),
            session_id: chat.unwrap_or_default().to_owned(),
            question: json!(question.text),
            options: Value::Array(options),
            allow_free_text: Some(question.allow_free_text),
            multi_select: Some(question.multi_select),
        };
        self.send_answer(Answer::Question { pending, values });
    }

    /// An answer did not get through: the question is back.
    pub(crate) fn turn_answer_refused(&mut self, question: &str) {
        self.crew_ui
            .rooms
            .answered
            .retain(|_, (id, _)| id != question);
    }
}
