//! The chats the `/ws` client follows, and how far each one got.
//!
//! The client keeps the same map, and resubscribes from it when a socket drops. The app also
//! replaces the whole link (Reconnect, pairing again, a switch through Troupe Connect), and the
//! new client starts with an empty map: it drops the events of a chat it does not know. This copy
//! outlives the link, so the new client follows the same chats from the same place, as after a
//! dropped socket. The transcript on screen stays, and the host sends only what came after it.

use std::collections::BTreeMap;

use client::cursor::Cursor;
use client::link::Status;
use client::ws::{Command, Output};

use crate::State;

type Cursors = BTreeMap<String, Cursor>;

/// The computer at the other end of a link. A saved computer's route can change while its id
/// stays, and a page's own server has no id before it answers.
#[derive(Clone, Debug, Default)]
struct Computer {
    id: Option<String>,
    base_url: String,
}

impl Computer {
    fn of(config: &client::Config) -> Self {
        Self {
            id: config.expected_host_id.clone(),
            base_url: config.base_url.trim_end_matches('/').to_owned(),
        }
    }

    fn is(&self, other: &Self) -> bool {
        match (&self.id, &other.id) {
            (Some(a), Some(b)) => a == b,
            _ => self.base_url == other.base_url,
        }
    }
}

/// What a chat was missing. The host leaves the events out that it did not keep, so the last one it
/// sends can be before the head.
#[derive(Debug)]
struct Replay {
    head: u64,
    left: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Follows {
    here: Cursors,
    /// What the host said it would send of each chat when it answered the subscribe over this link.
    replays: BTreeMap<String, Replay>,
    /// The id the computer of this link gave when it signed the link in.
    signed_in_as: Option<String>,
    /// What was followed on the computers this window left through Troupe Connect. Their chats
    /// stay in the window, and their ids mean nothing to another computer.
    away: Vec<(Computer, Cursors)>,
}

impl Follows {
    pub(crate) fn contains(&self, session_id: &str) -> bool {
        self.here.contains_key(session_id)
    }

    /// Whether all that the host had written in the chat came, over the link that is there now.
    pub(crate) fn is_read(&self, session: &str) -> bool {
        self.replays.get(session).zip(self.here.get(session)).is_some_and(|(replay, cursor)| replay.left == 0 || cursor.last_seq >= replay.head)
    }

    /// The log of `session` the client reads events from.
    pub(crate) fn log_epoch(&self, session: &str) -> Option<&str> {
        self.here.get(session)?.log_epoch.as_deref()
    }

    /// Reads what a command to the client changes in its map.
    pub(crate) fn sent(&mut self, command: &Command) {
        match command {
            Command::Subscribe { session_id, cursor } => {
                self.replays.remove(session_id);
                self.here.insert(session_id.clone(), cursor.clone());
            }
            Command::Unsubscribe { session_id } => {
                self.replays.remove(session_id);
                self.here.remove(session_id);
            }
            _ => {}
        }
    }

    /// Reads what an answer of the client says about its map.
    pub(crate) fn received(&mut self, output: &Output) {
        match output {
            Output::Status(status) if *status != Status::Live => self.replays.clear(),
            Output::Authenticated(reply) => {
                if let Some(host) = &reply.host {
                    self.signed_in_as = Some(host.id.clone());
                }
            }
            Output::Subscribed(reply) => {
                if let Some(cursor) = self.here.get_mut(&reply.session_id) {
                    cursor.log_epoch = Some(reply.log_epoch.clone());
                    self.replays.insert(reply.session_id.clone(), Replay { head: reply.head_seq, left: reply.replayed });
                }
            }
            Output::Snapshot(snapshot) => {
                if let Some(cursor) = self.here.get_mut(&snapshot.session_id) {
                    cursor.log_epoch = Some(snapshot.log_epoch.clone());
                    cursor.last_seq = snapshot.watermark;
                    self.replays.insert(snapshot.session_id.clone(), Replay { head: snapshot.watermark, left: 0 });
                }
            }
            Output::Degraded { session_id } => {
                self.replays.remove(session_id);
                if let Some(cursor) = self.here.get_mut(session_id) {
                    *cursor = Cursor::default();
                }
            }
            Output::Event(event) => self.applied(event.sid.as_deref(), event.seq),
            Output::RawEvent { sid, seq, .. } => self.applied(sid.as_deref(), *seq),
            Output::SessionLost { session_id, .. } => {
                self.replays.remove(session_id);
                self.here.remove(session_id);
            }
            _ => {}
        }
    }

    fn applied(&mut self, session_id: Option<&str>, seq: u64) {
        let Some(id) = session_id else { return };
        if let Some(cursor) = self.here.get_mut(id) {
            cursor.last_seq = cursor.last_seq.max(seq);
        }
        if let Some(replay) = self.replays.get_mut(id) {
            replay.left = replay.left.saturating_sub(1);
        }
    }

    /// The link moves from `old` to `new`. For another computer the chats followed here wait for
    /// the return to this one, and the ones left on that computer come back. Says whether the
    /// computer stays the same.
    pub(crate) fn link_replaced(&mut self, old: &client::Config, new: &client::Config) -> bool {
        self.replays.clear();
        let mut left = Computer::of(old);
        left.id = self.signed_in_as.clone().or(left.id);
        let next = Computer::of(new);
        if left.is(&next) {
            return true;
        }
        self.signed_in_as = None;
        let back = self.away.iter().position(|(computer, _)| computer.is(&next)).map(|at| self.away.swap_remove(at).1);
        let followed = std::mem::replace(&mut self.here, back.unwrap_or_default());
        if !followed.is_empty() {
            self.away.push((left, followed));
        }
        false
    }
}

impl State {
    /// Follows on the new link every chat the old one followed. A subscribe is no call, so the
    /// call numbers of `begin` stay.
    pub(crate) fn follow_chats_again(&mut self) {
        let chat = &mut self.session.chat;
        // A chat deleted since then has nothing left to show the events in.
        chat.follows.here.retain(|id, _| chat.acp.sessions.contains_key(id) || chat.oneshot_sessions.contains(id));
        let again: Vec<Command> = chat
            .follows
            .here
            .iter()
            .map(|(session_id, cursor)| Command::Subscribe {
                session_id: session_id.clone(),
                // The host says anew where its log ends.
                cursor: Cursor { head_seq: cursor.last_seq, ..cursor.clone() },
            })
            .collect();
        if again.is_empty() {
            return;
        }
        log::info!("[chat] the link was replaced; following {} chat(s) again", again.len());
        for command in again {
            self.send(command);
        }
    }
}
