//! The host tool `crew_look_back`: a member looks something up in what it did
//! before, in any of its own places. It is told nothing of another member's
//! chats, nothing from before its hire, and nothing of a group that keeps to
//! itself, unless it looks from inside that group.
//!
//! What was done for a group or a teammate comes from the transcripts. What was
//! said in the member's chats outside a group comes from their saved history,
//! without the turns that were for a group.
//!
//! From inside a group the turn says first in which other place it looked, and
//! the member gets its answer only once that is saved.

use std::ops::ControlFlow;
use std::sync::Arc;

use super::in_chat::work_for;
use super::{hire, now, RoomsEngine, WorkFor};
use crate::acp::host_mcp::chat_reader::{talks, ReadChatError, Talk};
use crate::automation::initiative::is_begun_alone;
use crate::crew::place::Place;
use crate::crew::rooms::model::{is_engine_turn, turn_of_chat_turn, RoomError, TurnState};
use crate::crew::rooms::store::{AskedBy, By, Look, Piece, PieceId};
use crate::crew::rooms::text::{list_text, piece_text, Listed};
use crate::crew::seats::Stand;
use crate::crew::secrets::contains_secret;
use crate::crew::{CrewMember, CrewState};

/// The most one list is made from. More would not fit in it.
const MAX_PIECES: usize = 32;
/// Earlier chats with the user that one look reads: each can be long.
const MAX_EARLIER: usize = 20;
/// Words one look goes by.
const MAX_WORDS: usize = 12;

/// What a member looks for.
#[derive(Debug, Clone, Default)]
pub struct LookBack {
    /// A group by its id or name, or `here`, `user`, `teammates` or `ideas`.
    pub place: Option<String>,
    pub query: Option<String>,
    /// One piece, by the id a list or a digest gave it.
    pub turn: Option<String>,
    /// Only what is older than this (epoch ms).
    pub before: Option<i64>,
}

#[derive(Debug)]
pub enum LookBackError {
    NotAMemberChat,
    /// The host cannot say in the group that the member looked elsewhere.
    NoTurn,
    /// No place has that name, or one the member is not told of here.
    NoPlace,
    /// Nothing has that id, or something the member is not told of here.
    NoPiece,
    HoldsSecret,
    Stopped,
    Room(RoomError),
}

impl LookBackError {
    /// The error code of the tool.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotAMemberChat => "not_a_member_chat",
            Self::NoTurn => "no_turn",
            Self::NoPlace => "no_such_place",
            Self::NoPiece => "not_found",
            Self::HoldsSecret => "may_hold_secret",
            Self::Stopped => "internal",
            Self::Room(error) => error.code(),
        }
    }
}

impl std::fmt::Display for LookBackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotAMemberChat => {
                "only a Troupe Crew member can look back, from a chat it works in"
            }
            Self::NoTurn => {
                "this turn is over or not known, so nothing was looked up; answer with what you have"
            }
            Self::NoPlace => {
                "no place of yours has that name; leave `where` out to look everywhere"
            }
            Self::NoPiece => "nothing of yours has that turn; look for it without `turn`",
            Self::HoldsSecret => {
                "that one may hold a password or a key, so Troupe does not repeat it; tell the \
                 user where it is instead"
            }
            Self::Stopped => "the look back stopped",
            Self::Room(error) => return write!(f, "{error}"),
        })
    }
}

impl std::error::Error for LookBackError {}

impl From<RoomError> for LookBackError {
    fn from(error: RoomError) -> Self {
        Self::Room(error)
    }
}

impl From<rusqlite::Error> for LookBackError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Room(error.into())
    }
}

/// The member that looks, and from where.
struct Looker {
    chat: String,
    place: Place,
    member: CrewMember,
    crew: CrewState,
}

/// Where the member wants to look.
enum Wanted {
    Anywhere,
    In(Vec<Place>),
}

impl Wanted {
    fn has(&self, place: &Place) -> bool {
        match self {
            Self::Anywhere => true,
            Self::In(places) => places.contains(place),
        }
    }

    /// Whether anything of the group, or of no group, can be in it.
    fn may_have(&self, group: Option<&str>) -> bool {
        match self {
            Self::Anywhere => true,
            Self::In(places) => places.iter().any(|place| place.group() == group),
        }
    }

