//! How a group's conversation is laid out: which entries have a place of their own, in what order,
//! and what stands for several of them.

use std::collections::{BTreeMap, BTreeSet};

use super::{Cause, Entry, Message, Room, Turn, TurnState};

/// One thing the transcript draws, in reading order.
#[derive(Debug, PartialEq, Eq)]
pub enum Item<'a> {
    Message(&'a Message),
    Turn(&'a Turn),
    /// The hand-offs that led to a cap turn, oldest first, as one line. `open` also shows what
    /// they said.
    Chain { cap: &'a Turn, turns: Vec<&'a Turn>, open: bool },
    /// Everybody who read the last messages and still decides whether to answer, as one row. It comes
    /// last, and there is one at most.
    Deciding(Vec<&'a Turn>),
    /// Two or more who were stopped while they decided about one message.
    Stopped(Vec<&'a Turn>),
}

/// The transcript, laid out.
#[derive(Debug, Default)]
pub struct Reading<'a> {
    pub items: Vec<Item<'a>>,
    /// Every turn's hand-offs, in the order it asked.
    handed: BTreeMap<&'a str, Vec<&'a Turn>>,
    /// Hand-offs one collapsed line stands for.
    folded: BTreeSet<&'a str>,
}

impl<'a> Reading<'a> {
    /// The plan card's rows under a turn: what it handed to others.
    pub fn plan(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.asked(id).filter(|t| t.state != TurnState::Refused && !self.folded.contains(t.id.as_str()))
    }

    /// Everything a turn asked of others, what the host turned down included.
    pub fn asked(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.handed.get(id).into_iter().flatten().copied()
    }
}

impl Room {
    /// The hand-off that led to this one. A turn that read the replies follows the last of them.
    fn before(&self, turn: &Turn) -> Option<&Turn> {
        let from = self.turn(turn.from_turn_id.as_deref()?)?;
        match from.cause {
            Cause::Handoff => Some(from),
            Cause::Replies => {
                let asked = self.handed(from.from_turn_id.as_deref()?);
                asked.into_iter().rfind(|t| t.seq < from.seq)
            }
            _ => None,
        }
    }

    /// The hand-offs that led to a cap turn, oldest first. Fewer than two are no chain.
    #[must_use]
    pub fn chain(&self, cap: &Turn) -> Vec<&Turn> {
        if cap.cause != Cause::Cap {
            return Vec::new();
        }
        let ran = |t: &&Turn| {
            t.cause == Cause::Handoff
                && t.state != TurnState::Refused
                && t.request_id == cap.request_id
                && t.seq < cap.seq
        };
        // The host need not say which turn hit the limit: it is the deepest one before it.
        let named = cap.from_turn_id.as_deref().and_then(|id| self.turn(id)).filter(ran);
        let mut next = named.or_else(|| self.turns().filter(ran).max_by_key(|t| (t.hop, t.seq)));
        let mut chain: Vec<&Turn> = Vec::new();
        while let Some(turn) = next.filter(|turn| chain.iter().all(|seen| seen.id != turn.id)) {
            chain.push(turn);
            next = self.before(turn);
        }
        chain.reverse();
        if chain.len() < 2 { Vec::new() } else { chain }
    }

    /// Lay the conversation out: messages by when they were written, turns by when they started.
    /// `opened` has the cap turns whose chain is open. `shows` says that a turn has
    /// something of its own in it, such as a request or a question, so it always shows.
    pub fn read<'a>(&'a self, detailed: bool, opened: &BTreeSet<String>, shows: impl Fn(&Turn) -> bool) -> Reading<'a> {
        let mut reading = Reading::default();
        let in_talk = |entry: &&Entry| !matches!(entry, Entry::Turn(turn) if turn.quiet);
        let mut entries: Vec<&Entry> = self.entries.values().filter(in_talk).collect();
        entries.sort_by_key(|entry| entry.place());
        let retried: BTreeSet<&str> = self.turns().filter_map(|t| t.retry_of.as_deref()).collect();
        for turn in self.turns().filter(|t| t.cause == Cause::Handoff && !retried.contains(t.id.as_str())) {
            if let Some(from) = turn.from_turn_id.as_deref() {
                reading.handed.entry(from).or_default().push(turn);
            }
        }
        for turns in reading.handed.values_mut() {
            turns.sort_by_key(|t| t.seq);
        }
        // Detailed lists every hand-off where it was made, so nothing collapses there.
        let mut chains: BTreeMap<&str, (&Turn, Vec<&Turn>)> = BTreeMap::new();
        for cap in self.turns().filter(|t| !detailed && t.cause == Cause::Cap) {
            let chain = self.chain(cap);
            let Some(first) = chain.first() else { continue };
            if !opened.contains(&cap.id) {
                reading.folded.extend(chain.iter().map(|t| t.id.as_str()));
            }
            chains.insert(first.id.as_str(), (cap, chain));
        }
        let said_nothing = |turn: &Turn| self.only_heard(turn) && !retried.contains(turn.id.as_str()) && !shows(turn);
        let mut stopped: BTreeMap<&str, Vec<&Turn>> = BTreeMap::new();
        let turns = entries.iter().filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(turn.as_ref()),
            Entry::Message(_) => None,
        });
        for turn in turns.filter(|turn| turn.state == TurnState::Stopped && said_nothing(turn)) {
            stopped.entry(turn.request_id.as_str()).or_default().push(turn);
        }
        stopped.retain(|_, turns| turns.len() > 1);
        let mut deciding: Vec<&Turn> = Vec::new();
        for entry in entries {
            let turn = match entry {
                Entry::Message(message) => {
                    reading.items.push(Item::Message(message));
                    continue;
                }
                Entry::Turn(turn) => turn.as_ref(),
            };
            if turn.open() && said_nothing(turn) {
                deciding.push(turn);
                continue;
            }
            if let Some(turns) = stopped.get(turn.request_id.as_str())
                && turns.iter().any(|t| t.id == turn.id)
            {
                // The first of them stands for all.
                if turns[0].id == turn.id {
                    reading.items.push(Item::Stopped(turns.clone()));
                }
                continue;
            }
            if let Some((cap, turns)) = chains.remove(turn.id.as_str()) {
                let open = opened.contains(&cap.id);
                reading.items.push(Item::Chain { cap, turns, open });
            }
            let folded = reading.folded.contains(turn.id.as_str());
            let retried = retried.contains(turn.id.as_str());
            if shows(turn) || (!folded && self.stands_alone(&reading, turn, retried, detailed)) {
                reading.items.push(Item::Turn(turn));
            }
        }
        if !deciding.is_empty() {
            deciding.sort_by_key(|t| t.seq);
            reading.items.push(Item::Deciding(deciding));
        }
        reading
    }

    /// Whether its member heard a message and nothing came of it yet, neither words nor work for others.
    fn only_heard(&self, turn: &Turn) -> bool {
        turn.may_pass && turn.said().is_none() && !self.live.spoke(&turn.id) && self.handed(&turn.id).is_empty()
    }

    /// Whether the member of `turn` still decides whether to answer. What they do before the first
    /// word is not known here.
    #[must_use]
    pub fn decides(&self, turn: &Turn) -> bool {
        turn.open() && self.only_heard(turn)
    }

    /// How many heard a message and do not decide any more: they answer, or have nothing to say.
    #[must_use]
    pub fn decided(&self) -> usize {
        self.all_turns().filter(|turn| turn.quiet || turn.may_pass && !self.decides(turn)).count()
    }

    /// Everybody who heard the message `request`, also who has decided, in the order they were asked.
    #[must_use]
    pub fn heard(&self, request: &str) -> Vec<&Turn> {
        let mut heard: Vec<&Turn> = self.all_turns().filter(|turn| turn.request_id == request && (turn.may_pass || turn.quiet)).collect();
        heard.sort_by(|a, b| (a.seq, &a.id).cmp(&(b.seq, &b.id)));
        heard
    }

    /// Whether somebody read this message, and nobody said anything to it or is about to.
    #[must_use]
    pub fn only_read(&self, message: &str) -> bool {
        let mut heard = self.all_turns().filter(|turn| turn.request_id == message).peekable();
        heard.peek().is_some() && heard.all(|turn| turn.quiet)
    }

    /// Whether a turn has something of its own to show, and not only a row under who asked.
    fn stands_alone(&self, reading: &Reading<'_>, turn: &Turn, retried: bool, detailed: bool) -> bool {
        if turn.state == TurnState::Refused {
            return false;
        }
        if turn.said().is_some() || self.live.spoke(&turn.id) || reading.plan(&turn.id).next().is_some() {
            return true;
        }
        if retried {
            return false;
        }
        let quiet = !turn.open() && turn.state != TurnState::Failed;
        match turn.cause {
            Cause::Replies if quiet => false,
            Cause::Handoff if turn.from_turn_id.as_deref().is_some_and(|id| self.turn(id).is_some()) => {
                detailed && turn.state != TurnState::Queued
            }
            _ => true,
        }
    }
}
