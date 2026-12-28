//! Picking what to check in one of a member's apps: it takes a member and a source and gives a
//! source back, and knows nothing of what the check is for. The host says what can be checked and
//! what is there now: `app_source_calls` asks it. The rows on screen are in `app_source_view`.

use model::crew_app_source::{
    self as source, AppSource, AppStatus, CheckableApp, CheckableTool, Details, ITEM, MAX_LISTED, NamedTemplate, RESULT,
    SampleList, detail_error, full_path, parse_apps, parse_lists, plain, readable, short_path,
};
use model::automations::tool_arguments::{ArgumentField, ArgumentKind};
use rune::TextEdit;
use serde::Deserialize;
use serde_json::Value;
use troupe_protocol::ws::WsError;

use super::about_state::{MemoryStatus, memory_failure};
use super::app_source_words::plain_name;
use crate::State;
use crate::sync::CLOSED;

/// Shown on a host that cannot list what its members' apps offer.
pub(super) const UNSUPPORTED: &str = "Your computer has an older Troupe. Update it to use apps here.";
const DROPPED: &str = "The connection dropped before the app answered. Try again.";
/// Said on a device that may not start an app to look into it.
pub(super) const WATCHES: &str = "This device can only watch, so it can't look into apps.";

/// The surface a picker is on: where the state keeps it, how to leave for another page, and how
/// to go on with a save that waited for a look.
#[derive(Clone, Copy)]
pub(crate) struct Host {
    pub get: fn(&mut State) -> Option<&mut Picker>,
    pub leave: fn(&mut State),
    pub save: fn(&mut State),
}

/// A read of the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Checks,
    Sample,
}

/// Where in the picker something is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    App,
    Tool,
    /// The details that are asked for beside what to check.
    Details,
    Look,
    /// Something folded under More: the other details, or a path into the answer.
    More,
}

pub(crate) type Fault = (Part, String);

/// One reason of a host refusal.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Issue {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// The reasons in a refusal's details. Read as JSON, so it fits whatever shape the protocol
/// crate gives them.
pub(crate) fn issues(error: &WsError) -> Vec<Issue> {
    serde_json::to_value(&error.details).map(|details| issues_in(&details)).unwrap_or_default()
}

pub(crate) fn issues_in(details: &Value) -> Vec<Issue> {
    let all = details.get("issues").and_then(Value::as_array).into_iter().flatten();
    all.filter_map(|issue| Issue::deserialize(issue).ok()).collect()
}

/// The host's list of what a member's apps offer.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Checks {
    #[default]
    Unread,
    /// To ask for on the next tick with a link.
    Wanted,
    Asking(u64),
    Ready,
    Unsupported,
    Failed(String),
}

/// What the tool answers now.
#[derive(Debug, Default, PartialEq)]
pub(super) enum Look {
    #[default]
    Not,
    Asking(u64),
    Found(Vec<SampleList>),
}

/// One name and value given to the tool.
#[derive(Default)]
pub(super) struct Detail {
    pub name: TextEdit,
    pub value: TextEdit,
}

impl Detail {
    fn new(name: &str, value: &str) -> Detail {
        Detail { name: TextEdit::new(name), value: TextEdit::new(value) }
    }
}

/// A path into what the app answers, under More.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    List,
    Key,
    Time,
}

/// The paths into the answer, as a person reads them (`short_path`).
#[derive(Default)]
pub(super) struct Paths {
    edits: [TextEdit; 3],
    /// Written by hand rather than picked.
    by_hand: [bool; 3],
    /// Stored, or chosen by a person: a look asks for this list, not for the host's best.
    own: bool,
}

impl Paths {
    fn of(source: &AppSource) -> Paths {
        let mut paths = Paths { own: true, ..Paths::default() };
        paths.set(Place::List, &source.items);
        paths.set(Place::Key, &source.key);
        paths.set(Place::Time, source.time.as_deref().unwrap_or(""));
        paths
    }

    fn set(&mut self, place: Place, path: &str) {
        self.edits[place as usize].replace_text(short_path(place.root(), path));
        self.by_hand[place as usize] = false;
    }

    fn full(&self, place: Place) -> String {
        full_path(place.root(), &self.edits[place as usize].text)
    }

    fn take(&mut self, list: &SampleList) {
        self.set(Place::List, &list.items);
        self.set(Place::Key, list.keys.first().map_or("", String::as_str));
        self.set(Place::Time, list.times.first().map_or("", String::as_str));
    }
}