    fn named(self) -> Vec<Place> {
        match self {
            Self::Anywhere => Vec::new(),
            Self::In(places) => places,
        }
    }
}

impl Looker {
    fn look(&self) -> Look<'_> {
        Look {
            member: &self.member.id,
            hire: hire(&self.member),
            chat: &self.chat,
            group: self.place.group(),
        }
    }

    /// The chats outside a group that the member works in now.
    fn open_chats(&self) -> Vec<ItsChat> {
        let chats = self.crew.chats_of(&self.member).into_iter();
        let open = chats.filter(|chat| !chat.ended && chat.place.group().is_none());
        open.map(|chat| ItsChat {
            id: chat.chat_id,
            place: chat.place,
            earlier: None,
        })
        .collect()
    }

    /// Whether the member hears here of the group, or of work outside one.
    fn may_tell(&self, group: Option<&str>) -> bool {
        group.is_none_or(|id| {
            let group = self.crew.group(id);
            group.is_some_and(|group| self.place.group() == Some(id) || !group.keeps_to_itself)
        })
    }

    /// The places called `name`: groups the member is in or `worked_in` that it
    /// hears of here, else `here`, `user`, `teammates` or `ideas`.
    fn wanted(&self, name: Option<&str>, worked_in: &[String]) -> Result<Wanted, LookBackError> {
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Ok(Wanted::Anywhere);
        };
        let lower = name.to_lowercase();
        let groups = self.crew.groups.iter().filter(|group| {
            let is_named = group.id == name || group.name.trim().to_lowercase() == lower;
            let is_its = group.members.contains(&self.member.id) || worked_in.contains(&group.id);
            is_named && is_its && self.may_tell(Some(&group.id))
        });
        let groups: Vec<Place> = groups
            .map(|group| Place::Group {
                id: group.id.clone(),
            })
            .collect();
        if !groups.is_empty() {
            return Ok(Wanted::In(groups));
        }
        Ok(Wanted::In(vec![match lower.as_str() {
            "here" => self.place.clone(),
            "user" => Place::Personal,
            "teammates" => Place::Teammates,
            "ideas" => Place::Initiative,
            _ => return Err(LookBackError::NoPlace),
        }]))
    }
}

/// What one source has of what is looked for, the newest first.
struct Found<'a> {
    wanted: &'a Wanted,
    words: &'a [String],
    pieces: Vec<Piece>,
    /// When what may hold a secret was said. It counts whatever the words are,
    /// so nobody finds out by them what is in it.
    kept_back: Vec<i64>,
    /// When an answer was given that nobody can say what it was for. It counts
    /// whatever the words are too.
    unknown: Vec<i64>,
}

/// Why something said in a chat of the member is no piece.
enum NotTold {
    /// The transcripts have it, it is a group's, or it is what looks.
    NotHere,
    /// The host cannot tell what the answer was for, so it may be a group's.
    Unknown,
}

impl<'a> Found<'a> {
    fn new(wanted: &'a Wanted, words: &'a [String]) -> Self {
        Self {
            wanted,
            words,
            pieces: Vec::new(),
            kept_back: Vec::new(),
            unknown: Vec::new(),
        }
    }

