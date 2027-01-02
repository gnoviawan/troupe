//! The record of the chats a member has besides its personal one. Each is for
//! one place, a group for example, and never changes it. A personal chat is
//! here once another one took its place, with another AI or for a new topic
//! ([`super::another_ai`]). A row stays as long
//! as the chat can act: the index ([`super::seats`]) is made from the rows, and
//! a chat that is in none would lose the permission gate. So a member who
//! leaves a group ends its chat there, and a deleted group's chats are only
//! marked [`PlaceChat::gone`] until each of them is deleted ([`super::gone`]).

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::CrewMemberChat;
pub use troupe_protocol::ws::CrewPlace as Place;

use super::model::{CrewError, CrewMember, CrewState, MemberId, RetainedChat, MAX_RETAINED_CHATS};
use super::private::{PrivateWork, Retired};
use super::store::{now_ms, CrewStore};
use super::view::CrewView;

/// One chat of a member that is not the personal one it has now. A member has at most one
/// open chat per place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceChat {
    pub chat_id: String,
    pub member_id: String,
    /// The member's `createdAt`: which hire of the id has the chat.
    pub hire: u64,
    pub place: Place,
    /// Epoch ms.
    #[serde(default)]
    pub opened_at: u64,
    /// Since when the chat takes no new turn (epoch ms).
    #[serde(default)]
    pub ended_at: Option<u64>,
    /// The chat is to be deleted. It is still the member's until it is.
    #[serde(default)]
    pub gone: bool,
    /// The user began a new topic after this chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_topic: bool,
}

impl PlaceChat {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.ended_at.is_none() && !self.gone
    }

    fn is_of(&self, member: &str, hire: u64) -> bool {
        self.member_id == member && self.hire == hire
    }

    /// Takes no new turn from `now` on.
    pub(super) fn end(&mut self, now: u64) {
        self.ended_at.get_or_insert(now);
    }
}

/// What becomes of the chat a new one takes the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Replaced {
    /// It has work in it: it stays, and takes no new turn.
    Keep,
    /// The same, and the user began a new topic after it.
    NewTopic,
    /// Nothing was ever said in it.
    Delete,
}

impl CrewState {
    /// The chat `member` works in for `place`, when it has one.
    #[must_use]
    pub fn chat_in<'a>(&'a self, member: &'a CrewMember, place: &Place) -> Option<&'a str> {
        if place.is_personal() {
            return member.chat_id.as_deref();
        }
        self.place_chats
            .iter()
            .find(|chat| {
                chat.is_open() && chat.place == *place && chat.is_of(&member.id, member.created_at)
            })
            .map(|chat| chat.chat_id.as_str())
    }

    /// Every chat of `member`, the personal one first, without those that are
    /// being deleted.
    #[must_use]
    pub fn chats_of(&self, member: &CrewMember) -> Vec<CrewMemberChat> {
        let personal = member.chat_id.iter().map(|chat| CrewMemberChat {
            chat_id: chat.clone(),
            place: Place::Personal,
            ended: false,
            new_topic: false,
            is_long: false,
        });
        let others = self
            .place_chats
            .iter()
            .filter(|chat| !chat.gone && chat.is_of(&member.id, member.created_at))
            .map(|chat| CrewMemberChat {
                chat_id: chat.chat_id.clone(),
                place: chat.place.clone(),
                ended: !chat.is_open(),
                new_topic: chat.new_topic,
                is_long: false,
            });
        personal.chain(others).collect()
    }

    /// Whether anybody's row, on the crew or let go, names `chat`.
    pub(super) fn has_chat(&self, chat: &str) -> bool {
        let personal = |member: &CrewMember| member.chat_id.as_deref() == Some(chat);
        self.members.iter().any(personal)
            || self.place_chats.iter().any(|other| other.chat_id == chat)
            || self.retained_chats.iter().any(|kept| kept.chat_id == chat)
    }

    /// Whether the member `id` hired at `hire` may have a chat for `place`: a
    /// group has to be there and have it as a member.
    pub(super) fn may_work_in(&self, id: &str, hire: u64, place: &Place) -> Result<(), CrewError> {
        self.member(id)
            .filter(|member| member.created_at == hire)
            .ok_or_else(|| CrewError::UnknownMember(id.to_string()))?;
        let Some(group_id) = place.group() else {
            return Ok(());
        };
        let group = self
            .group(group_id)
            .ok_or_else(|| CrewError::UnknownGroup(group_id.to_string()))?;
        if group.members.iter().any(|member| member == id) {
            return Ok(());
        }
        Err(CrewError::Invalid(format!("{id} is not in {group_id}")))
    }

