//! What is done with a file that a teammate made: Open, Save a copy, the menu of its row, and the list
//! of what a folder has. A file is asked for by its id and never by its path. A path only goes to
//! this computer's own apps, and to Code's viewers for somebody who is in Code.

use std::collections::{BTreeMap, BTreeSet};

use client::http::HttpError;
use model::crew_made::{self as made, More, Press, Row};
use model::crew_sources::Source;
use model::editor::media::mime_for_path;
use rune::{El, Tx, col, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewMadeFile, CrewMadeItems, CrewMadeState as Is};
use ui::overlay::{Dialog, Menu, MenuItem, MobileSheet, Placement};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::crew::about::{ask_about, folder_actions_offered, folder_label, member_chat_id, open_path_in_code};
use super::view::{self, HIGH, Under, WIDEST};
use crate::crew::talk::Look;
use crate::crew::viewer::Handed;
use crate::State;
use crate::composer::Host;
use crate::explorer_host;
use crate::host::Fetch;

const MENU: &str = "crew-made-menu";
const LIST: &str = "crew-made-list";
/// The space between two rows.
const GAP: f32 = 6.0;
/// How many rows the list keeps room for while it is read.
const ROOM: u32 = 8;
const NOT_SAVED: &str = "The file was not saved";

/// A row that somebody pressed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Held {
    pub file: CrewMadeFile,
    /// Its number in the folder or the list it was opened from.
    pub item: Option<u32>,
    /// The group on whose page it was pressed.
    pub group: Option<String>,
}

impl Held {
    fn key(&self) -> String {
        made::source(&self.file, self.item).key()
    }
}

/// A copy whose bytes are here. The question where to keep it needs a frame.
struct Kept {
    name: String,
    bytes: Vec<u8>,
}

enum Files {
    Coming,
    Here(CrewMadeItems),
    Failed(&'static str),
}

struct Listed {
    held: Held,
    files: Files,
    /// They are asked for. What is here stays on screen until they come.
    reads: bool,
}

impl Listed {
    fn new(held: Held, files: Files) -> Self {
        Self { held, files, reads: false }
    }
}

#[derive(Default)]
pub(crate) struct Handing {
    /// The row whose menu is open, and the button it hangs on.
    menu: Option<(Held, String)>,
    /// The files that are fetched to keep a copy of them: their names by what they are asked for by.
    saving: BTreeMap<String, String>,
    copies: Vec<Kept>,
    /// The old link took the bytes with it.
    lost: bool,
    /// What the host is asked for again.
    looks: BTreeSet<String>,
    list: Option<Listed>,
}

impl Handing {
    pub fn relink(&mut self) {
        self.lost |= !std::mem::take(&mut self.saving).is_empty();
        self.looks.clear();
        if let Some(list) = &mut self.list {
            list.reads = false;
            if matches!(list.files, Files::Coming) {
                list.files = Files::Failed(why("NETWORK_ERROR"));
            }
        }
    }

    pub fn is_busy(&self, held: &Held) -> bool {
        let is_read = || self.list.as_ref().is_some_and(|list| list.reads && list.held.file.id == held.file.id);
        let is_looked_for = match held.item {
            Some(_) => held.file.state == Is::Away && is_read(),
            None => self.looks.contains(&made::look_key(&held.file)),
        };
        is_looked_for || self.saving.contains_key(&held.key())
    }
}

/// What is said when the computer did not hand a file over.
fn why(code: &str) -> &'static str {
    match code {
        "CREW_FILE_CHANGED" => "It is another file by now.",
        "CREW_FILE_AWAY" => "Your computer can't reach it right now.",
        "NOT_FOUND" => "It is not there any more.",
        "FILE_TOO_LARGE" => "It is too big to bring here.",
        "NETWORK_ERROR" | "NO_SERVER" => "There is no connection right now.",
        _ => "It can't be read right now.",
    }
}

fn code(error: &HttpError) -> &str {
    match error {
        HttpError::Refused { code, .. } => code,
        HttpError::Network(_) => "NETWORK_ERROR",
        HttpError::InProgress => "",
    }
}

impl State {
    /// The name its maker has, or had.
    pub(super) fn maker_name(&self, file: &CrewMadeFile) -> String {
        let here = self.crew.members.iter().find(|member| member.id == file.member_id);
        let past = || self.crew.past_member(file.from.chat_id.as_deref()?);
        here.or_else(past).map_or_else(|| "a teammate".to_owned(), |member| member.name.clone())
    }

