//! What a person sets about how a member looks around, from About → Initiative and Settings →
//! Initiative. Each change goes out alone, one at a time per member, on the revision the answer
//! before it brought. The host owns every value: what is on its way shows only until it answers.
//! Adding and changing a look is in `look_dialog`.

use std::collections::BTreeMap;

use model::crew::{self, CrewPage};
use model::crew_initiative::{CrewLook, Hours, Level, MemberInitiative, Status};
use model::crew_initiative_settings::{Field, Setting};
use model::crew_routine_when::parse_time;
use rune::TextEdit;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::about_state::AboutTab;
use super::app_source::issues;
use super::apps::SettingsPage;
use super::initiative::NOT_ANSWERED;
use super::look_dialog::LookDialog;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

pub(crate) const CHANGED: &str = "Changed on another device";
/// The keys of the hours' two fields. Leaving both saves them.
pub(crate) const FROM: &str = "crew-initiative-from";
pub(crate) const TO: &str = "crew-initiative-to";

/// A request about one member's settings or looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MemberCall {
    /// One setting, by member.
    Set(String),
    /// A look turned on or off, or taken away, by its id.
    Look(String),
    /// The look dialog's save: its member, its command, and whether they start to suggest after it.
    Save { member: String, command: String, then_suggest: bool },
    Unmute { member: String, topic: String },
}

/// What a line says something went wrong about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Spot {
    Field(Field),
    /// The two times as they are typed. The days beside them are saved without them.
    Times,
    Look(String),
    Topic(String),
}

/// A command and what it asked for.
pub(super) struct Request {
    pub payload: Value,
    pub command: String,
    /// The link closed before an answer came, so it may have happened.
    pub lost: bool,
}

impl Request {
    /// Ask for `payload`. After a lost link the same request goes under the same command id, so
    /// the host does it once.
    pub fn new(payload: Value, before: Option<Request>) -> Request {
        let again = before.filter(|before| before.lost && before.payload == payload);
        let command = again.map_or_else(crate::ids::uuid, |before| before.command);
        Request { payload, command, lost: false }
    }
}

/// The settings of one member that the host has not confirmed.
#[derive(Default)]
struct Queue {
    sent: Option<(Setting, Request)>,
    /// What was changed since, one of each setting, in the order it came, with the revision it was
    /// picked over.
    waiting: Vec<(Setting, i64)>,
}

impl Queue {
    fn on_wire(&self) -> bool {
        self.sent.as_ref().is_some_and(|(_, request)| !request.lost)
    }
}

/// The hours' days and times, unfolded.
pub(crate) struct HoursEdit {
    pub member: String,
    pub from: TextEdit,
    pub to: TextEdit,
    /// What the fields hold while nobody types: the host's times, or what went to it last.
    opened: (String, String),
    /// The host's times that what was typed is over.
    over: (String, String),
    focused: bool,
    /// What is typed is no time, and stays until it is one.
    wrong: bool,
}

impl HoursEdit {
    fn new(member: &str, hours: &Hours) -> HoursEdit {
        let (from, to) = (TextEdit::new(&hours.from), TextEdit::new(&hours.to));
        HoursEdit { member: member.to_owned(), from, to, opened: times(hours), over: times(hours), focused: false, wrong: false }
    }

    /// Something was typed that did not go to the host.
    fn typed(&self) -> bool {
        self.from.text != self.opened.0 || self.to.text != self.opened.1
    }

    /// Change the words in place: a field that is built anew loses the keyboard.
    fn put(&mut self, (from, to): &(String, String)) {
        for (field, words) in [(&mut self.from, from), (&mut self.to, to)] {
            if field.text != *words {
                field.replace_text(words.as_str());
            }
        }
        self.wrong = false;
    }

    /// Show the host's times, with nothing typed over them.
    fn show(&mut self, hours: &Hours) {
        self.opened = times(hours);
        self.over = times(hours);
        self.put(&times(hours));
    }

    /// These times are on their way to the host.
    fn sent(&mut self, hours: &Hours) {
        self.opened = times(hours);
        self.put(&times(hours));
    }

    /// What was sent did not get there, so what the fields hold is typed over the host's again.
    fn unsent(&mut self) {
        self.opened = self.over.clone();
    }
}

fn times(hours: &Hours) -> (String, String) {
    (hours.from.clone(), hours.to.clone())
}