    /// The group `id` was saved, with `before` as its members until then. Who
    /// left it takes no new turn in its chat there, and who came back goes on
    /// in the one it had.
    pub(super) fn group_changed(&mut self, id: &str, before: &[String], now: u64) {
        let Some(group) = self.groups.iter().find(|group| group.id == id) else {
            return;
        };
        for chat in &mut self.place_chats {
            if chat.place.group() == Some(id) && !group.members.contains(&chat.member_id) {
                chat.end(now);
            }
        }
        for joined in group
            .members
            .iter()
            .filter(|member| !before.contains(member))
        {
            let Some(member) = self.members.iter().find(|member| member.id == *joined) else {
                continue;
            };
            let mut had: Vec<&mut PlaceChat> = self
                .place_chats
                .iter_mut()
                .filter(|chat| {
                    !chat.gone
                        && chat.place.group() == Some(id)
                        && chat.is_of(&member.id, member.created_at)
                })
                .collect();
            if had.iter().any(|chat| chat.is_open()) {
                continue;
            }
            had.sort_by_key(|chat| chat.opened_at);
            if let Some(newest) = had.pop() {
                newest.ended_at = None;
            }
        }
    }

    /// Deletes the group `gone`, or what is left of one that is not there: its
    /// chats go too, also those of members who were let go. A group made later
    /// with the same id never finds them.
    pub(super) fn group_deleted(&mut self, gone: &Retired, now: u64) {
        let id = gone.id.as_str();
        let group = self.group(id);
        // Of one that is not there nobody knows whether it was open.
        let was_private = group.is_none_or(|group| group.keeps_to_itself);
        self.groups.retain(|group| group.id != id);
        for chat in &mut self.place_chats {
            if chat.place.group() != Some(id) {
                continue;
            }
            chat.end(now);
            chat.gone = true;
            let work = PrivateWork {
                member_id: chat.member_id.clone(),
                hire: chat.hire,
                group: id.to_string(),
            };
            if was_private && !self.private_work.contains(&work) {
                self.private_work.push(work);
            }
        }
        for kept in &mut self.retained_chats {
            kept.gone |= kept.place.group() == Some(id);
        }
        self.retire(gone);
    }

    /// What is left of the group `gone` gets its new id.
    pub(super) fn retire(&mut self, gone: &Retired) {
        for work in &mut self.private_work {
            gone.rename(&mut work.group);
        }
        let placed = self.place_chats.iter_mut().filter(|chat| chat.gone);
        let placed = placed.map(|chat| &mut chat.place);
        let kept = self.retained_chats.iter_mut().filter(|chat| chat.gone);
        for place in placed.chain(kept.map(|chat| &mut chat.place)) {
            gone.rename_place(place);
        }
    }

    /// `member` was let go at `now` and its folder is parked as `home`: keep
    /// all its chats, with what names them.
    pub(super) fn keep_chats_of(&mut self, member: &CrewMember, home: Option<&str>, now: u64) {
        let (its, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.place_chats)
            .into_iter()
            .partition(|chat| chat.member_id == member.id);
        self.place_chats = others;
        self.private_work.retain(|work| work.member_id != member.id);
        let personal = member
            .chat_id
            .iter()
            .map(|chat| (chat.clone(), Place::Personal, false));
        let its = its
            .into_iter()
            .map(|chat| (chat.chat_id, chat.place, chat.gone));
        for (chat_id, place, gone) in personal.chain(its) {
            self.retained_chats.retain(|kept| kept.chat_id != chat_id);
            self.retained_chats.push(RetainedChat {
                chat_id,
                member_id: member.id.clone(),
                home: home.map(str::to_string),
                place,
                gone,
                name: Some(member.name.clone()),
                avatar: member.avatar.clone(),
                picture: member.picture.clone(),
                left_at: Some(now),
            });
        }
        let over = cut_retained(&mut self.retained_chats);
        if over > 0 {
            log::warn!("[crew] forgot the {over} oldest let-go chats; they no longer reopen");
        }
    }
}

/// Forget the oldest personal chats of let-go members past the limit, and
/// answer how many. The other chats are in no chat list, so the record is the
/// only way to them, and they stay.
pub(super) fn cut_retained(kept: &mut Vec<RetainedChat>) -> usize {
    let personal = kept.iter().filter(|chat| chat.place.is_personal()).count();
    let over = personal.saturating_sub(MAX_RETAINED_CHATS);
    let mut left = over;
    kept.retain(|chat| {
        let goes = left > 0 && chat.place.is_personal();
        left -= usize::from(goes);
        !goes
    });
    over
}

/// One lock per member and place that a chat is opened for.
pub(super) type OpenLocks = Mutex<HashMap<(MemberId, Place), Weak<tokio::sync::Mutex<()>>>>;

