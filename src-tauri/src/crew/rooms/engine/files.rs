//! The files of a group: giving them to the members a turn is for, and removing
//! them once their message is gone. How they come is in [`super::arriving`].
//!
//! A member gets a copy in its home, because its agent works there and may
//! change what it was given. What the host keeps stays as it was sent.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, ImageContent};
use base64::Engine as _;

use super::{now, Active, RoomsEngine};
use crate::crew::home::is_parked_name;
use crate::crew::rooms::files::{
    copy_path, put_copy, remove_copy, shown_to_agents, RoomFile, MAX_FILES,
};
use crate::crew::rooms::model::{Cause, RoomError, Turn};
use crate::crew::rooms::store::{FileCopy, GroupFile};
use crate::crew::rooms::text::{self, Given};
use crate::crew::MemberId;

/// How long a file waits for its message.
pub(super) const MAX_WAIT_MS: i64 = 24 * 60 * 60 * 1000;
/// The files of earlier messages one turn brings along.
const MAX_EARLIER: usize = 8;
/// Dead files one look removes.
const MAX_REMOVED: usize = 50;

/// The one thread that removes files, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Removing {
    #[default]
    Nothing,
    Runs,
    /// Something changed since it began, so it has to look again.
    RunsAgain,
}

/// The engine on the thread that removes files. When that thread panics, the
/// next look starts another one.
struct Remover(Arc<RoomsEngine>);

impl Drop for Remover {
    fn drop(&mut self) {
        // Every other end says so itself, and another one may run by now.
        if std::thread::panicking() {
            log::error!("[crew-rooms] removing files stopped; the next look goes on");
            *self.0.removing.lock() = Removing::Nothing;
        }
    }
}

/// What became of a file that was dead when it was looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Removed {
    Yes,
    /// A client sent it again meanwhile, so it stays.
    CameAgain,
    /// A turn that runs was given it.
    InUse,
}

/// What a turn brings for the files around it.
#[derive(Default)]
pub(super) struct Brought {
    /// The names, for the transcript of the member's chat.
    pub(super) names: String,
    /// The hidden block for the agent.
    pub(super) block: String,
    /// The pictures of the message, for an agent that takes them.
    pub(super) pictures: Vec<ContentBlock>,
}

pub(super) fn invalid(message: impl Into<String>) -> RoomError {
    RoomError::Invalid(message.into())
}

impl RoomsEngine {
    /// The files `ids` that wait to be sent to `group`. Fails when one of them
    /// does not.
    pub(super) fn files_to_send(
        &self,
        group: &str,
        ids: &[String],
    ) -> Result<Vec<RoomFile>, RoomError> {
        if ids.len() > MAX_FILES {
            return Err(invalid(format!("a message may have {MAX_FILES} files")));
        }
        let is_twice = |(at, id): (usize, &String)| ids[..at].contains(id);
        if ids.iter().enumerate().any(is_twice) {
            return Err(invalid("a message has the same file twice"));
        }
        let files = self.store.waiting_files(group, ids)?;
        let are_here = files.iter().all(|file| self.store.files().has(&file.id));
        if files.len() != ids.len() || !are_here {
            return Err(RoomError::FileNotFound);
        }
        Ok(files)
    }

    /// [`Self::files_for`] on a thread that may wait: they can hold 80 MB.
    pub(super) async fn bring_files(
        self: &Arc<Self>,
        turn: &Turn,
        chat: &str,
    ) -> rusqlite::Result<Brought> {
        let (engine, turn, chat) = (Arc::clone(self), turn.clone(), chat.to_string());
        let bringing = tokio::task::spawn_blocking(move || engine.files_for(&turn, &chat));
        bringing.await.unwrap_or_else(|error| {
            log::error!("[crew-rooms] bringing files stopped: {error}");
            Err(rusqlite::Error::InvalidQuery)
        })
    }