    /// Whether its maker can be asked about it from where it stands.
    pub(super) fn can_ask_about(&self, held: &Held) -> bool {
        let Some(member) = self.crew.members.iter().find(|member| member.id == held.file.member_id) else { return false };
        if let Some(group) = &held.group {
            let there = self.group_named(group).is_some_and(|group| !group.archived && group.members.contains(&member.id));
            return there && self.groups_locked().is_none();
        }
        !self.crew.read_only && member_chat_id(self, member).is_some_and(|chat| !self.composer_locked(&Host::Chat(chat)))
    }

    pub(super) fn press_made(&mut self, held: &Held, press: Press) {
        // Ids and kinds only: a name says what somebody works on.
        log::info!("[crew.made] {press:?} for {} ({:?})", held.file.id, held.file.kind);
        let path = held.file.path.clone();
        match press {
            Press::Open => self.show_made(held),
            Press::OwnApp => path.iter().for_each(|path| explorer_host::open_external(self, path)),
            Press::Show => path.iter().for_each(|path| explorer_host::reveal(self, path)),
            Press::List => self.list_made(held),
            Press::Copy => self.keep_copy(held.key(), &held.file.name),
            // No frame of the scope tells how a file of a folder fares.
            Press::Again if held.item.is_some() => self.read_made_list(),
            Press::Again => {
                let key = made::look_key(&held.file);
                if let Some(host) = &mut self.session.host
                    && self.crew_ui.made.handing.looks.insert(key.clone())
                {
                    host.fetch_bytes(key);
                }
            }
        }
    }

    /// In Crew over the talk, in Code in a tab as every file there.
    fn show_made(&mut self, held: &Held) {
        match &held.file.path {
            Some(path) if !self.in_crew() => {
                // The tab is on the page under the list.
                self.close(LIST);
                open_path_in_code(self, path);
            }
            _ => self.view_file(self.handed(&held.file, held.item)),
        }
    }

    /// What the viewer over the talk is told of it.
    fn handed(&self, file: &CrewMadeFile, item: Option<u32>) -> Handed {
        Handed {
            by: Some(self.maker_name(file)),
            // When somebody changed it later is not known.
            at: (file.state == Is::Here).then_some(file.from.at as f64),
            kind: Some(made::shown_as(file)),
            path: file.path.clone(),
            size: Some(file.size),
            ..Handed::of(&made::source(file, item), &file.name)
        }
    }

    /// Tells the viewer that a file which was `was` is gone or another one by now.
    pub(super) fn made_became_other(&mut self, was: &CrewMadeFile) {
        let now = self.crew_ui.made.list.get(&was.id).filter(|file| file.state != Is::Gone);
        let now = now.map(|file| self.handed(file, None));
        self.viewed_file_changed(&made::source(was, None), now);
    }

    /// Fetches the file `name` under `key`, a path or what a file is asked for by, to keep a copy of it
    /// on this device. It comes also when the row or the viewer is gone that asked for it.
    pub(in crate::crew) fn keep_copy(&mut self, key: String, name: &str) {
        if self.keeps_copy(&key) {
            return;
        }
        match &mut self.session.host {
            Some(host) => host.fetch_bytes(key.clone()),
            None => return self.toast_error(NOT_SAVED, why("NO_SERVER")),
        }
        self.crew_ui.made.handing.saving.insert(key, name.to_owned());
    }

    /// Whether the copy of the file under `key` is on its way.
    pub(in crate::crew) fn keeps_copy(&self, key: &str) -> bool {
        self.crew_ui.made.handing.saving.contains_key(key)
    }

    /// Hands the bytes under `key` to whoever of the rows asked for them, or for a copy. True when it
    /// was one.
    pub(crate) fn crew_made_read(&mut self, key: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        let handing = &mut self.crew_ui.made.handing;
        if made::looks_for(key).is_some() {
            // How the file fares comes as a frame of the scope.
            handing.looks.remove(key);
            return true;
        }
        if let Some(name) = handing.saving.remove(key) {
            match result {
                Ok(bytes) => handing.copies.push(Kept { name, bytes: bytes.clone() }),
                Err((code, _)) => {
                    log::warn!("[crew.made] a copy was refused ({code})");
                    self.toast_error(NOT_SAVED, why(code));
                }
            }
            return true;
        }
        self.crew_ui.made.pictures.read(key, result)
    }