#[derive(Default)]
pub(crate) struct SettingsUi {
    queues: BTreeMap<String, Queue>,
    /// A look on its way to be on or off, or to be gone (None).
    looks: BTreeMap<String, (Option<bool>, Request)>,
    topics: BTreeMap<(String, String), Request>,
    errors: BTreeMap<(String, Spot), String>,
    pub hours: Option<HoursEdit>,
    /// Limits are unfolded.
    pub limits: bool,
    pub dialog: Option<LookDialog>,
    /// The look whose menu is open.
    pub menu: Option<String>,
    /// The member whose level is being picked in Settings.
    pub leveling: Option<String>,
}

impl SettingsUi {
    pub fn error(&self, member: &str, spot: &Spot) -> Option<&str> {
        self.errors.iter().find(|((of, at), _)| of == member && at == spot).map(|(_, why)| why.as_str())
    }

    pub fn fail(&mut self, member: &str, spot: Spot, why: impl Into<String>) {
        self.errors.insert((member.to_owned(), spot), why.into());
    }

    fn hours_of(&mut self, member: &str) -> Option<&mut HoursEdit> {
        self.hours.as_mut().filter(|edit| edit.member == member)
    }

    fn forgive(&mut self, member: &str, spot: Spot) {
        self.errors.remove(&(member.to_owned(), spot));
    }

    /// Something about this look is on its way.
    pub fn look_busy(&self, id: &str) -> bool {
        self.looks.get(id).is_some_and(|(_, request)| !request.lost)
    }

    pub fn topic_busy(&self, member: &str, topic: &str) -> bool {
        self.topics.get(&(member.to_owned(), topic.to_owned())).is_some_and(|request| !request.lost)
    }

    /// No page shows any of this now.
    pub fn leave(&mut self) {
        self.errors.clear();
        self.menu = None;
        self.leveling = None;
    }
}

pub(super) fn words(error: &WsError, name: &str) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "REVISION_CONFLICT" => CHANGED.to_owned(),
        "CREW_ACT_UNAVAILABLE" => format!("{name} can't act alone yet."),
        "CREW_ROUTINES_UNAVAILABLE" => "Looking around isn't running on your computer right now.".to_owned(),
        "forbidden" => "This device can't change this.".to_owned(),
        code => {
            let issue = issues(error).into_iter().map(|issue| issue.message).find(|words| !words.is_empty());
            let said = issue.unwrap_or_else(|| error.message.clone());
            if said.is_empty() { code.to_owned() } else { said }
        }
    }
}

fn answered<T: DeserializeOwned>(value: Option<&Value>, name: &str) -> Option<T> {
    serde_json::from_value(value?.get(name)?.clone()).ok()
}

impl State {
    /// A member's settings with what is on its way to the host in them.
    pub(crate) fn member_initiative(&self, id: &str) -> Option<MemberInitiative> {
        let ui = &self.crew_ui.initiative;
        let mut shown = ui.list.member(id)?.clone();
        if let Some(queue) = ui.settings.queues.get(id) {
            let sent = queue.sent.iter().filter(|(_, request)| !request.lost).map(|(setting, _)| setting);
            sent.chain(queue.waiting.iter().map(|(setting, _)| setting)).for_each(|setting| setting.apply(&mut shown));
        }
        for look in &mut shown.looks {
            if let Some((Some(on), request)) = ui.settings.looks.get(&look.id)
                && !request.lost
            {
                look.enabled = *on;
            }
        }
        Some(shown)
    }

    pub(super) fn crew_name(&self, member: &str) -> String {
        self.crew.members.iter().find(|m| m.id == member).map_or_else(|| "They".to_owned(), |m| m.name.clone())
    }

    /// The member whose Initiative tab is on screen.
    pub(crate) fn initiative_tab_member(&self) -> Option<String> {
        self.about_member_id().filter(|_| self.crew_ui.about_tab == AboutTab::Initiative)
    }

