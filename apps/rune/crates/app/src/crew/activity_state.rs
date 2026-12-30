//! What Activity keeps while it is open, and the way from one of its rows to the place in a chat
//! or a group that the row is about.

use std::collections::BTreeSet;

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_posts::{by_host, turn_id};
use model::crew_rooms::Room;
use rune::TextEdit;

use super::code_tabs::Shown;
use super::member_view::shown_chat;
use crate::State;

/// How many older pages a jump reads before it gives up.
const PAGES: u32 = 20;

#[derive(Default)]
pub(crate) struct Ui {
    pub search: TextEdit,
    /// The lines of equal rows that show each one, by [`model::crew_activity::Line::id`].
    pub open: BTreeSet<String>,
    /// The page was left for the place a row is about, so the way back finds it as it was.
    row_opened: bool,
    jump: Option<Jump>,
}

/// What a run's turn is called: in a teammate's chat it is the turn's own id, and in a group
/// [`answer_of`] finds the turn by it.
pub(super) fn turn_of_run(run: &str) -> String {
    format!("{RUN}{run}")
}

const RUN: &str = "routine-";

/// Why a turn failed whose teammate goes on with it after the host stopped waiting.
const STILL_WORKING: &str = "still_working";

/// The turn that answers the message a run posted in a group: the first one, or what follows it when
/// that took too long. The host tells the end of a run by the same turn.
pub(super) fn answer_of<'a>(room: &'a Room, run: &str) -> Option<&'a str> {
    let posted = room.messages().into_iter().find(|m| m.routine.as_ref().is_some_and(|by| by.run_id == run))?;
    let first = room.turns().filter(|turn| turn.request_id == posted.id).min_by_key(|turn| turn.seq)?;
    let goes_on = room.turns().filter(|turn| turn.follows.as_deref() == Some(first.id.as_str()));
    let end = goes_on.min_by_key(|turn| turn.seq).filter(|_| first.reason.as_deref() == Some(STILL_WORKING));
    Some(end.unwrap_or(first).id.as_str())
}

/// The turn a page is opened for.
struct Jump {
    page: CrewPage,
    turn: String,
    pages: u32,
    /// It is in the transcript, which has drawn it by now.
    found: bool,
}

/// Where a jump stands.
enum Place {
    /// The scroller and the row in it.
    Row(String, String),
    /// Its messages are on their way.
    Wait,
    Gone,
}

impl State {
    /// The page that was just opened shows `turn`, once it has read that far back. Without one it
    /// opens at its end, and so does a teammate's chat in Code: its rows are Code's own.
    pub(super) fn jump_to_turn(&mut self, turn: Option<String>) {
        let jump = turn.zip(self.page_in_front());
        self.crew_ui.feeds.activity.jump = jump.map(|(turn, page)| Jump { page, turn, pages: 0, found: false });
    }

    /// Crew's page in front of the user, and the group in front in Code.
    fn page_in_front(&self) -> Option<CrewPage> {
        if self.crew.mode != WorkspaceMode::Code {
            return Some(self.crew.crew_page.clone());
        }
        match self.code_crew_in_front()? {
            Shown::Group(id) => Some(CrewPage::Group { id: id.to_owned() }),
            Shown::Page(_) => None,
        }
    }

    /// A group's page in either workspace shows `turn`, once its conversation is drawn again.
    pub(super) fn jump_to_group_turn(&mut self, group: &str, turn: String) {
        let page = CrewPage::Group { id: group.to_owned() };
        self.crew_ui.feeds.activity.jump = Some(Jump { page, turn, pages: 0, found: false });
    }

    /// The answer to what a routine's run posted in a group, in either workspace.
    pub(super) fn open_group_at_run(&mut self, group: &str, run: &str) {
        self.open_group_here(group);
        self.jump_to_group_turn(group, turn_of_run(run));
    }

    /// Everything of the week again: no filter, no teammate and no search.
    pub(super) fn show_all_activity(&mut self) {
        let feeds = &mut self.crew_ui.feeds;
        feeds.filter = model::crew_activity::Filter::All;
        feeds.member = None;
        feeds.activity.search.clear();
    }

    /// A row leads somewhere else: the search that found it is still there on the way back.
    pub(super) fn leave_activity_by_row(&mut self) {
        self.crew_ui.feeds.activity.row_opened = true;
    }