    /// Asks where to keep the next copy that came.
    pub(super) fn made_handing_tick(&mut self, tx: &mut Tx) {
        let handing = &mut self.crew_ui.made.handing;
        if std::mem::take(&mut handing.lost) {
            self.toast_error(NOT_SAVED, why("NETWORK_ERROR"));
        }
        let handing = &mut self.crew_ui.made.handing;
        if !self.asks_where && !handing.copies.is_empty() {
            let Kept { name, bytes } = handing.copies.remove(0);
            let mime = mime_for_path(&name).unwrap_or("application/octet-stream").to_owned();
            crate::chat_lightbox::save_bytes(self, made::SAVE.to_owned(), name, bytes, NOT_SAVED.to_owned(), mime, tx);
        }
    }

    pub(super) fn open_made_menu(&mut self, held: Held, anchor: String) {
        self.crew_ui.made.handing.menu = Some((held, anchor));
        self.overlays.open(MENU);
    }

    /// The files of a folder or a list, each with a row of its own.
    fn list_made(&mut self, held: &Held) {
        self.crew_ui.made.handing.list = Some(Listed::new(held.clone(), Files::Coming));
        self.overlays.open(LIST);
        self.read_made_list();
    }

    fn read_made_list(&mut self) {
        let Some(list) = &mut self.crew_ui.made.handing.list else { return };
        if list.reads {
            return;
        }
        let (id, is_here) = (list.held.file.id.clone(), matches!(list.files, Files::Here(_)));
        match &mut self.session.host {
            Some(host) => {
                list.reads = true;
                if !is_here {
                    list.files = Files::Coming;
                }
                host.fetch(format!("/fs/made-file?id={}", ui::composer::encode_query(&id)), Fetch::CrewMade(id));
            }
            None if is_here => {}
            None => list.files = Files::Failed(why("NO_SERVER")),
        }
    }

    pub(crate) fn crew_made_listed(&mut self, id: &str, result: Result<Value, HttpError>) {
        let Some(list) = self.crew_ui.made.handing.list.as_mut().filter(|list| list.held.file.id == id) else { return };
        list.reads = false;
        let files = match result.map(serde_json::from_value::<CrewMadeItems>) {
            Ok(Ok(items)) => Files::Here(items),
            Ok(Err(_)) => Files::Failed(why("")),
            Err(error) => {
                log::warn!("[crew.made] the files of {id} were refused ({})", code(&error));
                Files::Failed(why(code(&error)))
            }
        };
        let others = match (&list.files, &files) {
            (Files::Here(was), Files::Here(now)) => made::other_items(&list.held.file, was, now),
            _ => Vec::new(),
        };
        // Rows that are here say more than why nobody could look again.
        if matches!(files, Files::Here(_)) || !matches!(list.files, Files::Here(_)) {
            list.files = files;
        }
        for (item, was, now) in others {
            let now = now.map(|file| self.handed(&file, Some(item)));
            self.viewed_file_changed(&made::source(&was, Some(item)), now);
        }
    }

    /// The computer refused to hand out what `key` asks for. No frame of the scope tells how a file of a
    /// folder fares, so its list is read again, which tells the viewer too.
    pub(in crate::crew) fn made_refused(&mut self, key: &str, code: &str) {
        let is_other = matches!(code, "CREW_FILE_CHANGED" | "CREW_FILE_AWAY" | "NOT_FOUND");
        let Some(Source::Made { id, item: Some(_), .. }) = Source::of_key(key).filter(|_| is_other) else { return };
        if self.crew_ui.made.handing.list.as_ref().is_some_and(|list| list.held.file.id == id) {
            self.read_made_list();
        }
    }

    /// The files of a list, for a scene.
    pub(crate) fn show_made_list(&mut self, id: &str, items: &Value) {
        let Some(file) = self.crew_ui.made.list.get(id).cloned() else { return };
        let items = serde_json::from_value(items.clone()).expect("scene files");
        self.crew_ui.made.handing.list = Some(Listed::new(Held { file, item: None, group: None }, Files::Here(items)));
        self.overlays.open(LIST);
    }

    fn ask_about_made(&mut self, held: &Held, tx: &mut Tx) {
        match &held.group {
            Some(group) => self.ask_in_group(group, held, tx),
            None => ask_about(self, tx, &held.file.member_id, &held.file.name),
        }
    }