impl CrewStore {
    /// Waits until nobody else opens the chat of `member` for `place`. Two
    /// requests never start two chats for one place, and one place never
    /// waits for another.
    pub(super) async fn open_alone(
        &self,
        member: &MemberId,
        place: &Place,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.opening.lock();
            locks.retain(|_, lock| lock.strong_count() > 0);
            let key = (member.clone(), place.clone());
            match locks.get(&key).and_then(Weak::upgrade) {
                Some(lock) => lock,
                None => {
                    let lock = Arc::default();
                    locks.insert(key, Arc::downgrade(&lock));
                    lock
                }
            }
        };
        lock.lock_owned().await
    }

    /// Record `chat` as the one `id`, hired at `hire`, works in for `place`,
    /// which is not its personal chat. The one it had there takes no new turn
    /// from then on, and goes when `replaced` says so. Refused when the hire is
    /// over, when the group is gone or without the member, and when the chat
    /// is somebody's already.
    pub(super) fn record_place_chat(
        &self,
        id: &MemberId,
        hire: u64,
        place: &Place,
        chat: &str,
        replaced: Replaced,
    ) -> Result<CrewView, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.may_work_in(id.as_str(), hire, place)?;
        if next.has_chat(chat) {
            return Err(CrewError::Invalid(
                "that chat is already the chat of a crew member".into(),
            ));
        }
        let now = now_ms();
        for old in &mut next.place_chats {
            if old.is_open() && old.place == *place && old.is_of(id.as_str(), hire) {
                old.end(now);
                old.gone = replaced == Replaced::Delete;
                old.new_topic = replaced == Replaced::NewTopic;
            }
        }
        next.place_chats.push(PlaceChat {
            chat_id: chat.to_string(),
            member_id: id.to_string(),
            hire,
            place: place.clone(),
            opened_at: now,
            ended_at: None,
            gone: false,
            new_topic: false,
        });
        self.finish(next)
    }

    /// Whether `chat` is over because the user began a new topic after it.
    pub(super) fn ended_for_topic(&self, chat: &str) -> bool {
        let state = self.state.lock();
        let mut chats = state.place_chats.iter();
        chats.any(|old| old.chat_id == chat && old.new_topic)
    }

    /// The chats that are to be deleted.
    pub(super) fn gone_chats(&self) -> Vec<String> {
        let state = self.state.lock();
        let placed = state.place_chats.iter().filter(|chat| chat.gone);
        let kept = state.retained_chats.iter().filter(|chat| chat.gone);
        placed
            .map(|chat| chat.chat_id.clone())
            .chain(kept.map(|chat| chat.chat_id.clone()))
            .collect()
    }

    /// Take the row of `chat` out after the chat was deleted. Only a row that
    /// is marked gone goes.
    pub(super) fn forget_gone_chat(&self, chat: &str) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        next.place_chats
            .retain(|other| !other.gone || other.chat_id != chat);
        next.retained_chats
            .retain(|kept| !kept.gone || kept.chat_id != chat);
        self.finish(next)?;
        self.asking.forget(chat);
        self.given.forget(chat);
        Ok(())
    }
}

#[cfg(test)]
impl CrewStore {
    /// Has `member` work in `chat` for the group `group`, which has it.
    pub(crate) fn chat_in_group(&self, member: &str, group: &str, chat: &str) {
        let place = Place::Group {
            id: group.to_string(),
        };
        self.chat_in_place(member, &place, chat);
    }

    /// Has `member` work in `chat` for `place`, which is not personal.
    pub(crate) fn chat_in_place(&self, member: &str, place: &Place, chat: &str) {
        let hire = self.state().member(member).expect("a member").created_at;
        let id = MemberId::parse(member).expect("a member id");
        self.record_place_chat(&id, hire, place, chat, Replaced::Keep)
            .expect("the chat is recorded");
    }
}

/// Raka, hired as `member` on the store tests share, works in `chat` for the
/// group "Shop team", which is `{member}-shop`.
#[cfg(test)]
pub(crate) fn test_place_chat(member: &str, chat: &str) {
    let crew = super::installed_for_test();
    let mut raka = super::test_member(member);
    raka.name = "Raka".to_string();
    crew.upsert_member(raka, None).expect("hired");
    let shop = format!("{member}-shop");
    let group = serde_json::json!({ "id": shop, "name": "Shop team", "members": [member] });
    let group: super::CrewGroup = serde_json::from_value(group).expect("a group");
    crew.upsert_group(group).expect("the group is saved");
    crew.chat_in_group(member, &shop, chat);
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod place_tests;