    /// `poll`'s step for Activity: a search ends with the page, unless a row was opened from it,
    /// and a jump goes on.
    pub(crate) fn crew_activity_poll(&mut self, tx: &mut rune::Tx) -> bool {
        let shown = match self.crew.mode {
            WorkspaceMode::Code => self.code_activity_on(),
            WorkspaceMode::Crew => self.crew.crew_page == CrewPage::Activity,
        };
        let ui = &mut self.crew_ui.feeds.activity;
        if shown {
            ui.row_opened = false;
        } else if !ui.row_opened && !(ui.search.text.is_empty() && ui.open.is_empty()) {
            ui.search.clear();
            ui.open.clear();
        }
        let Some(jump) = self.crew_ui.feeds.activity.jump.take() else { return false };
        // In Code a group can be on screen beside what is in front.
        let here = |id: &String| self.groups_on_screen().contains(id);
        if self.page_in_front().as_ref() != Some(&jump.page) && !matches!(&jump.page, CrewPage::Group { id } if here(id)) {
            return false;
        }
        match self.jump_place(&jump) {
            Place::Row(scroll, key) if jump.found => {
                tx.scroll_center_in_instant(scroll, key);
                true
            }
            // The row is drawn first, and then it can be scrolled to.
            Place::Row(..) => {
                self.crew_ui.feeds.activity.jump = Some(Jump { found: true, ..jump });
                true
            }
            Place::Wait => {
                let asked = self.read_before(&jump.page);
                let pages = jump.pages + u32::from(asked);
                self.crew_ui.feeds.activity.jump = Some(Jump { pages, ..jump });
                asked
            }
            Place::Gone => {
                log::info!("[crew] the turn a row is about is not in its chat");
                false
            }
        }
    }

    fn jump_place(&self, jump: &Jump) -> Place {
        let more = |whole: bool| if whole || jump.pages >= PAGES { Place::Gone } else { Place::Wait };
        match &jump.page {
            CrewPage::Member { id } => {
                let Some(chat) = shown_chat(self, id) else { return Place::Wait };
                let acp = &self.session.chat.acp;
                let said = acp.messages.get(chat).map_or(&[][..], Vec::as_slice);
                let Some(at) = said.iter().position(|m| turn_id(&m.id).as_deref() == Some(jump.turn.as_str())) else {
                    return more(acp.history_complete(chat));
                };
                let first = &said[at];
                let key = if jump.turn.starts_with(RUN) && by_host(&first.id) {
                    format!("crew-routine-marker-{}", first.id)
                } else {
                    // The host's other posts have several looks. The answer to one has a single key.
                    let own = |m: &&model::acp::types::ChatMessage| !by_host(&m.id) && model::crew::simple_message(&m.role);
                    format!("crew-message-{}", said[at..].iter().find(own).unwrap_or(first).id)
                };
                Place::Row(ui::chat::scroll_key(chat), key)
            }
            CrewPage::Group { id } => {
                let Some(group) = self.crew_ui.rooms.group(id).filter(|group| group.room.loaded) else {
                    return Place::Wait;
                };
                let keys = super::group_transcript::shown_keys(self, id, i64::MIN);
                let turn = match jump.turn.strip_prefix(RUN) {
                    Some(run) => answer_of(&group.room, run).unwrap_or_default(),
                    None => jump.turn.as_str(),
                };
                let own = ["turn", "chain"].map(|kind| format!("crew-group-{kind}-{turn}"));
                match own.into_iter().find(|key| keys.contains(key)) {
                    Some(key) => Place::Row(ui::chat::scroll_key(&model::crew_rooms::scope(id)), key),
                    None => more(!group.room.has_more || group.older_failed),
                }
            }
            _ => Place::Gone,
        }
    }

    /// Asks for the page of messages before the first one, unless one is on its way.
    fn read_before(&mut self, page: &CrewPage) -> bool {
        match page {
            CrewPage::Member { id } => {
                let Some(chat) = shown_chat(self, id).map(str::to_owned) else { return false };
                let chats = &self.session.chat;
                let read = chats.loaded.contains(&chat) && chats.acp.messages.get(&chat).is_some_and(|said| !said.is_empty());
                if !read || chats.acp.loading_older(&chat) {
                    return false;
                }
                self.acp_step(model::acp::Event::LoadOlderMessages(chat, 100));
                true
            }
            CrewPage::Group { id } => {
                let loaded = self.crew_ui.rooms.group(id).is_some_and(|group| group.room.loaded);
                loaded && self.read_older_messages(id)
            }
            _ => false,
        }
    }
}