    /// Breaks off once a list would be full.
    fn add(&mut self, piece: Piece) -> ControlFlow<()> {
        if !self.wanted.has(&piece.place) {
            return ControlFlow::Continue(());
        }
        if piece.words().any(contains_secret) {
            self.kept_back.push(piece.at);
            return ControlFlow::Continue(());
        }
        let has = |word: &String| piece.words().any(|said| said.to_lowercase().contains(word));
        if self.words.iter().all(has) {
            self.pieces.push(piece);
        }
        if self.pieces.len() == MAX_PIECES {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }
}

/// One of the member's chats outside a group.
#[derive(Clone)]
struct ItsChat {
    id: String,
    place: Place,
    /// Which of its earlier chats with the user it is, 1 for the first. `None`
    /// for one that goes on.
    earlier: Option<u64>,
}

impl ItsChat {
    fn piece_id(&self, seq: u64) -> Option<PieceId> {
        match self.earlier {
            Some(chat) => Some(PieceId::Earlier(chat, seq)),
            None => PieceId::talk(&self.place, seq),
        }
    }
}

/// The saved talks of the member's chats outside a group.
#[derive(Default)]
struct Saved {
    talks: Vec<(ItsChat, Talk)>,
    is_partial: bool,
    /// Chats from before this time were not read (epoch ms).
    since: Option<i64>,
}

impl RoomsEngine {
    /// What the member of `chat` finds, as its agent reads it.
    pub async fn look_back(
        self: Arc<Self>,
        chat: &str,
        ask: LookBack,
    ) -> Result<String, LookBackError> {
        if !self.is_open() {
            return Err(RoomError::Unavailable.into());
        }
        let looker = self.looker(chat)?;
        self.reads_the_group(chat)?;
        let id = ask
            .turn
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let id = id
            .map(|id| PieceId::parse(id).ok_or(LookBackError::NoPiece))
            .transpose()?;
        let Some(id) = id else {
            let engine = Arc::clone(&self);
            let named = ask.place.clone();
            let (looker, wanted) = beside(move || {
                let look = looker.look();
                let worked_in = engine.store.worked_in(look.member, look.hire)?;
                let wanted = looker.wanted(named.as_deref(), &worked_in)?;
                Ok((looker, wanted))
            })
            .await?;
            let (chats, since) = self.chats_with(&looker, &wanted, ask.before);
            let saved = self.saved_talks(chats, since).await;
            return beside(move || self.list(&looker, wanted, saved, &ask)).await;
        };
        let chats = self.chat_of_piece(&looker, id);
        let saved = self.saved_talks(chats, None).await;
        beside(move || self.one(&looker, id, saved, &ask)).await
    }

    fn looker(&self, chat: &str) -> Result<Looker, LookBackError> {
        let open_place = |chat: &str| {
            let seat = self.crew.seat(chat)?;
            (seat.stand == Stand::Open).then_some(seat.place)
        };
        let member = self.crew.member_working_in(chat);
        let (Some(member), Some(place)) = (member, open_place(chat)) else {
            return Err(LookBackError::NotAMemberChat);
        };
        Ok(Looker {
            chat: chat.to_string(),
            place,
            member,
            crew: self.crew.state(),
        })
    }

    /// The chats outside a group that a list of what is `wanted` may come from.
    /// Each can be long, so no other one is read. And since when the list has all
    /// there is, when older ones are left for the next look.
    fn chats_with(
        &self,
        looker: &Looker,
        wanted: &Wanted,
        before: Option<i64>,
    ) -> (Vec<ItsChat>, Option<i64>) {
        let mut chats = looker.open_chats();
        chats.retain(|chat| wanted.has(&chat.place));
        if !wanted.has(&Place::Personal) {
            return (chats, None);
        }
        let earlier = self.earlier_chats(looker);
        let ended = |at: usize| earlier.get(at).and_then(|(_, ended)| *ended);
        // A chat began when the one before it ended.
        let is_newer = |at: &usize| ended(at + 1) >= Some(before.unwrap_or(i64::MAX));
        let from = (0..earlier.len()).take_while(is_newer).count();
        let to = earlier.len().min(from + MAX_EARLIER);
        chats.extend(earlier[from..to].iter().map(|(chat, _)| chat.clone()));
        (chats, ended(to).map(|ended| ended.saturating_add(1)))
    }

    /// The chats outside a group that the piece `id` may come from.
    fn chat_of_piece(&self, looker: &Looker, id: PieceId) -> Vec<ItsChat> {
        match id {
            PieceId::Entry(_) => Vec::new(),
            PieceId::Talk(..) => looker.open_chats(),
            PieceId::Earlier(number, _) => {
                let mut chats = self.earlier_chats(looker).into_iter().map(|(chat, _)| chat);
                let it = chats.find(|chat| chat.earlier == Some(number));
                it.into_iter().collect()
            }
        }
    }

    /// The chats the member had with the user before the one of now, the newest
    /// first, and when each ended: one for each topic, and one for each AI.
    fn earlier_chats(&self, looker: &Looker) -> Vec<(ItsChat, Option<i64>)> {
        let now = looker.member.chat_id.as_deref();
        let rows = now.map(|chat| self.crew.rows_before(chat));
        let rows = rows.unwrap_or_default();
        let numbers = (1..=rows.len()).rev();
        let numbered = numbers.zip(rows);
        numbered
            .map(|(number, row)| {
                let ended = row
                    .ended_at
                    .map(|ended| i64::try_from(ended).unwrap_or(i64::MAX));
                let chat = ItsChat {
                    id: row.chat_id,
                    place: Place::Personal,
                    earlier: Some(u64::try_from(number).unwrap_or(u64::MAX)),
                };
                (chat, ended)
            })
            .collect()
    }