impl Place {
    fn root(self) -> &'static str {
        match self {
            Place::List => RESULT,
            Place::Key | Place::Time => ITEM,
        }
    }
}

/// A text field of the picker, for a handler that finds it again in the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Name(usize),
    Value(usize),
    Path(Place),
}

pub(crate) struct Picker {
    pub(super) member: String,
    pub(super) checks: Checks,
    pub(super) apps: Vec<CheckableApp>,
    pub(super) app: Option<String>,
    /// What the app was called where the source is stored, until the host lists it.
    known_as: Option<String>,
    pub(super) tool: Option<String>,
    pub(super) details: Vec<Detail>,
    pub(super) paths: Paths,
    pub(super) look: Look,
    /// The source the host has. It worked once, so it is never asked for again unchanged.
    saved: Option<AppSource>,
    pub(super) error: Option<Fault>,
    /// The form's More is unfolded.
    pub(super) more: bool,
    /// A save waits for the look on the wire.
    pub(super) saves: bool,
    /// The detail whose choices are open.
    pub(super) choosing: usize,
}

impl Picker {
    pub fn new(member: &str) -> Picker {
        Picker {
            member: member.to_owned(),
            checks: Checks::Unread,
            apps: Vec::new(),
            app: None,
            known_as: None,
            tool: None,
            details: Vec::new(),
            paths: Paths::default(),
            look: Look::Not,
            saved: None,
            error: None,
            more: false,
            saves: false,
            choosing: 0,
        }
    }

    /// Take a stored source. What is on screen already is only marked as stored, so what the app
    /// answered stays.
    pub fn load(&mut self, stored: AppSource, name: Option<&str>) {
        let same = self.current().as_ref() == Some(&stored);
        self.saved = Some(stored);
        if !same {
            self.known_as = name.map(str::to_owned);
            self.restore();
        }
    }

    /// Back to the source the host has.
    fn restore(&mut self) {
        let Some(stored) = &self.saved else { return };
        self.app = Some(stored.server_id.clone());
        let tool = stored.tool.clone();
        self.start(Some(tool));
    }

    /// The host has another source now. What is on screen was changed here, and stays.
    pub fn keep(&mut self, stored: AppSource) {
        self.saved = Some(stored);
    }

    /// Back on screen after its surface was left, maybe to sign in to the app it is about.
    pub fn resume(&mut self) {
        self.relink();
        self.ask_again();
    }

    /// The host's list is needed on screen.
    pub fn want(&mut self) {
        if self.checks == Checks::Unread {
            self.checks = Checks::Wanted;
        }
    }

    /// Ask for the host's list again.
    pub fn ask_again(&mut self) {
        self.checks = Checks::Wanted;
        self.error = None;
    }

    /// Another member's apps from here on. The choices stay, to compare with what that one has.
    pub fn set_member(&mut self, member: &str) {
        if self.member == member {
            return;
        }
        let wanted = self.checks != Checks::Unread;
        self.member = member.to_owned();
        self.apps.clear();
        self.checks = if wanted { Checks::Wanted } else { Checks::Unread };
        self.changed();
    }

    /// The link is new: what was asked over the old one gets no answer.
    pub fn relink(&mut self) {
        if matches!(self.checks, Checks::Asking(_)) {
            self.checks = Checks::Wanted;
        }
        if matches!(self.look, Look::Asking(_)) {
            self.look = Look::Not;
            self.saves = false;
            self.error = Some((Part::Look, DROPPED.to_owned()));
        }
    }

    pub(super) fn app_now(&self) -> Option<&CheckableApp> {
        let id = self.app.as_ref()?;
        self.apps.iter().find(|app| app.server_id == *id)
    }

    pub(super) fn tool_now(&self) -> Option<&CheckableTool> {
        let name = self.tool.as_ref()?;
        self.app_now()?.tools.iter().find(|tool| tool.name == *name)
    }

    /// An app is picked, or stored.
    pub fn picked(&self) -> bool {
        self.app.is_some()
    }

    /// What the app is called.
    pub fn app_name(&self) -> Option<&str> {
        let id = self.app.as_deref()?;
        Some(self.app_now().map(|app| app.name.as_str()).or(self.known_as.as_deref()).unwrap_or(id))
    }

    /// The check in words: "Search mail".
    pub fn tool_name(&self) -> Option<String> {
        self.tool.as_deref().map(readable)
    }