    /// The group's box, with the teammate and the file in it. What a group keeps to itself stays there.
    fn ask_in_group(&mut self, group: &str, held: &Held, tx: &mut Tx) {
        let maker = self.maker_name(&held.file);
        let words = format!(" about \u{201c}{}\u{201d}: ", held.file.name);
        let draft = self.group_draft(group);
        // Asked twice, it is still one question.
        if !draft.text.contains(&words) {
            let gap = if draft.text.trim().is_empty() { "" } else { "\n\n" };
            let end = draft.text.len();
            draft.set_caret(end);
            draft.insert(&format!("{gap}@"));
            let at = end + gap.len();
            draft.replace_with_pill(at..at + 1, held.file.member_id.clone(), &maker);
            draft.insert(&words);
            self.group_draft_changed(group);
        }
        tx.focus_when_shown(self.group_field(group), false);
    }
}

/// What the rows open over the page: the list, and the menu, which may hang on a row of that.
pub(in crate::crew) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    list(s, t, phone, layer);
    let Some((held, anchor)) = s.crew_ui.made.handing.menu.as_ref().filter(|_| s.overlays.is_open(MENU)) else { return };
    let mut menu = Menu::new(MENU)
        .name(made::title(&held.file))
        .touch(phone.is_some())
        .open(true)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.close(MENU));
    for what in made::more(&held.file, folder_actions_offered(s), s.can_ask_about(held)) {
        let item = match what {
            More::Copy => MenuItem::new(made::SAVE).icon(&i::DOWNLOAD),
            More::Ask => MenuItem::new(format!("Ask {} about it", s.maker_name(&held.file))).icon(&i::CHAT),
            More::Show => MenuItem::new(folder_label()).icon(&i::FOLDER_OPEN),
        };
        let held = held.clone();
        menu = menu.item(item.on_select_tx(move |s: &mut State, tx: &mut Tx| {
            s.close(MENU);
            match what {
                More::Copy => s.press_made(&held, Press::Copy),
                More::Show => s.press_made(&held, Press::Show),
                More::Ask => {
                    s.close(LIST);
                    s.ask_about_made(&held, tx);
                }
            }
        }));
    }
    menu.overlay(t, layer, anchor);
}

fn list(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(Listed { held, files, .. }) = s.crew_ui.made.handing.list.as_ref().filter(|_| s.overlays.is_open(LIST)) else { return };
    let look = Look { t, phone: phone.is_some() };
    let quiet = |words: String| text(words).role("status").font(look.small(400.0)).color(t.colors.muted_foreground).wrap_anywhere().min_w(0.0).shrink();
    // As high as what comes, so that it does not grow under the pointer.
    let rows = held.file.count.unwrap_or(1).clamp(1, ROOM) as f32;
    let body = col().key("crew-made-files").w_full().min_h(rows * (HIGH + GAP) - GAP).gap(GAP);
    let body = match files {
        Files::Coming => body.child(ui::Spinner::new().size(16.0).label("Looking what is there").build(t.colors.muted_foreground, false)),
        Files::Failed(why) => {
            let again = Button::new(made::TRY_AGAIN)
                .variant(ButtonVariant::Secondary)
                .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
                .build(t)
                .key("crew-made-list-again")
                .on_press(|s: &mut State| s.read_made_list());
            body.child(row().w_full().gap(8.0).items_center().flex_wrap().child(quiet((*why).to_owned())).child(again))
        }
        Files::Here(items) => {
            let under = Under { s, look, member: Some(held.file.member_id.as_str()), group: held.group.as_deref(), talk: None };
            let cards = items.items.iter().map(|item| {
                let file = made::of_item(&held.file, item);
                view::card(&under, &Row { edited: false, file }, Some(item.item))
            });
            let left = items.count.saturating_sub(items.items.len() as u32);
            let more = (left > 0).then(|| quiet(format!("And {left} more.")));
            body.role("list").label("Files").children(cards.collect::<Vec<_>>()).children(more)
        }
    };
    let title = made::title(&held.file);
    let close = |s: &mut State| s.close(LIST);
    match phone {
        Some(window) => {
            let body = col().w_full().px(16.0).pb(16.0).child(body);
            MobileSheet::new(LIST, title).open(true).child(body).on_close(close).build(t, window, layer);
        }
        None => Dialog::new(LIST, title).width(WIDEST + 50.0).child(body).open(true).on_close(close).build(t, layer),
    }
}