    async fn saved_talks(&self, chats: Vec<ItsChat>, since: Option<i64>) -> Saved {
        let mut saved = Saved {
            since,
            ..Saved::default()
        };
        let Some(persistence) = self.acp.persistence() else {
            return saved;
        };
        for chat in chats {
            match talks(&persistence, &chat.id).await {
                Ok(talks) => saved
                    .talks
                    .extend(talks.into_iter().map(|talk| (chat.clone(), talk))),
                Err(ReadChatError::NotFound) => {}
                Err(ReadChatError::Failed(error)) => {
                    log::warn!("[crew-rooms] a chat could not be looked through: {error}");
                    saved.is_partial = true;
                }
            }
        }
        saved
    }

    fn piece_of(&self, looker: &Looker, its: &ItsChat, talk: Talk) -> Result<Piece, NotTold> {
        let chat = its.id.as_str();
        let at = said_at(&talk);
        let turn = talk.turn.as_deref();
        let is_running = turn.is_some() && self.sink.running_turn(chat).as_deref() == turn;
        let is_sent = matches!(talk.origin.as_deref(), Some("group" | "handoff"));
        let has_entry = is_sent || turn.is_some_and(|turn| self.has_entry(chat, turn));
        if has_entry || (is_running && chat == looker.chat) {
            return Err(NotTold::NotHere);
        }
        let for_whom = turn.map_or(WorkFor::NoGroup, |turn| {
            work_for(Some(self), Some(self.crew.as_ref()), turn)
        });
        let asked = match for_whom {
            WorkFor::Unknown if talk.said.is_some() => return Err(NotTold::Unknown),
            WorkFor::Group(_) | WorkFor::Phone(Some(_)) | WorkFor::Unknown => {
                return Err(NotTold::NotHere)
            }
            WorkFor::Alone => AskedBy::Nobody,
            // The host went on with it, so what was asked is the host's.
            WorkFor::Teammates(_) => AskedBy::Unknown(Some(talk.asked)),
            WorkFor::NoGroup | WorkFor::Phone(None) if talk.origin.is_some() => {
                AskedBy::Unknown(Some(talk.asked))
            }
            // The user pressed a button, and the words on it are the member's.
            WorkFor::NoGroup | WorkFor::Phone(None) if talk.is_by_ai => {
                AskedBy::Unknown(Some(talk.asked))
            }
            WorkFor::NoGroup | WorkFor::Phone(None) => AskedBy::User(talk.asked),
        };
        Ok(Piece {
            id: its.piece_id(talk.seq).ok_or(NotTold::NotHere)?,
            at,
            place: its.place.clone(),
            by: By::Itself,
            state: if is_running {
                TurnState::Running
            } else {
                TurnState::Done
            },
            reason: None,
            asked,
            files: Vec::new(),
            ask: None,
            text: talk.said,
        })
    }

    /// Whether the transcripts have the turn `turn` of `chat`: one of the
    /// queue's, or an idea the member began by itself, unless its row was not
    /// saved.
    fn has_entry(&self, chat: &str, turn: &str) -> bool {
        is_engine_turn(turn)
            || (is_begun_alone(turn) && matches!(self.store.own_turn(chat, turn), Ok(Some(_))))
    }