    /// A tool of the app in words, with its raw name where another one reads the same.
    pub(super) fn label_of(&self, tool: &str) -> String {
        let words = readable(tool);
        let tools = self.app_now().map(|app| app.tools.as_slice()).unwrap_or_default();
        let twin = tools.iter().any(|other| other.name != tool && readable(&other.name) == words);
        if twin { format!("{words} ({})", plain(tool)) } else { words }
    }

    fn app_words(&self) -> String {
        self.app_name().unwrap_or("The app").to_owned()
    }

    pub(super) fn pick_app(&mut self, id: &str) {
        if self.app.as_deref() == Some(id) {
            return;
        }
        self.app = Some(id.to_owned());
        self.known_as = None;
        let stored = self.saved.as_ref().filter(|saved| saved.server_id == id).map(|saved| saved.tool.clone());
        let only = match self.app_now().map(|app| app.tools.as_slice()) {
            Some([only]) => Some(only.name.clone()),
            _ => None,
        };
        self.start(stored.or(only));
    }

    pub(super) fn pick_tool(&mut self, name: &str) {
        if self.tool.as_deref() != Some(name) {
            self.start(Some(name.to_owned()));
        }
    }

    /// The stored source, while its app and tool are the ones picked.
    fn stored_here(&self) -> Option<&AppSource> {
        self.saved
            .as_ref()
            .filter(|saved| self.app.as_ref() == Some(&saved.server_id) && self.tool.as_ref() == Some(&saved.tool))
    }

    /// Begin with `tool`: as it is stored, else with nothing filled in.
    fn start(&mut self, tool: Option<String>) {
        self.tool = tool;
        self.look = Look::Not;
        self.saves = false;
        self.error = None;
        let stored = self.stored_here().cloned();
        self.paths = stored.as_ref().map(Paths::of).unwrap_or_default();
        self.details = stored
            .iter()
            .flat_map(|stored| &stored.arguments)
            .map(|argument| Detail::new(&argument.name, &argument.value))
            .collect();
        self.fill_details(stored.is_none());
    }

    pub(super) fn fields(&self) -> Vec<ArgumentField> {
        match self.tool_now().map(CheckableTool::details) {
            Some(Details::Fields(fields)) => fields,
            _ => Vec::new(),
        }
    }

    /// The fields asked for beside what to check: the app needs them, and their names say what
    /// they are. Every other detail waits under More.
    pub(super) fn first_fields(&self) -> Vec<ArgumentField> {
        self.fields().into_iter().filter(asked_first).collect()
    }

    /// What is given to the tool under More: "Limit: 20".
    pub(super) fn other_details(&self) -> Vec<NamedTemplate> {
        let first = self.first_fields();
        self.arguments().into_iter().filter(|given| !first.iter().any(|field| field.name == given.name)).collect()
    }

    /// A line for every field the tool names. A stored one keeps its place and its value.
    fn fill_details(&mut self, fresh: bool) {
        for field in self.fields() {
            let at = self.details.iter().position(|detail| detail.name.text == field.name);
            if at.is_none() {
                // A switch shows as off, so off is what is sent.
                let off = fresh && field.required && field.kind == ArgumentKind::Boolean;
                self.details.push(Detail::new(&field.name, if off { "false" } else { "" }));
            }
        }
    }

    /// A choice of an app, a tool or a detail changed what the app would answer.
    pub(super) fn changed(&mut self) {
        self.look = Look::Not;
        self.saves = false;
        self.error = None;
        if !self.paths.own {
            self.paths = Paths::default();
        }
    }

    /// Fill in the detail called `name`, for a scene.
    pub(super) fn fill(&mut self, name: &str, value: &str) {
        if let Some(at) = self.details.iter().position(|detail| detail.name.text == name) {
            self.set_detail(at, value);
        }
    }

    pub(super) fn set_detail(&mut self, at: usize, value: &str) {
        if let Some(detail) = self.details.get_mut(at) {
            detail.value.replace_text(value);
            self.changed();
        }
    }

    pub(super) fn path(&self, place: Place) -> &TextEdit {
        &self.paths.edits[place as usize]
    }

    /// The host's form of the path on screen.
    pub(super) fn full_path(&self, place: Place) -> String {
        self.paths.full(place)
    }

    /// A person chose the paths, or they are stored.
    pub(super) fn paths_chosen(&self) -> bool {
        self.paths.own
    }

    pub(super) fn by_hand(&self, place: Place) -> bool {
        self.paths.by_hand[place as usize]
    }

    pub(super) fn write_by_hand(&mut self, place: Place) {
        self.paths.by_hand[place as usize] = true;
        self.path_typed();
    }