    /// Gives the member of `turn`, which goes to `chat`, the files of the
    /// message it is about, and those of the earlier ones it is told of.
    fn files_for(&self, turn: &Turn, chat: &str) -> rusqlite::Result<Brought> {
        let Some(group) = turn.group_id.as_deref() else {
            return Ok(Brought::default());
        };
        let asked = match turn.cause {
            Cause::Message | Cause::Handoff => self.store.files_of(&turn.request_id)?,
            // Only for a chat that has nothing yet of the work it goes on with.
            Cause::Replies | Cause::Cap | Cause::Continue => {
                match self.store.goes_on_with(turn, chat)? {
                    Some(first) => self.store.files_of(&first.request_id)?,
                    None => Vec::new(),
                }
            }
        };
        let mut earlier = Vec::new();
        for posted in self.store.recent(turn, chat, text::MAX_RECENT)?.posted {
            if posted.member.is_none() && posted.id != turn.request_id {
                earlier.extend(self.store.files_of(&posted.id)?);
            }
        }
        let left_out = earlier.len().saturating_sub(MAX_EARLIER);
        let earlier = earlier.split_off(left_out);

        let mut pictures = Vec::new();
        let shown = shown_to_agents(&asked);
        let mut asked_for = self.give(&turn.member_id, chat, group, &asked, |file, bytes| {
            if shown.contains(file.id.as_str()) {
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                let picture = ImageContent::new(data, file.mime_type.clone());
                pictures.push(ContentBlock::Image(picture));
            }
        });
        for given in &mut asked_for {
            given.is_too_large =
                given.file.is_for_agents() && !shown.contains(given.file.id.as_str());
        }
        let earlier = self.give(&turn.member_id, chat, group, &earlier, |_, _| {});
        // A second try shows only that it is one.
        let is_again = self.store.tried_in(turn)?.as_deref() == Some(chat);
        let names = if asked.is_empty() || is_again {
            String::new()
        } else {
            text::names_line(&asked)
        };
        Ok(Brought {
            names,
            block: text::files_block(&asked_for, &earlier, left_out),
            pictures,
        })
    }

    /// Gives the member that looks back from `chat` the files of the message with
    /// `seq` in `group`, and answers what it reads about them.
    pub(super) fn files_of_piece(
        &self,
        member: &str,
        chat: &str,
        group: &str,
        seq: i64,
    ) -> rusqlite::Result<String> {
        let files = self.store.files_at(group, seq)?;
        let given = self.give(member, chat, group, &files, |_, _| {});
        Ok(text::files_block(&[], &given, 0))
    }

    /// Puts `files` in the home of `member`. One that cannot be put there is
    /// named without a path, so nobody works on without knowing that it is
    /// missing. `read` gets the bytes of each that could be read.
    fn give(
        &self,
        member: &str,
        chat: &str,
        group: &str,
        files: &[RoomFile],
        mut read: impl FnMut(&RoomFile, &[u8]),
    ) -> Vec<Given> {
        let mut given = Vec::with_capacity(files.len());
        for file in files {
            let name = file.copy_name();
            let copied = self.store.files().read(&file.id).and_then(|bytes| {
                read(file, &bytes);
                let id = MemberId::parse(member).map_err(std::io::Error::other)?;
                // Who was let go meanwhile gets no new folder for it.
                let home = self.crew.homes().removable_home(&id)?;
                self.store
                    .note_copy(&file.id, member, chat)
                    .map_err(std::io::Error::other)?;
                put_copy(&home, group, &name, &bytes)
            });
            if let Err(error) = &copied {
                log::warn!(
                    "[crew-rooms] {member} did not get file {} ({:?})",
                    file.id,
                    error.kind()
                );
            }
            given.push(Given {
                file: file.clone(),
                path: copied.is_ok().then(|| copy_path(group, &name)),
                is_too_large: false,
            });
        }
        given
    }

    /// [`Self::remove_files`] on a thread that may wait, when there is one to
    /// remove. The queue goes on meanwhile. Answers whether there is none.
    pub(super) fn remove_files_beside(self: &Arc<Self>) -> bool {
        if !self.has_files_to_remove() {
            return true;
        }
        let Some(runtime) = self.runtime.get() else {
            return false;
        };
        let mut removing = self.removing.lock();
        if *removing != Removing::Nothing {
            *removing = Removing::RunsAgain;
            return false;
        }
        *removing = Removing::Runs;
        let remover = Remover(Arc::clone(self));
        runtime.spawn_blocking(move || loop {
            remover.0.remove_files();
            let mut removing = remover.0.removing.lock();
            if *removing == Removing::Runs {
                *removing = Removing::Nothing;
                return;
            }
            *removing = Removing::Runs;
        });
        false
    }

    /// What cannot be read may have one: [`Self::remove_files`] then says why.
    fn has_files_to_remove(&self) -> bool {
        // A crew that could not be read has nobody in it.
        if self.crew.writable().is_err() {
            return false;
        }
        if self.has_parts_to_give_up() {
            return true;
        }
        let dead = self.store.dead_files(waited_since(), 1);
        let copies = self.store.copy_holders();
        dead.map_or(true, |dead| !dead.is_empty())
            || copies.map_or(true, |holders| {
                holders.iter().any(|member| self.was_let_go(member))
            })
    }