    /// Save one setting. While one of this member's is on its way, it waits for the revision the
    /// answer brings, and the newest value of each setting is the one that goes.
    pub(crate) fn set_initiative(&mut self, member: &str, setting: Setting) {
        if self.ideas_locked() {
            return;
        }
        let Some(shown) = self.member_initiative(member) else { return };
        let ui = &mut self.crew_ui.initiative.settings;
        ui.forgive(member, Spot::Field(setting.field()));
        if setting.is_in(&shown) {
            return;
        }
        let queue = ui.queues.entry(member.to_owned()).or_default();
        let same = |other: &Setting| other.field() == setting.field();
        let sent = queue.sent.as_ref().filter(|(sent, request)| !request.lost && same(sent));
        let sent = sent.and_then(|(_, request)| request.payload["baseRevision"].as_i64());
        let waits = queue.waiting.iter().find(|(waits, _)| same(waits)).map(|(_, over)| *over);
        // While one of the same setting is on its way, the page shows that and not the host's.
        let over = waits.or(sent).unwrap_or(shown.revision);
        queue.waiting.retain(|(waits, _)| !same(waits));
        let quiet = matches!(setting, Setting::Level(Level::Quiet));
        queue.waiting.push((setting, over));
        if quiet {
            // They read these, and the press takes their places off the tab.
            self.take_hidden_faults(member);
        }
        self.send_setting(member);
    }

    /// Drop what waited when the host has newer settings than it was picked over: it would undo
    /// another device's change.
    fn drop_outdated(&mut self, member: &str) {
        let ui = &mut self.crew_ui.initiative;
        let Some(now) = ui.list.member(member).map(|m| m.revision) else { return };
        let Some(queue) = ui.settings.queues.get_mut(member) else { return };
        let mut fields = Vec::new();
        queue.waiting.retain(|(setting, over)| {
            let current = *over >= now;
            if !current {
                fields.push(setting.field());
            }
            current
        });
        if !fields.is_empty() {
            self.settings_not_saved(member, fields, CHANGED, false);
        }
    }

    fn send_setting(&mut self, member: &str) {
        let ui = &mut self.crew_ui.initiative;
        let Some(revision) = ui.list.member(member).map(|m| m.revision) else { return };
        let Some(queue) = ui.settings.queues.get_mut(member) else { return };
        if queue.on_wire() || queue.waiting.is_empty() {
            return;
        }
        let (setting, _) = queue.waiting.remove(0);
        let (name, value) = setting.payload();
        let mut payload = json!({"memberId": member, "baseRevision": revision});
        payload[name] = value;
        let request = Request::new(payload.clone(), queue.sent.take().map(|(_, before)| before));
        let command = request.command.clone();
        log::info!("[crew.initiative] set {name} of {member}");
        queue.sent = Some((setting, request));
        let call = MemberCall::Set(member.to_owned());
        self.raw_call_with_command_id("crew_initiative_set", payload, command, |_| Pending::Crew(Call::Member(call)));
    }

    /// How much a member does alone. The first look is picked before they start to look around.
    pub(crate) fn choose_level(&mut self, member: &str, level: Level) {
        let Some(shown) = self.member_initiative(member) else { return };
        if self.ideas_locked() {
            return;
        }
        if level != Level::Suggest || !shown.looks.is_empty() {
            self.set_initiative(member, Setting::Level(level));
            return;
        }
        let field = Spot::Field(Field::Level);
        if self.member_has_apps(member) {
            self.crew_ui.initiative.settings.forgive(member, field);
            self.open_look_dialog(member, None, true);
        } else {
            let why = format!("Give {} an app first", self.crew_name(member));
            self.crew_ui.initiative.settings.fail(member, field, why);
        }
    }

    /// The same from Settings, where there is no room to pick a look: that happens on their page.
    pub(crate) fn choose_level_in_settings(&mut self, member: &str, level: Level) {
        let first = self.crew_ui.initiative.list.member(member).is_some_and(|m| m.looks.is_empty());
        if level == Level::Suggest && first && !self.ideas_locked() {
            self.open_member_initiative(member);
        }
        self.choose_level(member, level);
    }

    /// The saved list of the models a member's agent offers, for the picker, and its sign-in, for
    /// Brain. Read once.
    pub(super) fn read_member_models(&mut self, member: &str) {
        let member = self.crew.members.iter().find(|m| m.id == member);
        let agent = member.map(|m| super::about::brain_agent(m).to_owned()).filter(|agent| !agent.is_empty());
        if let Some(agent) = agent.filter(|_| self.session.status == client::link::Status::Live) {
            self.read_catalog(&agent);
            self.sign_in_read(&agent);
        }
    }

    pub(super) fn member_has_apps(&self, member: &str) -> bool {
        let member = self.crew.members.iter().find(|m| m.id == member);
        member.is_some_and(|m| !crew::member_string_list(m, "mcpServers").is_empty())
    }

