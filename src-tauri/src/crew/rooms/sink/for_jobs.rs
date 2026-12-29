//! What a job that goes on by itself has to know of its chat beside the turns:
//! whether the person hears of one that ends now.

use super::RoomsSink;

impl RoomsSink {
    /// Whether a job says when the person hears of the turn that ends in `chat`
    /// now, by `is_a_jobs` of the turn that began that work and whether a person
    /// did. The push and the unread mark ask one after the other and get the
    /// same answer.
    pub(in crate::crew::rooms) fn is_held_back(
        &self,
        chat: &str,
        is_a_jobs: impl FnOnce(&str, bool) -> bool,
    ) -> bool {
        let (turn, root, by_person) = {
            let chats = self.chats.lock();
            let work = chats.works.get(chat).filter(|work| work.is_open());
            let Some(work) = work else {
                return false;
            };
            match &work.held_back {
                Some((turn, is)) if *turn == work.turn => return *is,
                _ => (work.turn.clone(), work.root.clone(), work.by_person),
            }
        };
        // Without the lock: this reads the store.
        let is = is_a_jobs(&root, by_person);
        let mut chats = self.chats.lock();
        if let Some(work) = chats.works.get_mut(chat).filter(|work| work.turn == turn) {
            work.held_back = Some((turn, is));
        }
        is
    }
}