    /// Removes the files whose message is gone, and the copies of members who
    /// were let go. What a teammate changed or made is never touched. Answers
    /// whether nothing is left to remove.
    pub(super) fn remove_files(&self) -> bool {
        // A crew that could not be read has nobody in it.
        if self.crew.writable().is_err() {
            return true;
        }
        self.give_up_parts();
        let dead = match self.store.dead_files(waited_since(), MAX_REMOVED) {
            Ok(dead) => dead,
            Err(error) => {
                log::warn!("[crew-rooms] the files to remove could not be read: {error}");
                return false;
            }
        };
        let mut left = 0;
        for file in &dead {
            match self.remove_file(file) {
                Ok(Removed::Yes) => log::info!("[crew-rooms] removed file {}", file.file.id),
                Ok(Removed::CameAgain) => {}
                Ok(Removed::InUse) => left += 1,
                Err(error) => {
                    log::warn!("[crew-rooms] file {} is left: {error}", file.file.id);
                    left += 1;
                }
            }
        }
        // There may be more than one look removes.
        if dead.len() == MAX_REMOVED && left < dead.len() {
            self.wake();
        }
        let none_with_let_go = self.remove_let_go_copies().unwrap_or_else(|error| {
            log::warn!("[crew-rooms] copies of a let-go member are left: {error}");
            false
        });
        left == 0 && none_with_let_go
    }

    /// Removes one file with its copies, unless a turn that runs was given it.
    pub(super) fn remove_file(&self, file: &GroupFile) -> Result<Removed, RoomError> {
        let copies = self.store.copies_of(&file.file.id)?;
        if copies.iter().any(|copy| self.is_in_use(copy)) {
            return Ok(Removed::InUse);
        }
        for copy in &copies {
            self.remove_copy(copy)?;
        }
        Ok(if self.forget_dead(&file.file.id)? {
            Removed::Yes
        } else {
            Removed::CameAgain
        })
    }

    /// Whether `member` is no longer on the crew. A crew that lost some of its
    /// record says nothing about who is not in it.
    pub(in crate::crew::rooms) fn was_let_go(&self, member: &str) -> bool {
        self.crew.names_everybody() && self.crew.state().member(member).is_none()
    }

    /// The copies of members who are no longer on the crew. Their folders were
    /// put aside, so that is where the copies are.
    fn remove_let_go_copies(&self) -> Result<bool, RoomError> {
        let mut none_left = true;
        for member in self.store.copy_holders()? {
            if self.was_let_go(&member) {
                none_left &= self.remove_copies(&self.store.copies_for(&member)?)?;
            }
        }
        Ok(none_left)
    }

    /// Removes `copies` as long as who has them is gone: an id may be on the crew
    /// again since they were looked up.
    pub(super) fn remove_copies(&self, copies: &[FileCopy]) -> Result<bool, RoomError> {
        let mut none_left = true;
        for copy in copies {
            if !self.was_let_go(&copy.member) {
                continue;
            }
            if self.is_in_use(copy) {
                none_left = false;
            } else {
                self.remove_copy(copy)?;
            }
        }
        Ok(none_left)
    }

    /// Whether the member may be working with the copy now.
    fn is_in_use(&self, copy: &FileCopy) -> bool {
        let on_a_turn = |active: &Active| active.member == copy.member;
        self.active.lock().values().any(on_a_turn)
            || self.sink.running_turn(&copy.chat).is_some()
            || self.sink.late(&copy.chat).is_some()
    }

    fn remove_copy(&self, copy: &FileCopy) -> Result<(), RoomError> {
        let GroupFile { group, file } = &copy.file;
        let homes = self.crew.homes();
        let mut places = Vec::new();
        if let Ok(member) = MemberId::parse(&copy.member) {
            if is_folder(&homes.home_dir(&member)) {
                places.push(homes.removable_home(&member).map_err(RoomError::Disk)?);
            }
            for name in homes.parked_names().map_err(RoomError::Disk)? {
                if is_parked_name(&member, &name) && is_folder(&homes.parked_dir(&name)) {
                    places.push(homes.checked_parked(&name).map_err(RoomError::Disk)?);
                }
            }
        }
        match self.store.files().read(&file.id) {
            Ok(bytes) => {
                for place in places {
                    remove_copy(&place, group, &file.copy_name(), &bytes)
                        .map_err(RoomError::Disk)?;
                }
            }
            // Nothing tells any more whether the member changed its copy.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(RoomError::Disk(error)),
        }
        self.store.copy_gone(&file.id, &copy.member)?;
        Ok(())
    }
}

/// A file that came before this and has no message yet is not waited for.
pub(super) fn waited_since() -> i64 {
    now().saturating_sub(MAX_WAIT_MS)
}

/// A link in its place is not the host's.
fn is_folder(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}