    /// Unfold the days and times, or fold them away and save what was typed.
    pub(crate) fn toggle_hours(&mut self, member: &str) {
        let open = self.crew_ui.initiative.settings.hours.as_ref().is_some_and(|edit| edit.member == member);
        self.close_hours();
        if !open && let Some(shown) = self.member_initiative(member) {
            self.crew_ui.initiative.settings.hours = Some(HoursEdit::new(member, &shown.hours));
        }
    }

    /// Save what was typed, and drop it when it is no time.
    fn close_hours(&mut self) {
        self.save_hours();
        let ui = &mut self.crew_ui.initiative.settings;
        if let Some(edit) = ui.hours.take().filter(|edit| edit.wrong) {
            ui.forgive(&edit.member, Spot::Times);
        }
    }

    /// Turn a day over. Times that are typed go first, or stop it when they cannot.
    pub(crate) fn toggle_look_day(&mut self, member: &str, day: &str) {
        if !self.save_hours() {
            return;
        }
        let Some(shown) = self.member_initiative(member) else { return };
        match shown.hours.toggled(day) {
            Some(hours) => self.set_initiative(member, Setting::Hours(hours)),
            None => self.crew_ui.initiative.settings.fail(member, Spot::Field(Field::Hours), "Pick at least one day."),
        }
    }

    pub(crate) fn move_look_hours(&mut self, member: &str, timezone: String) {
        if self.save_hours()
            && let Some(shown) = self.member_initiative(member)
        {
            self.set_initiative(member, Setting::Hours(Hours { timezone, ..shown.hours }));
        }
    }

    /// Save the times that are typed, once nobody types in them. Times nobody typed over send
    /// nothing, and times typed over older ones give way to what the host has now. False when
    /// what was typed cannot be saved.
    pub(crate) fn save_hours(&mut self) -> bool {
        let Some(edit) = &self.crew_ui.initiative.settings.hours else { return true };
        let member = edit.member.clone();
        let Some(host) = self.member_initiative(&member).map(|shown| shown.hours) else { return true };
        let read = |edit: &TextEdit| parse_time(&edit.text).map(|(hour, minute)| format!("{hour:02}:{minute:02}"));
        let opened = edit.opened.clone();
        let picked = match (read(&edit.from), read(&edit.to)) {
            _ if !edit.typed() => Ok(opened.clone()),
            (Some(from), Some(to)) if from != to => Ok((from, to)),
            (Some(_), Some(_)) => Err("Pick two different times."),
            _ => Err("Enter times like 08:00."),
        };
        let ui = &mut self.crew_ui.initiative.settings;
        let Some(edit) = &mut ui.hours else { return true };
        let (from, to) = match picked {
            Ok(picked) => picked,
            Err(why) => {
                edit.wrong = true;
                ui.fail(&member, Spot::Times, why);
                return false;
            }
        };
        let now = times(&host);
        if (&from, &to) == (&opened.0, &opened.1) {
            let was_wrong = edit.wrong;
            if now == opened {
                edit.put(&opened);
            } else {
                edit.show(&host);
            }
            if was_wrong {
                ui.forgive(&member, Spot::Times);
            }
        } else if now != opened && (&from, &to) != (&now.0, &now.1) {
            edit.show(&host);
            self.times_moved(&member);
            return false;
        } else {
            let hours = Hours { from, to, ..host };
            edit.sent(&hours);
            ui.forgive(&member, Spot::Times);
            self.set_initiative(&member, Setting::Hours(hours));
            self.refresh_hours();
        }
        true
    }

    /// The times on screen follow the host's, unless something else is typed over them. Times the
    /// host never answered about stay to be tried again, until it has others.
    fn refresh_hours(&mut self) {
        let Some(edit) = &self.crew_ui.initiative.settings.hours else { return };
        let member = edit.member.clone();
        let Some(host) = self.member_initiative(&member).map(|shown| shown.hours) else { return };
        let Some(edit) = &mut self.crew_ui.initiative.settings.hours else { return };
        let typed = edit.typed();
        if times(&host) == edit.opened || (typed && (edit.focused || edit.wrong)) {
            return;
        }
        let lost = typed && (edit.from.text != host.from || edit.to.text != host.to);
        edit.show(&host);
        if lost {
            self.times_moved(&member);
        }
    }