    fn list(
        &self,
        looker: &Looker,
        wanted: Wanted,
        saved: Saved,
        ask: &LookBack,
    ) -> Result<String, LookBackError> {
        let look = looker.look();
        let words = words(ask.query.as_deref());
        let before = ask.before.unwrap_or(i64::MAX);

        let mut entries = Found::new(&wanted, &words);
        let may_tell = |group: Option<&str>| wanted.may_have(group) && looker.may_tell(group);
        let mut reached = self
            .store
            .look_back(look, before, may_tell, |piece| entries.add(piece))?;
        let mut said = Found::new(&wanted, &words);
        reached = reached.max(saved.since);
        let mut talks = saved.talks;
        talks.sort_by_key(|(_, talk)| std::cmp::Reverse(talk.at));
        for (chat, talk) in talks {
            let at = said_at(&talk);
            if at >= before {
                continue;
            }
            match self.piece_of(looker, &chat, talk) {
                Ok(piece) => {
                    if said.add(piece).is_break() {
                        reached = reached.max(Some(at));
                        break;
                    }
                }
                Err(NotTold::Unknown) => said.unknown.push(at),
                Err(NotTold::NotHere) => {}
            }
        }
        // Both have all there is down to here.
        let since = reached.unwrap_or(i64::MIN);
        let mut pieces = entries.pieces;
        pieces.extend(said.pieces);
        pieces.retain(|piece| piece.at >= since);
        pieces.sort_by_key(|piece| std::cmp::Reverse(piece.at));
        let kept_back = entries.kept_back.iter().chain(&said.kept_back);

        let found = Listed {
            pieces: &pieces,
            kept_back: kept_back.filter(|at| **at >= since).count(),
            unknown: said.unknown.iter().filter(|at| **at >= since).count(),
            reached,
            is_partial: saved.is_partial,
            words: &words,
        };
        let (text, shown) = list_text(&looker.crew, &looker.place, &found, now());
        let mut looked = wanted.named();
        looked.extend(pieces.iter().take(shown).map(|piece| piece.place.clone()));
        self.say_where(looker, looked)?;
        log::info!("[crew-rooms] {} looked back: {shown} found", look.member);
        Ok(text)
    }

    fn one(
        &self,
        looker: &Looker,
        id: PieceId,
        saved: Saved,
        ask: &LookBack,
    ) -> Result<String, LookBackError> {
        let piece = match id {
            PieceId::Entry(seq) => {
                let may_tell = |group: Option<&str>| looker.may_tell(group);
                self.store.piece(looker.look(), seq, may_tell)?
            }
            PieceId::Talk(..) | PieceId::Earlier(..) => {
                saved.talks.into_iter().find_map(|(chat, talk)| {
                    let is_it = chat.piece_id(talk.seq) == Some(id);
                    is_it.then(|| self.piece_of(looker, &chat, talk).ok())?
                })
            }
        };
        let piece = piece.ok_or(LookBackError::NoPiece)?;
        if piece.words().any(contains_secret) {
            return Err(LookBackError::HoldsSecret);
        }
        self.say_where(looker, vec![piece.place.clone()])?;
        log::info!("[crew-rooms] {} read {id} again", looker.member.id);
        let words = words(ask.query.as_deref());
        let mut text = piece_text(&looker.crew, &looker.place, &piece, &words, now());
        if let (PieceId::Entry(seq), Some(group)) = (id, looker.place.group()) {
            let files = self.files_of_piece(&looker.member.id, &looker.chat, group, seq)?;
            if !files.is_empty() {
                text.push_str(&format!("\n{files}"));
            }
        }
        Ok(text)
    }

    /// Has the turn of a group say that its member looked in `places`. Fails
    /// when that cannot be said.
    fn say_where(&self, looker: &Looker, mut places: Vec<Place>) -> Result<(), LookBackError> {
        places.retain(|place| *place != looker.place);
        if looker.place.group().is_none() || places.is_empty() {
            return Ok(());
        }
        let turn = self.late_entry(&looker.chat).or_else(|| {
            let root = self.sink.running(&looker.chat)?.root?;
            let turn = turn_of_chat_turn(&root).filter(|_| is_engine_turn(&root))?;
            Some(turn.to_string())
        });
        let turn = turn.ok_or(LookBackError::NoTurn)?;
        if let Some(turn) = self.store.looked(&turn, &places)? {
            self.send_changes(&[turn]);
        }
        Ok(())
    }
}

/// Does `work` where it may wait for the disk, as SQLite can.
async fn beside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, LookBackError> + Send + 'static,
) -> Result<T, LookBackError> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|error| {
        log::error!("[crew-rooms] a look back stopped: {error}");
        LookBackError::Stopped
    })?
}

fn said_at(talk: &Talk) -> i64 {
    i64::try_from(talk.at).unwrap_or(i64::MAX)
}

/// The words to look for, in lower case.
fn words(query: Option<&str>) -> Vec<String> {
    let words = query.unwrap_or_default().split_whitespace();
    words.take(MAX_WORDS).map(str::to_lowercase).collect()
}
