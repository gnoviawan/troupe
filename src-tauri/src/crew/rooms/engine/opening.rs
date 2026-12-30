//! What a host that starts does with what the one before it left, before its
//! queue opens.

use std::sync::atomic::Ordering;

use super::routine::is_of_a_run;
use super::{log_turn, now, End, RoomsEngine, Scope, TurnState, Wait};

impl RoomsEngine {
    /// Ends the turns a stopped host left running, which opens the queue. One
    /// that only waited for a place waits again: no agent got anything of it.
    /// That of a routine ends too, because its run did.
    /// Nothing starts before that, so none of them is this host's.
    pub(super) fn open(&self) -> bool {
        if self.is_open() {
            return true;
        }
        let cut_off = self.end_open(Scope::All, |turn| {
            let began = turn.state == TurnState::Running && turn.started_at.is_some();
            (began || is_of_a_run(turn)).then_some(End::Failed("host_stopped"))
        });
        let cut_off = cut_off.and_then(|_| self.end_outlived_runs());
        let queued = cut_off.and_then(|()| self.queue_again());
        match queued.and_then(|()| self.note_what_was_left()) {
            Ok(()) => {
                self.clear_lost_groups();
                // No file comes before this, so none is just being kept.
                self.remove_bytes_without_a_file();
                self.open.store(true, Ordering::Release);
            }
            Err(error) => log::error!("[crew-rooms] the queue stays closed: {error}"),
        }
        self.is_open()
    }

    /// Puts the turns that are taken and have not begun back in the queue.
    fn queue_again(&self) -> rusqlite::Result<()> {
        let mut changed = Vec::new();
        for turn in self.store.open_turns(Scope::All)? {
            if turn.state == TurnState::Running && turn.started_at.is_none() {
                changed.extend(self.store.requeue(&turn.id, Wait::for_the_host(0), now())?);
            }
        }
        for turn in &changed {
            log_turn("waits", turn);
        }
        self.send_changes(&changed);
        Ok(())
    }

    /// Clears the groups that are gone although what was said there is still kept:
    /// a host stopped between the two.
    fn clear_lost_groups(&self) {
        if !self.crew.names_everybody() {
            return;
        }
        let kept = match self.store.group_ids() {
            Ok(kept) => kept,
            Err(error) => {
                log::warn!("[crew-rooms] the groups could not be read: {error}");
                return;
            }
        };
        let crew = self.crew.state();
        let mut uncleared = self.uncleared.lock();
        for group in kept.iter().filter(|group| crew.group(group).is_none()) {
            self.clear_group(&mut uncleared, group);
        }
    }

    /// Removes what the folder of the files holds beside them: parts, and what a
    /// host that stopped in between had written.
    fn remove_bytes_without_a_file(&self) {
        let removed = match self.store.file_ids() {
            Ok(ids) => self.store.files().keep_only(&ids),
            Err(error) => {
                log::warn!("[crew-rooms] the files could not be read: {error}");
                return;
            }
        };
        match removed {
            Ok(0) => {}
            Ok(removed) => log::info!("[crew-rooms] removed the bytes of {removed} lost files"),
            Err(error) => log::warn!(
                "[crew-rooms] bytes without a file are left: {}",
                error.kind()
            ),
        }
    }
}