    /// The times that were typed gave way to another device's. A save of them that was lost has
    /// nothing left to try again.
    fn times_moved(&mut self, member: &str) {
        let ui = &mut self.crew_ui.initiative.settings;
        let lost = |(setting, request): &mut (Setting, Request)| request.lost && setting.field() == Field::Hours;
        if ui.queues.get_mut(member).is_some_and(|queue| queue.sent.take_if(lost).is_some()) {
            ui.forgive(member, Spot::Field(Field::Hours));
        }
        self.not_saved(member, vec![Spot::Times], CHANGED);
    }

    /// The host has none of these settings. `lost` when it never said so.
    fn settings_not_saved(&mut self, member: &str, fields: Vec<Field>, why: &str, lost: bool) {
        if fields.contains(&Field::Hours)
            && let Some(edit) = self.crew_ui.initiative.settings.hours_of(member).filter(|edit| lost || edit.typed())
        {
            edit.unsent();
        }
        self.not_saved(member, fields.into_iter().map(Spot::Field).collect(), why);
    }

    /// Say where it was made that a change was not saved, and in a toast when no page shows that
    /// now.
    fn not_saved(&mut self, member: &str, spots: Vec<Spot>, why: &str) {
        let settings = self.in_crew() && self.crew.crew_page == CrewPage::Settings;
        let settings = settings && self.crew_apps.page == SettingsPage::Initiative && spots.contains(&Spot::Field(Field::Level));
        for spot in spots {
            self.crew_ui.initiative.settings.fail(member, spot, why);
        }
        if settings {
            return;
        }
        if self.initiative_tab_member().as_deref() == Some(member) {
            self.say_hidden_faults(member);
        } else {
            self.say_not_saved(member, why);
        }
    }

    fn say_not_saved(&mut self, member: &str, why: &str) {
        let title = format!("Could not save how {} looks around", self.crew_name(member));
        self.toast_error(&title, why);
    }

    /// Whether the member's tab draws what this is about. One who only does what is asked has no
    /// more than the level on it.
    fn on_initiative_tab(&self, member: &str, spot: &Spot) -> bool {
        let Some(shown) = self.member_initiative(member) else { return true };
        match spot {
            Spot::Field(Field::Level) => true,
            _ if shown.level == Level::Quiet => false,
            Spot::Look(id) => shown.looks.iter().any(|look| look.id == *id),
            Spot::Topic(topic) => shown.muted_topics.contains(topic),
            Spot::Field(_) | Spot::Times => true,
        }
    }

    /// The faults of this member at places that are not on their tab now, taken out.
    fn take_hidden_faults(&mut self, member: &str) -> Option<String> {
        let errors = &self.crew_ui.initiative.settings.errors;
        let hidden: Vec<_> =
            errors.keys().filter(|(of, spot)| of == member && !self.on_initiative_tab(member, spot)).cloned().collect();
        let errors = &mut self.crew_ui.initiative.settings.errors;
        hidden.iter().filter_map(|key| errors.remove(key)).reduce(|first, _| first)
    }

    /// The place where a change was made can be gone by the time it is refused, or go with the
    /// view that is read after it. Then a toast says it.
    fn say_hidden_faults(&mut self, member: &str) {
        if let Some(why) = self.take_hidden_faults(member) {
            self.say_not_saved(member, &why);
        }
    }

    /// The tab, with where the focus is: leaving the times saves them, and leaving the tab closes
    /// what was open on it.
    pub(crate) fn initiative_tab_tick(&mut self, focused: Option<&str>) -> bool {
        let member = self.initiative_tab_member();
        let ui = &mut self.crew_ui.initiative.settings;
        let mut changed = false;
        if ui.dialog.as_ref().is_some_and(|dialog| Some(&dialog.member) != member.as_ref()) {
            super::look_dialog::close(self);
            changed = true;
        }
        let Some(edit) = &mut self.crew_ui.initiative.settings.hours else { return changed };
        let here = Some(&edit.member) == member.as_ref();
        let typing = here && matches!(focused, Some(FROM | TO));
        let left = std::mem::replace(&mut edit.focused, typing) && !typing;
        if !here {
            self.close_hours();
        } else if left {
            self.save_hours();
        }
        changed || left || !here
    }