    pub(super) fn path_typed(&mut self) {
        self.paths.own = true;
        self.error = None;
    }

    /// Pick a path the sample has. Another list brings its own best key and time.
    pub(super) fn pick_path(&mut self, place: Place, path: &str) {
        let list = match (&self.look, place) {
            (Look::Found(lists), Place::List) => lists.iter().find(|list| list.items == path).cloned(),
            _ => None,
        };
        match list {
            Some(list) => self.paths.take(&list),
            None => self.paths.set(place, path),
        }
        self.path_typed();
    }

    /// Give up the paths a person chose: the next look finds the best list again.
    pub(super) fn drop_paths(&mut self) {
        self.paths = Paths::default();
        self.changed();
    }

    pub(super) fn slot(&mut self, slot: Slot) -> Option<&mut TextEdit> {
        match slot {
            Slot::Name(at) => self.details.get_mut(at).map(|detail| &mut detail.name),
            Slot::Value(at) => self.details.get_mut(at).map(|detail| &mut detail.value),
            Slot::Path(place) => Some(&mut self.paths.edits[place as usize]),
        }
    }

    /// What was typed for the tool, in its order. An empty value is only sent when it is stored.
    pub(super) fn arguments(&self) -> Vec<NamedTemplate> {
        let fields = self.fields();
        let stored = self.stored_here();
        let mut out = Vec::new();
        for detail in &self.details {
            let name = detail.name.text.trim();
            let kept = stored.and_then(|stored| stored.arguments.iter().find(|argument| argument.name == name));
            let as_stored = kept.is_some_and(|kept| kept.value == detail.value.text);
            let text = fields.iter().find(|field| field.name == name).is_none_or(|f| f.kind == ArgumentKind::String);
            let value = if text || as_stored { detail.value.text.as_str() } else { detail.value.text.trim() };
            if !name.is_empty() && (!value.is_empty() || as_stored) {
                out.push(NamedTemplate { name: name.to_owned(), value: value.to_owned() });
            }
        }
        out
    }

    /// What is on screen, whether or not it can be used yet.
    fn current(&self) -> Option<AppSource> {
        Some(AppSource {
            server_id: self.app.clone()?,
            tool: self.tool.clone()?,
            arguments: self.arguments(),
            items: self.paths.full(Place::List),
            key: self.paths.full(Place::Key),
            time: Some(self.paths.full(Place::Time)).filter(|time| !time.is_empty()),
        })
    }

    /// The host has a source, and what is on screen is another one.
    pub fn differs(&self) -> bool {
        self.saved.is_some() && self.current() != self.saved
    }

    /// A person changed the source here, or picked one where the host has none.
    pub fn touched(&self) -> bool {
        if self.saved.is_some() { self.differs() } else { self.picked() }
    }

    /// `source` is what is on screen.
    pub fn shows(&self, source: &AppSource) -> bool {
        self.current().as_ref() == Some(source)
    }

    fn detail_fault(&self) -> Option<Fault> {
        if self.details.iter().any(|d| d.name.text.trim().is_empty() && !d.value.text.trim().is_empty()) {
            return Some((Part::More, "Give every detail a name.".to_owned()));
        }
        self.fields().iter().find_map(|field| {
            let detail = self.details.iter().find(|detail| detail.name.text == field.name);
            let why = detail_error(field, detail.map_or("", |detail| detail.value.text.as_str()))?;
            Some((if asked_first(field) { Part::Details } else { Part::More }, why))
        })
    }

    /// Where the host's words about the details belong: under More when they name one that is
    /// there, or when all of them are.
    fn details_part(&self, said: &str) -> Part {
        let first = self.first_fields();
        let mut named = said.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-');
        let folded = |word: &str| {
            self.details.iter().any(|detail| detail.name.text == word) && !first.iter().any(|field| field.name == word)
        };
        if first.is_empty() || named.any(folded) { Part::More } else { Part::Details }
    }

    /// The app, the tool and its details, ready to ask with.
    pub(super) fn asked(&self) -> Result<AppSource, Fault> {
        if self.app.is_none() {
            let why = if self.checks == Checks::Unsupported { UNSUPPORTED.to_owned() } else { "Pick an app.".to_owned() };
            return Err((Part::App, why));
        }
        let source = self.current().ok_or_else(|| (Part::Tool, "Pick what to check.".to_owned()))?;
        match self.detail_fault() {
            Some(fault) => Err(fault),
            None => Ok(source),
        }
    }

