//! Hears whether the talk with a member or in a group is long
//! ([`crate::crew::long_talk`]), and tells the clients.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

use super::RoomsEngine;
use crate::acp::events::EVENT_PROMPT_COMPLETE;
use crate::acp::session_persistence::SessionPersistence;
use crate::crew::place::Place;
use crate::crew::CrewStore;
use crate::web::sink::AcpEvent;

/// The start of the host has enough to do.
const BEGINS_AFTER: Duration = Duration::from_secs(20);
const RESTS_FOR: Duration = Duration::from_millis(50);

impl RoomsEngine {
    pub(in crate::crew::rooms) fn hears_size(&self, chat: &str, event: &AcpEvent) {
        let talks = self.crew.long_talks();
        if event.type_ == EVENT_PROMPT_COMPLETE {
            // The messages of a group are counted in the group.
            let is_own = || self.crew.place_of(chat) == Some(Place::Personal);
            let size = talks.size(chat);
            if !size.is_told && !size.is_long() && is_own() {
                self.read_size(chat);
            }
            return;
        }
        if talks.hears(chat, event, || self.is_member_chat(chat)) {
            if let Some(runtime) = self.runtime.get() {
                runtime.spawn(tell(Arc::clone(&self.crew), Arc::clone(&self.groups_due)));
            }
        }
    }

    /// What was heard before this host started, for each chat a member works in.
    pub(super) fn read_sizes_soon(&self) {
        let (Some(runtime), Some(saved)) = (self.runtime.get(), self.acp.persistence()) else {
            // No log says more than what is heard from here on.
            self.crew.long_talks().note_read();
            return;
        };
        let (crew, groups_due) = (Arc::clone(&self.crew), Arc::clone(&self.groups_due));
        runtime.spawn(async move {
            tokio::time::sleep(BEGINS_AFTER).await;
            let now = crew.state();
            let chats = now.members.iter().flat_map(|member| now.chats_of(member));
            let open = chats.filter(|chat| !chat.ended).map(|chat| chat.chat_id);
            read_sizes(&crew, &saved, open.collect()).await;
            crew.long_talks().note_read();
            // The messages of a group count from here on.
            tell(crew, groups_due).await;
        });
    }

    fn read_size(&self, chat: &str) {
        let (Some(runtime), Some(saved)) = (self.runtime.get(), self.acp.persistence()) else {
            return;
        };
        let (crew, groups_due) = (Arc::clone(&self.crew), Arc::clone(&self.groups_due));
        let chat = chat.to_string();
        runtime.spawn(async move {
            if read_sizes(&crew, &saved, vec![chat]).await {
                tell(crew, groups_due).await;
            }
        });
    }
}

/// Reads the logs of `chats`, with the answer of
/// [`crate::crew::long_talk::LongTalks::read`].
async fn read_sizes(
    crew: &Arc<CrewStore>,
    saved: &Arc<SessionPersistence>,
    chats: Vec<String>,
) -> bool {
    let mut is_news = false;
    for chat in chats {
        // What is not on the disk counts the next time.
        let _ = saved.flush_session(&chat).await;
        let (its_crew, its_saved) = (Arc::clone(crew), Arc::clone(saved));
        let read = move || its_crew.long_talks().read(&its_saved, &chat);
        is_news |= tokio::task::spawn_blocking(read).await.unwrap_or(false);
        tokio::time::sleep(RESTS_FOR).await;
    }
    is_news
}

/// What is long may have changed: sends the crew if so, and the list of groups.
async fn tell(crew: Arc<CrewStore>, groups_due: Arc<Notify>) {
    // It waits for whoever writes the crew.
    if tokio::task::spawn_blocking(move || crew.announce_long())
        .await
        .is_err()
    {
        log::error!("[crew-rooms] which talks are long could not be told");
    }
    groups_due.notify_one();
}