    /// Turn a look on or off.
    pub(crate) fn switch_look(&mut self, id: &str, on: bool) {
        let Some(look) = self.crew_ui.initiative.list.look(id).cloned() else { return };
        let payload = json!({
            "memberId": look.member_id, "lookId": id, "baseRevision": look.revision, "enabled": on, "source": look.source,
        });
        self.change_look(&look, "crew_look_save", Some(on), payload);
    }

    pub(crate) fn delete_look(&mut self, id: &str) {
        let Some(look) = self.crew_ui.initiative.list.look(id).cloned() else { return };
        self.change_look(&look, "crew_look_delete", None, json!({"lookId": id, "revision": look.revision}));
    }

    fn change_look(&mut self, look: &CrewLook, kind: &'static str, on: Option<bool>, payload: Value) {
        let locked = self.ideas_locked();
        let ui = &mut self.crew_ui.initiative.settings;
        ui.menu = None;
        if locked || ui.look_busy(&look.id) {
            return;
        }
        ui.forgive(&look.member_id, Spot::Look(look.id.clone()));
        let request = Request::new(payload.clone(), ui.looks.remove(&look.id).map(|(_, before)| before));
        let command = request.command.clone();
        ui.looks.insert(look.id.clone(), (on, request));
        log::info!("[crew.initiative] {kind} of {}", look.id);
        let call = MemberCall::Look(look.id.clone());
        self.raw_call_with_command_id(kind, payload, command, |_| Pending::Crew(Call::Member(call)));
    }

    /// "Allow again": a muted kind may be suggested once more.
    pub(crate) fn allow_topic(&mut self, member: &str, topic: &str) {
        let locked = self.ideas_locked();
        let ui = &mut self.crew_ui.initiative.settings;
        if locked || ui.topic_busy(member, topic) {
            return;
        }
        ui.forgive(member, Spot::Topic(topic.to_owned()));
        let payload = json!({"memberId": member, "topic": topic});
        let key = (member.to_owned(), topic.to_owned());
        let request = Request::new(payload.clone(), ui.topics.remove(&key));
        let command = request.command.clone();
        ui.topics.insert(key, request);
        log::info!("[crew.initiative] allow a kind again for {member}");
        let call = MemberCall::Unmute { member: member.to_owned(), topic: topic.to_owned() };
        self.raw_call_with_command_id("crew_topic_unmute", payload, command, |_| Pending::Crew(Call::Member(call)));
    }

    /// The host's view arrived: what the link lost and the host has after all is done.
    pub(super) fn initiative_settings_watched(&mut self) {
        let ui = &mut self.crew_ui.initiative;
        if ui.list.status == Status::Unsupported {
            ui.settings = SettingsUi::default();
            return;
        }
        let settings = &mut ui.settings;
        let mut done = Vec::new();
        for (member, queue) in &mut settings.queues {
            let landed = queue.sent.as_ref().is_some_and(|(setting, request)| {
                request.lost && ui.list.member(member).is_some_and(|m| setting.is_in(m))
            });
            if landed && let Some((setting, _)) = queue.sent.take() {
                if let Setting::Hours(hours) = &setting
                    && let Some(edit) = settings.hours.as_mut().filter(|edit| edit.member == *member)
                {
                    edit.over = times(hours);
                    edit.unsent();
                }
                done.push((member.clone(), Spot::Field(setting.field())));
            }
        }
        settings.looks.retain(|id, (on, request)| {
            let look = ui.list.look(id);
            let landed = request.lost && look.map(|look| look.enabled) == *on;
            if landed && let Some(member) = request.payload["memberId"].as_str() {
                done.push((member.to_owned(), Spot::Look(id.clone())));
            }
            !landed
        });
        settings.topics.retain(|(member, topic), request| {
            let muted = ui.list.member(member).is_some_and(|m| m.muted_topics.contains(topic));
            !request.lost || muted
        });
        for key in done {
            settings.errors.remove(&key);
        }
        self.look_dialog_watched();
        self.refresh_hours();
        if let Some(member) = self.initiative_tab_member() {
            self.say_hidden_faults(&member);
        }
    }