    /// The source to use, or what to do first. The stored one is good as it is. Any other needs a
    /// look that found its list, or the paths that are stored for the same tool.
    pub fn source(&self) -> Result<AppSource, Fault> {
        if let Some(saved) = self.saved.as_ref().filter(|_| !self.differs()) {
            return Ok(saved.clone());
        }
        let source = self.asked()?;
        let paths = |source: &AppSource| (source.items.clone(), source.key.clone(), source.time.clone());
        if self.stored_here().is_some_and(|stored| paths(stored) == paths(&source)) {
            return Ok(source);
        }
        let why = match &self.look {
            Look::Not => "Not connected. Troupe has to see what is there first. Try again once the connection is back.".to_owned(),
            Look::Asking(_) => format!("{} is still answering. Wait a moment.", self.app_words()),
            Look::Found(lists) if lists.iter().any(|list| list.reads(&source)) => return Ok(source),
            Look::Found(_) => match self.found() {
                Some(list) if list.count == 0 => "Troupe needs at least one thing there to start from.".to_owned(),
                Some(list) if !list.keys.is_empty() => {
                    return Err((Part::More, "Look again to check what you changed here.".to_owned()));
                }
                None if self.paths.own => {
                    return Err((Part::More, "Look again to check what you changed here.".to_owned()));
                }
                _ => "Troupe can't use what it found. Pick something else to check.".to_owned(),
            },
        };
        Err((Part::Look, why))
    }

    /// Only a look is missing before this source can be used. That one is needed is not for the
    /// person to know: a save looks first.
    pub(super) fn needs_look(&self) -> bool {
        matches!(self.look, Look::Not | Look::Asking(_)) && matches!(self.source(), Err((Part::Look, _)))
    }

    /// The list on screen, among what the app answered.
    pub(super) fn found(&self) -> Option<&SampleList> {
        let Look::Found(lists) = &self.look else { return None };
        let items = self.paths.full(Place::List);
        lists.iter().find(|list| list.items == items)
    }

    /// What the last look says, for a member called `member`.
    pub(super) fn found_words(&self, member: &str) -> Option<String> {
        let Look::Found(lists) = &self.look else { return None };
        let Some(list) = self.found() else {
            return Some(match lists.first() {
                None => format!("{} didn't answer with a list. Pick something else to check.", self.app_words()),
                Some(_) => "That list isn't in what the app answered.".to_owned(),
            });
        };
        Some(match list.count {
            0 => format!("Nothing there yet. Ask {member} to set it up in chat, or try again when something is there."),
            n if n > MAX_LISTED => format!("{n} there now, which is more than Troupe can keep track of. Narrow it down."),
            _ if list.keys.is_empty() => {
                "Troupe can't tell these apart. Say how under More, or pick something else to check.".to_owned()
            }
            n => format!("{n} there now. Only new ones count."),
        })
    }

    /// Show what is wrong, unfolding the part it is in. An app that let the host down is read
    /// again: the host has one code for no answer and for an ended sign-in, and only the list of
    /// apps tells them apart.
    pub fn refuse(&mut self, (part, why): Fault) {
        match part {
            Part::More => self.more = true,
            Part::App if self.app.is_some() && self.checks == Checks::Ready => self.checks = Checks::Wanted,
            Part::App | Part::Tool | Part::Details | Part::Look => {}
        }
        self.error = Some((part, why));
    }

    /// Where one of the host's reasons belongs here, in plain words. None for one that is not
    /// about the source.
    pub fn fault(&self, issue: &Issue) -> Option<Fault> {
        let app = self.app_words();
        let raw = self.tool.as_deref().unwrap_or("");
        let said = match raw {
            "" => issue.message.clone(),
            raw => issue.message.replace(raw, &readable(raw)),
        };
        Some(match issue.code.as_str() {
            "unknown_mcp_server" => (Part::App, format!("{app} isn't one of this teammate's apps. Pick another one.")),
            "mcp_server_unavailable" => {
                (Part::App, format!("Troupe can't get into {app} right now. Try again in a minute."))
            }
            "unknown_mcp_tool" => (Part::Tool, format!("{app} doesn't offer this any more. Pick something else.")),
            "mcp_tool_not_read_only" => {
                (Part::Tool, format!("Troupe can't check this in {app} safely. Pick something else."))
            }
            "invalid_mcp_arguments" => (self.details_part(&issue.message), format!("{app} needs other details: {said}")),
            "invalid_template" => match said.split(['.', ':']).next().unwrap_or("").trim() {
                "arguments" => (self.details_part(&issue.message), format!("Troupe can't use this detail: {said}")),
                "key" => (Part::More, "Troupe can't tell items apart by this. Pick another field.".to_owned()),
                "time" => (Part::More, "Troupe can't read a time there. Pick another field.".to_owned()),
                "items" => (Part::More, "Troupe can't find a list there. Pick another one.".to_owned()),
                // Whoever uses the source has templates of its own.
                _ => return None,
            },
            // The host has one code for this and for paths that do not fit; the way out differs.
            "app_items_invalid" if issue.message.ends_with(troupe_protocol::ASK_FOR_FEWER) => (
                self.details_part(""),
                format!("{app} answered with more than {MAX_LISTED} items, which is more than Troupe can keep track of. Narrow it down here."),
            ),
            "app_items_invalid" if self.paths.own => {
                (Part::More, format!("What {app} answered doesn't fit this. Look for other lists."))
            }
            "app_check_failed" | "app_items_invalid" => {
                (self.details_part(""), format!("Troupe couldn't read what {app} answered. Check the details."))
            }
            _ => return None,
        })
    }

    /// Whether the answer to `call` is this picker's to take.
    pub(super) fn waits_for(&self, read: Read, call: u64) -> bool {
        match read {
            Read::Checks => self.checks == Checks::Asking(call),
            Read::Sample => self.look == Look::Asking(call),
        }
    }

    pub(super) fn checks_read(&mut self, result: Result<Value, WsError>) {
        self.checks = match result {
            Ok(value) => {
                // Its name, for when it is not listed any more.
                self.known_as = self.app_name().map(str::to_owned);
                self.apps = parse_apps(&value);
                self.fill_details(false);
                // The row says it better once the list has it: to sign in, or that the app is gone.
                let ready = self.app_now().is_some_and(|app| app.status == AppStatus::Ready);
                if !ready && self.app.is_some() && matches!(self.error, Some((Part::App, _))) {
                    self.error = None;
                }
                Checks::Ready
            }
            Err(e) if e.code == CLOSED => Checks::Wanted,
            Err(e) if too_old(&e) => Checks::Unsupported,
            Err(e) => Checks::Failed(refusal(&e)),
        };
    }

    pub(super) fn sample_read(&mut self, result: Result<Value, WsError>) {
        self.look = Look::Not;
        match result {
            Ok(value) => {
                let lists = parse_lists(&value);
                let shown = lists.iter().find(|list| list.items == self.paths.full(Place::List)).cloned();
                match shown.filter(|_| self.paths.own) {
                    Some(list) if self.paths.full(Place::Key).is_empty() => self.paths.take(&list),
                    Some(_) => {}
                    None if self.paths.own => {}
                    None => {
                        if let Some(list) = source::best(&lists) {
                            self.paths.take(list);
                            // There is something to pick from, and only a person can say what.
                            self.more |= list.keys.is_empty() && (1..=MAX_LISTED).contains(&list.count);
                        }
                    }
                }
                self.look = Look::Found(lists);
            }
            Err(e) if e.code == CLOSED => self.refuse((Part::Look, DROPPED.to_owned())),
            Err(e) if too_old(&e) => self.checks = Checks::Unsupported,
            Err(e) => {
                let fault = issues(&e).iter().find_map(|issue| self.fault(issue));
                self.refuse(fault.unwrap_or_else(|| (Part::Look, refusal(&e))));
            }
        }
    }
}

/// Whether a detail is asked for beside what to check.
fn asked_first(field: &ArgumentField) -> bool {
    field.required && field.kind != ArgumentKind::Json && plain_name(&field.name)
}

/// The host does not know this request.
fn too_old(error: &WsError) -> bool {
    error.code == "unsupported" || matches!(memory_failure(error), MemoryStatus::Unsupported)
}

fn refusal(error: &WsError) -> String {
    match error.code.as_str() {
        "forbidden" => WATCHES.to_owned(),
        code if error.message.is_empty() => code.to_owned(),
        _ => error.message.clone(),
    }
}

/// A picker's text field. Its surface may close under a key press already on its way.
pub(super) fn edit(s: &mut State, host: Host, slot: Slot) -> &mut TextEdit {
    if (host.get)(s).and_then(|picker| picker.slot(slot)).is_none() {
        return &mut s.crew_ui.source_scratch;
    }
    (host.get)(s).and_then(|picker| picker.slot(slot)).expect("it was there a line ago")
}

#[cfg(test)]
#[path = "app_source_tests.rs"]
mod tests;