    pub(crate) fn crew_member_initiative_reply(&mut self, call: MemberCall, result: Result<Option<Value>, WsError>) {
        if let Err(e) = &result {
            log::warn!("[crew.initiative] {call:?} refused: {}", e.code);
            if e.code == "forbidden" {
                self.crew_ui.initiative.view_only = true;
            }
        }
        match call {
            MemberCall::Set(member) => self.setting_reply(&member, result),
            MemberCall::Look(id) => self.look_reply(&id, result),
            MemberCall::Save { member, command, then_suggest } => {
                self.look_dialog_reply(&member, &command, then_suggest, result);
            }
            MemberCall::Unmute { member, topic } => self.topic_reply(member, topic, result),
        }
    }

    fn setting_reply(&mut self, member: &str, result: Result<Option<Value>, WsError>) {
        let name = self.crew_name(member);
        let ui = &mut self.crew_ui.initiative;
        let Some(queue) = ui.settings.queues.get_mut(member).filter(|queue| queue.on_wire()) else { return };
        let Some((setting, mut request)) = queue.sent.take() else { return };
        let error = match result {
            Ok(value) => {
                if let Some(now) = answered::<MemberInitiative>(value.as_ref(), "member") {
                    // This change is theirs, so what they picked after it was picked over it too.
                    for (_, over) in &mut queue.waiting {
                        *over = (*over).max(now.revision);
                    }
                    ui.list.set_member(now);
                }
                if let Setting::Hours(hours) = &setting
                    && let Some(edit) = ui.settings.hours_of(member)
                {
                    edit.over = times(hours);
                }
                self.drop_outdated(member);
                self.send_setting(member);
                self.refresh_hours();
                return;
            }
            Err(error) => error,
        };
        let mut fields = vec![setting.field()];
        let (closed, conflict) = (error.code == CLOSED, error.code == "REVISION_CONFLICT");
        if closed || conflict {
            // Nothing that waited may go on the values it was picked over.
            fields.extend(queue.waiting.drain(..).map(|(waits, _)| waits.field()));
        }
        if closed {
            request.lost = true;
            queue.sent = Some((setting, request));
        }
        self.settings_not_saved(member, fields, &words(&error, &name), closed);
        if conflict {
            self.read_initiative();
        }
        self.drop_outdated(member);
        self.send_setting(member);
        self.refresh_hours();
    }

    fn look_reply(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.initiative;
        let Some((on, mut request)) = ui.settings.looks.remove(id).filter(|(_, request)| !request.lost) else { return };
        let error = match result {
            Ok(value) => {
                match answered::<CrewLook>(value.as_ref(), "look").filter(|_| on.is_some()) {
                    Some(look) => ui.list.set_look(look),
                    None if on.is_none() => ui.list.remove_look(id),
                    None => {}
                }
                return;
            }
            Err(error) => error,
        };
        let Some(member) = ui.list.look(id).map(|look| look.member_id.clone()) else { return };
        match error.code.as_str() {
            "not_found" => {
                ui.list.remove_look(id);
                if on.is_none() {
                    return;
                }
            }
            "REVISION_CONFLICT" => self.read_initiative(),
            CLOSED => {
                request.lost = true;
                ui.settings.looks.insert(id.to_owned(), (on, request));
            }
            _ => {}
        }
        let why = words(&error, &self.crew_name(&member));
        self.not_saved(&member, vec![Spot::Look(id.to_owned())], &why);
    }

    fn topic_reply(&mut self, member: String, topic: String, result: Result<Option<Value>, WsError>) {
        let name = self.crew_name(&member);
        let ui = &mut self.crew_ui.initiative;
        let key = (member.clone(), topic.clone());
        let Some(mut request) = ui.settings.topics.remove(&key).filter(|request| !request.lost) else { return };
        match result {
            Ok(value) => {
                if let Some(now) = answered::<MemberInitiative>(value.as_ref(), "member") {
                    ui.list.set_member(now);
                }
            }
            Err(error) => {
                if error.code == CLOSED {
                    request.lost = true;
                    ui.settings.topics.insert(key, request);
                }
                self.not_saved(&member, vec![Spot::Topic(topic)], &words(&error, &name));
            }
        }
    }
}

/// The hours' fields, for a handler that finds them again in the state. The tab may close under a
/// key press already on its way.
pub(super) fn edit_from(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.initiative;
    ui.settings.hours.as_mut().map_or(&mut ui.scratch, |edit| &mut edit.from)
}

pub(super) fn edit_to(s: &mut State) -> &mut TextEdit {
    let ui = &mut s.crew_ui.initiative;
    ui.settings.hours.as_mut().map_or(&mut ui.scratch, |edit| &mut edit.to)
}
