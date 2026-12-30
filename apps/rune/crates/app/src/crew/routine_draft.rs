//! What the routine dialog holds while a person checks or writes a routine: the picker, the
//! text fields it reads from, and the payload it saves. A routine an app starts has its own side
//! in `routine_event`.

use model::crew_room_words::name_list;
use model::crew_routine_when::{self as when, Repeat, When};
use model::crew_routines::{CrewRoutine, MAX_MESSAGE_BYTES, MAX_NAME_CHARS, Missed, Whose, clip_bytes, name_from};
use rune::TextEdit;
use serde_json::{Value, json};

use super::app_source::{Issue, Part};
use super::local_time;
use super::routine_event::{Event, Missing};
use super::routines::Then;
use crate::chat_strips::{device_timezone, user_timezone};

/// Where an error is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    /// Who answers in its group.
    Who,
    When,
    /// A part of what an app is checked for.
    Source(Part),
    What,
    /// Above the buttons.
    Form,
}

impl Field {
    /// The field one of the host's reasons is about, and what to say there. The code decides; None
    /// for one that only its words place. `event` is the app's side, when that is what is saved.
    pub(super) fn of_reason(issue: &Issue, event: Option<&Event>) -> Option<(Field, String)> {
        match issue.code.as_str() {
            "event_cadence_out_of_range" => {
                Some((Field::When, "An app can be checked every 5 minutes to 24 hours.".to_owned()))
            }
            "invalid_active_hours" => Some((Field::When, "Pick two different times, like 08:00 and 20:00.".to_owned())),
            _ => {
                let source = event.and_then(|event| event.picker.fault(issue));
                source.map(|(part, why)| (Field::Source(part), why)).or_else(|| {
                    // The host reads the message as a template too, and names the field first.
                    let braces = [
                        "invalid_template",
                        "unknown_node_reference",
                        "non_ancestor_reference",
                        "loop_item_outside_body",
                        "secret_not_allowed",
                    ];
                    if !braces.contains(&issue.code.as_str()) {
                        return None;
                    }
                    let why = issue.message.strip_prefix("message")?;
                    let why = why.strip_prefix(':').or_else(|| why.strip_prefix(' '))?;
                    Some((Field::What, format!("Troupe can't use what is between the braces: {}", why.trim())))
                })
            }
        }
    }

    /// The field a host validation message is about.
    pub fn of_issue(message: &str) -> Field {
        let message = message.to_lowercase();
        let about = |words: &[&str]| words.iter().any(|word| message.contains(word));
        if about(&["who answers"]) {
            Field::Who
        } else if about(&["schedule", "cron", "timezone", "every_ms", "when", "trigger"]) {
            Field::When
        } else if message.starts_with("name ") {
            Field::Name
        } else if about(&["message", "name", "template"]) {
            Field::What
        } else {
            Field::Form
        }
    }
}

/// Where a person finds a part that somebody else changed too, in the words on the form.
pub(super) const UNDER_WHEN: &str = "under “When”";
/// What the dialog says when the host's routine changed under it.
pub(super) const CHANGED: &str = "This routine just changed. This is the newest version. Check it, then try again.";

/// What it says when the proposal it was moving was approved meanwhile. `home` is where it stays.
fn stays(home: &Whose) -> String {
    let home = if home.group().is_some() { "group" } else { "teammate" };
    format!("This routine was just approved, so it stays with its {home}. Check it, then try again.")
}

/// What it says while nobody would answer in its group.
pub(super) const NOBODY: &str = "Pick who answers.";

/// What it says when the link took the answer to a save with it: the host may have it.
pub(super) const MAY_BE_SAVED: &str = "The connection dropped. This routine may be saved already.";

/// Said by the buttons for what is wrong further up.
const ABOVE: &str = "Check the part marked above, then try again.";

/// What starts a routine.
#[derive(Clone, Debug, PartialEq)]
enum Starts {
    Clock(When),
    /// Something new in an app, as the host stores it.
    App(Value),
}

/// The parts of a routine a person can change here, as the host has them.
struct Stored {
    starts: Starts,
    name: String,
    message: String,
    missed: Missed,
    answers: Option<String>,
}

impl Stored {
    fn of(routine: &CrewRoutine, since: i64) -> Stored {
        let starts = if routine.is_event() {
            Starts::App(routine.when.clone())
        } else {
            Starts::Clock(with_moment(When::parse(&routine.when), since))
        };
        Stored {
            starts,
            name: routine.name.clone(),
            message: routine.message.clone(),
            missed: routine.missed,
            answers: routine.answers.clone(),
        }
    }
}

/// "Once" starts an hour ahead, on a whole hour, until a person picks a moment.
fn with_moment(mut when: When, since: i64) -> When {
    const HOUR: i64 = 3_600_000;
    if when.at == 0 {
        when.at = (since / HOUR + 2) * HOUR;
    }
    when
}

/// Whether the host has everything of `sent`. It adds what this client left out.
fn within(sent: &Value, stored: &Value) -> bool {
    match sent {
        Value::Null => true,
        Value::Object(fields) => {
            fields.iter().all(|(name, field)| within(field, stored.get(name).unwrap_or(&Value::Null)))
        }
        _ => sent == stored,
    }
}

pub(crate) struct Draft {
    /// The teammate or the group it is for.
    pub whose: Whose,
    /// Whose it is on the host.
    home: Whose,
    /// The teammate picked to answer in its group. None leaves it to the group's leader.
    pub answers: Option<String>,
    /// Who suggests it, as the host names them. Only it knows that for a group's.
    pub by: Option<String>,
    /// The routine it edits. None until a new one is first saved.
    pub routine: Option<String>,
    pub revision: i64,
    /// Nobody has approved the stored revision yet.
    pub proposed: bool,
    /// The main button turns the routine on, rather than saving an edit to one that is on.
    pub turns_on: bool,
    /// Opened empty, rather than on a routine the host has.
    pub fresh: bool,
    /// On at the host, as its last frame said.
    enabled: bool,
    pub name: TextEdit,
    /// The name is a person's or the host's. Until then it follows the message.
    pub named: bool,
    /// The title is a field, to change the name in.
    pub naming: bool,
    /// The sentence this device sent the member and got this routine for, to quote.
    pub sentence: Option<String>,
    /// Something new in an app starts it, not a clock. Both sides keep what was typed.
    pub from_app: bool,
    /// An app started it until a group was picked. It does again for a teammate.
    app_waits: bool,
    pub event: Event,
    /// The host's words for a schedule the picker cannot say.
    pub when_label: String,
    pub when: When,
    pub time: TextEdit,
    pub dates: TextEdit,
    pub every: TextEdit,
    pub message: TextEdit,
    pub missed: Missed,
    /// The When row is unfolded into the picker: from the start for a new one, whose first
    /// question it is.
    pub when_open: bool,
    /// What a save that waits for a look into the app is for.
    pub waits: Option<Then>,
    /// It ran once from here.
    pub tried: bool,
    /// It was left with its page, or for an app's, and opened again.
    resumed: bool,
    /// Something was stored from here, so closing takes nothing back.
    pub stored: bool,
    /// What the request on the wire is for, and its fingerprint: only its own answer settles
    /// this dialog.
    pub saving: Option<Then>,
    pub sent: u64,
    /// The link took the answer to its last save with it.
    pub unanswered: bool,
    pub error: Option<(Field, String)>,
    /// What the host has at `revision`, to tell an edit from a look.
    opened: Option<Stored>,
    /// The host's next slots for the stored schedule. None while it is off and none are known.
    upcoming: Option<Vec<i64>>,
    /// A frame listed the routine, so one without it means it was deleted.
    listed: bool,
    /// When the dialog opened: a new interval counts from here, so a retry sends the same save.
    since: i64,
}

impl Draft {
    pub fn new(whose: Whose, now: i64) -> Draft {
        let mut draft = Draft {
            event: Event::new(whose.member().unwrap_or_default()),
            home: whose.clone(),
            whose,
            answers: None,
            by: None,
            routine: None,
            revision: 0,
            proposed: false,
            turns_on: true,
            fresh: true,
            enabled: false,
            name: TextEdit::default(),
            named: false,
            naming: false,
            sentence: None,
            from_app: false,
            app_waits: false,
            when_label: String::new(),
            when: When::default(),
            time: TextEdit::default(),
            dates: TextEdit::default(),
            every: TextEdit::default(),
            message: TextEdit::default(),
            missed: Missed::default(),
            when_open: true,
            waits: None,
            tried: false,
            resumed: false,
            stored: false,
            saving: None,
            sent: 0,
            unanswered: false,
            error: None,
            opened: None,
            upcoming: None,
            listed: false,
            since: now,
        };
        draft.show(with_moment(When::default(), now));
        draft
    }

    pub fn of(routine: &CrewRoutine, sentence: Option<String>, now: i64) -> Draft {
        let mut draft = Draft::new(routine.whose.clone(), now);
        draft.routine = Some(routine.id.clone());
        draft.turns_on = false;
        draft.fresh = false;
        draft.when_open = false;
        draft.listed = true;
        draft.sentence = sentence;
        draft.load(routine);
        draft
    }

    /// Take the stored routine as it stands.
    fn load(&mut self, routine: &CrewRoutine) {
        let stored = Stored::of(routine, self.since);
        self.slots(routine, self.opened.as_ref().is_some_and(|old| old.starts == stored.starts));
        self.stand(routine);
        self.revision = routine.revision;
        self.name.replace_text(&stored.name);
        self.named = true;
        self.message.replace_text(&stored.message);
        self.missed = stored.missed;
        self.answers.clone_from(&stored.answers);
        self.show_starts(&stored.starts, routine);
        self.opened = Some(stored);
    }

    /// Whether it is on and approved. Every frame says: a switch never raises the revision, and
    /// only newer hosts raise it for the first approval.
    fn stand(&mut self, routine: &CrewRoutine) {
        self.enabled = routine.enabled;
        self.proposed = routine.proposed;
        self.by.clone_from(&routine.proposed_by);
        // Only a proposal can go to somebody else.
        if !routine.proposed && self.whose != self.home {
            self.set_whose(self.home.clone());
            self.error = Some((Field::Form, stays(&self.home)));
        }
        // A one-time routine the host turned off when its moment came stays off when saved:
        // only "Pick a new time" sets out to turn it on again.
        if routine.proposed || (routine.enabled && routine.spent(self.since)) {
            self.turns_on = true;
        } else if routine.enabled {
            self.turns_on = false;
        }
    }

    /// The host lists slots only while a routine is on. Off with the `same` schedule, the ones
    /// it last sent still hold.
    fn slots(&mut self, routine: &CrewRoutine, same: bool) {
        if routine.enabled {
            self.upcoming = Some(routine.upcoming.clone());
        } else if !same {
            self.upcoming = None;
        }
    }

    fn show_starts(&mut self, starts: &Starts, routine: &CrewRoutine) {
        self.when_label = routine.when_label.clone();
        self.from_app = matches!(starts, Starts::App(_));
        match starts {
            Starts::Clock(when) => self.show(when.clone()),
            Starts::App(when) => self.event.load(when, &routine.when_label),
        }
        if self.from_app && self.when_open {
            self.event.picker.want();
        }
    }

    /// Start at a time, or when an app has something new.
    pub fn set_from_app(&mut self, on: bool) {
        self.from_app = on;
        self.waits = None;
        self.error = None;
        if on {
            self.event.picker.want();
        }
    }

    /// Fold or unfold the When row. What an app offers is asked for once it is on screen.
    pub fn toggle_when(&mut self) {
        self.when_open = !self.when_open;
        if self.when_open && self.from_app {
            self.event.picker.want();
        }
    }

    /// A save waits for what the app answers. Nothing here changes until then.
    pub fn looking(&self) -> bool {
        self.waits.is_some() && self.event.picker.saves
    }

    /// Open again where it was left, with the member's apps read anew.
    pub fn resume(&mut self) {
        self.when_open = true;
        self.waits = None;
        self.resumed = true;
        self.error = self.unanswered.then(|| (Field::Form, MAY_BE_SAVED.to_owned()));
        self.event.picker.resume();
    }

    /// It holds changes from before it was left, which a save now would send along.
    pub fn brings_back(&self) -> bool {
        self.resumed && self.filled()
    }

    /// Something here is not on the host: closing it would lose what a person put in.
    pub fn filled(&self) -> bool {
        !self.untouched() && !self.blank()
    }

    /// A new routine nobody has put anything in yet.
    fn blank(&self) -> bool {
        let new = Draft::new(self.home.clone(), self.since);
        self.routine.is_none()
            && self.name.text.is_empty()
            && self.message.text.is_empty()
            && self.missed == new.missed
            && self.whose == new.whose
            && self.answers == new.answers
            && self.picked() == new.picked()
            && self.event.picker.app.is_none()
            && self.event.between == new.event.between
            && self.event.every_ms == new.event.every_ms
    }

    /// Somebody else gets it: another teammate or a group.
    pub fn set_whose(&mut self, whose: Whose) {
        match &whose {
            Whose::Member(id) => {
                self.event.picker.set_member(id);
                if std::mem::take(&mut self.app_waits) {
                    self.set_from_app(true);
                }
            }
            // Apps belong to teammates, so what a group does starts at a time. That is asked for.
            Whose::Group(_) if self.from_app => {
                self.set_from_app(false);
                self.app_waits = true;
                self.when_open = true;
            }
            Whose::Group(_) => {}
        }
        if self.whose != whose {
            let stored = self.opened.as_ref().filter(|_| whose == self.home);
            self.answers = stored.and_then(|stored| stored.answers.clone());
        }
        self.whose = whose;
        self.error = None;
        self.tried = false;
    }

    /// Who answers in its group. None leaves it to the leader.
    pub fn set_answers(&mut self, answers: Option<String>) {
        self.answers = answers;
        self.tried = false;
        self.error.take_if(|(field, _)| *field == Field::Who);
    }

    fn nobody() -> Whose {
        Whose::Member(String::new())
    }

    /// Its teammate or its group is gone, and what it holds waits for whoever is picked next.
    pub(super) fn is_nobodys(&self) -> bool {
        self.whose == Self::nobody()
    }

    /// Its teammate is not on the crew any more, or its group is gone. What it holds waits as a new
    /// routine of nobody. Answers whose it was.
    pub(super) fn leave_home(&mut self) -> Whose {
        self.start_over();
        self.unanswered = false;
        self.answers = None;
        self.home = Self::nobody();
        std::mem::replace(&mut self.whose, Self::nobody())
    }

    /// Go on with what waited for nobody.
    pub(super) fn take_home(&mut self, whose: Whose) {
        self.home = whose.clone();
        self.set_whose(whose);
    }

    /// Say what is wrong where it is.
    pub fn refuse(&mut self, field: Field, why: String) {
        self.when_open |= matches!(field, Field::Source(_));
        self.naming |= field == Field::Name;
        let why = if field == Field::Who { NOBODY.to_owned() } else { why };
        self.error = Some(match field {
            Field::Source(part) => {
                self.event.picker.want();
                self.event.picker.refuse((part, why));
                (Field::Form, ABOVE.to_owned())
            }
            field => (field, why),
        });
    }

    fn show(&mut self, when: When) {
        self.time.replace_text(format!("{:02}:{:02}", when.hour, when.minute));
        self.dates.replace_text(when::dates_text(&when.dates));
        self.every.replace_text(when.every.to_string());
        self.when = when;
    }

    /// A frame about the routine this dialog is open on. Whether it is on or approved always
    /// follows the host. A newer revision replaces what nobody touched here, keeps what was
    /// typed, and says so, so the next press is about what is on screen.
    pub fn follow(&mut self, routine: &CrewRoutine) {
        self.listed = true;
        if routine.revision < self.revision {
            return;
        }
        self.stand(routine);
        if routine.revision == self.revision {
            self.slots(routine, true);
        } else if self.saving.is_none() {
            self.merge(routine);
        }
    }

    fn merge(&mut self, routine: &CrewRoutine) {
        self.waits = None;
        let Some(old) = self.opened.take() else { return self.load(routine) };
        let new = Stored::of(routine, self.since);
        self.slots(routine, old.starts == new.starts);
        let mut kept = false;
        let mut clashes: Vec<&'static str> = Vec::new();
        let starts = self.starts().ok();
        let started = starts.as_ref() != Some(&old.starts);
        let restarted = new.starts != old.starts && starts.as_ref() != Some(&new.starts);
        let mut start = vec![UNDER_WHEN];
        if started && let Starts::App(when) = &new.starts {
            let both = self.event.rebase(when, &routine.when_label, &user_timezone());
            if self.from_app {
                start = both;
            }
        }
        // Whether a part typed here stays, noting where it is when the host's changed as well.
        let mut keeps = |places: &[&'static str], typed: bool, changed: bool| {
            kept |= typed;
            if typed && changed {
                clashes.extend(places);
            }
            typed
        };
        if !keeps(&["in the name"], self.name.text != old.name, new.name != old.name && new.name != self.name.text) {
            self.name.replace_text(&new.name);
        }
        let typed = self.answers != old.answers;
        if !keeps(&["under “Who answers”"], typed, new.answers != old.answers && new.answers != self.answers) {
            self.answers.clone_from(&new.answers);
        }
        if !keeps(start.as_slice(), started, restarted) {
            self.show_starts(&new.starts, routine);
        }
        let typed = self.message.text != old.message;
        if !keeps(&["under “What”"], typed, new.message != old.message && new.message != self.message.text) {
            self.message.replace_text(&new.message);
        }
        let typed = self.missed != old.missed;
        if !keeps(&["under “If your computer is asleep”"], typed, new.missed != old.missed && new.missed != self.missed) {
            self.missed = new.missed;
        }
        self.revision = routine.revision;
        self.opened = Some(new);
        self.tried = false;
        let words = if !clashes.is_empty() {
            let then = if self.turns_on { "turn it on" } else { "save" };
            let places = name_list(&clashes);
            format!("Somebody changed this routine too. What you changed {places} is still here. Check it, then {then}.")
        } else if kept {
            "This routine just changed. The newest version is here with your edit in it. Check it, then try again."
                .to_owned()
        } else {
            CHANGED.to_owned()
        };
        self.error = Some((Field::Form, words));
    }

    /// The host refused a stale revision; the newer one is on its way.
    pub fn stale(&mut self) {
        self.error = Some((Field::Form, "This routine just changed. Getting the newest version…".to_owned()));
    }

    /// The request `tag` answers is this dialog's own.
    pub(super) fn waits_for(&self, tag: u64) -> bool {
        self.saving.is_some() && self.sent == tag
    }

    /// Whether `routine` is what a new form sent before the link dropped: for the same one, with the
    /// same name, words and start. Words changed here since then make it another routine, which waits.
    pub(super) fn landed_as(&self, routine: &CrewRoutine) -> bool {
        if !self.unanswered || self.routine.is_some() || self.saving.is_some() {
            return false;
        }
        let Ok(sent) = self.payload(Then::Try, &user_timezone(), i64::MIN) else { return false };
        let (field, id) = routine.whose.on_wire();
        sent[field] == id
            && sent["answers"].as_str() == routine.answers.as_deref()
            && sent["name"] == routine.name
            && sent["message"] == routine.message
            && within(&sent["when"], &routine.when)
    }

    /// The routine this dialog saved to try it out: what it holds is now what the host has.
    pub fn saved(&mut self, routine: &CrewRoutine) {
        self.routine = Some(routine.id.clone());
        self.home = routine.whose.clone();
        self.whose = routine.whose.clone();
        self.saving = None;
        self.unanswered = false;
        self.naming = false;
        self.error = None;
        self.resumed = false;
        self.stored = true;
        self.listed = false;
        self.load(routine);
    }

    /// A teammate's suggestion that nobody answered yet, so there is something to say no to.
    pub fn waits_for_an_answer(&self) -> bool {
        self.proposed && self.routine.is_some()
    }

    /// The host no longer lists the routine a frame listed before.
    pub fn deleted(&self) -> bool {
        self.routine.is_some() && self.listed && self.saving.is_none()
    }

    /// Its routine was deleted: what is on screen can still be turned on, as a new one.
    pub fn start_over(&mut self) {
        self.routine = None;
        self.revision = 0;
        self.opened = None;
        self.upcoming = None;
        self.proposed = false;
        self.enabled = false;
        self.turns_on = true;
        self.fresh = true;
        self.when_open = true;
        self.waits = None;
        if self.from_app {
            self.event.picker.want();
        }
        self.tried = false;
        self.stored = false;
        self.sentence = None;
        self.saving = None;
        let words = "This routine was deleted. What it said is still here: turn it on to keep it as a new routine.";
        self.error = Some((Field::Form, words.to_owned()));
    }

    /// The picker with the text fields read into it.
    pub fn picked(&self) -> Result<When, &'static str> {
        let mut out = self.when.clone();
        match out.repeat {
            Repeat::Day | Repeat::Weekdays | Repeat::Week | Repeat::Month => {
                (out.hour, out.minute) =
                    when::parse_time(&self.time.text).ok_or("Enter a time like 08:00.")?;
            }
            Repeat::Every => {
                out.every = self
                    .every
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Enter a number above 0.")?;
            }
            Repeat::Once | Repeat::Custom => {}
        }
        if out.repeat == Repeat::Month {
            out.dates = when::parse_dates(&self.dates.text).ok_or("Enter at least one date, like 1, 15.")?;
        }
        Ok(out)
    }

    /// What starts it, read from the side on screen.
    fn starts(&self) -> Result<Starts, (Field, String)> {
        if !self.from_app {
            return self.picked().map(Starts::Clock).map_err(|why| (Field::When, why.to_owned()));
        }
        self.event.when(&user_timezone()).map(Starts::App).map_err(|missing| match missing {
            Missing::Source((part, why)) => (Field::Source(part), why),
            Missing::Hours(why) => (Field::When, why),
        })
    }

    /// Approved, and off at the host: nothing starts it, whatever its schedule says.
    pub fn off(&self) -> bool {
        self.routine.is_some() && !self.proposed && !self.enabled
    }

    /// Whether somebody else can be picked: nobody has turned the routine on yet.
    pub fn can_move(&self) -> bool {
        self.routine.is_none() || self.proposed
    }

    /// Whose proposal it is, while nobody has turned it on. Picking somebody else here does not
    /// change that until it is saved.
    pub fn proposal_of(&self) -> Option<&Whose> {
        (self.routine.is_some() && self.proposed).then_some(&self.home)
    }

    /// The proposal that a save for somebody else takes the place of. The host never moves a
    /// routine, so that save makes a new one.
    pub fn replaces(&self) -> Option<&String> {
        self.routine.as_ref().filter(|_| self.whose != self.home)
    }

    /// Nothing differs from what the host has.
    pub fn untouched(&self) -> bool {
        let Some(stored) = &self.opened else { return false };
        self.replaces().is_none()
            && self.name.text == stored.name
            && self.message.text == stored.message
            && self.missed == stored.missed
            && self.answers == stored.answers
            && self.starts().is_ok_and(|starts| starts == stored.starts)
    }

    /// The slots ahead of the schedule on screen, or None where nobody here can count them.
    pub fn next(&self, now: i64) -> Option<Vec<i64>> {
        // What an app brings has no next time to show.
        if self.from_app {
            return None;
        }
        let picked = self.picked().ok()?;
        match picked.repeat {
            Repeat::Once => None,
            Repeat::Every => Some(picked.next_every(self.since, now, 2)),
            _ if self.opened.as_ref().is_none_or(|stored| stored.starts != Starts::Clock(picked.clone())) => {
                // The host has not seen this one: its days are counted here, on this device's clock.
                let device = device_timezone()?;
                let ahead = picked.other_zone(&device).is_none().then(|| local_time::slots(&picked, now, 2))?;
                (!ahead.is_empty()).then_some(ahead)
            }
            _ => {
                let listed = self.upcoming.as_ref()?;
                let shown = if picked.repeat == Repeat::Custom { 3 } else { 2 };
                let ahead: Vec<i64> = listed.iter().copied().filter(|at| *at > now).take(shown).collect();
                // Slots that have all passed since the host listed them say nothing about the next.
                (listed.is_empty() || !ahead.is_empty()).then_some(ahead)
            }
        }
    }

    /// Keep the message within the host's cap, and a name nobody typed in step with it.
    pub fn message_changed(&mut self) {
        let clipped = clip_bytes(&self.message.text, MAX_MESSAGE_BYTES);
        if clipped.len() != self.message.text.len() {
            let clipped = clipped.to_owned();
            self.message.amend_text(clipped);
        }
        if !self.named {
            self.name.replace_text(name_from(&self.message.text));
        }
    }

    /// A person typed in the name: one line, within the host's cap.
    pub fn name_changed(&mut self) {
        self.named = true;
        let fits: String = self
            .name
            .text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_NAME_CHARS)
            .collect();
        if fits != self.name.text {
            self.name.amend_text(fits);
        }
    }

    /// The `crew_routine_save` payload, or the field to fix first. `enabled` is sent only when
    /// this press decides it: left out, the host keeps what it has.
    pub fn payload(&self, then: Then, zone: &str, now: i64) -> Result<Value, (Field, String)> {
        let stored = self.routine.as_ref().filter(|_| self.replaces().is_none());
        let enabled = match (stored, then) {
            (None, _) => Some(then == Then::Close),
            (Some(_), Then::Close) if self.turns_on => Some(true),
            _ => None,
        };
        // The host takes a moment that has passed for a routine that stays off.
        let runs = enabled.unwrap_or(self.enabled && !self.proposed);
        let now = if runs { now } else { i64::MIN };
        // What only a person can say comes first: a look into an app may have to follow.
        let message = self.message.text.trim();
        if message.is_empty() {
            return Err((Field::What, "Say what to do.".to_owned()));
        }
        let name = if self.named { self.name.text.trim().to_owned() } else { name_from(message) };
        if name.is_empty() {
            return Err((Field::Name, "Give it a name.".to_owned()));
        }
        let when = match self.starts()? {
            Starts::Clock(picked) => {
                picked.compile(zone, now, self.since).map_err(|error| (Field::When, error.to_owned()))?
            }
            Starts::App(when) => when,
        };
        let mut out = json!({
            "name": name,
            "message": message,
            "when": when,
            "missed": self.missed.wire(),
        });
        let (field, id) = self.whose.on_wire();
        out[field] = json!(id);
        if let Some(answers) = &self.answers {
            out["answers"] = json!(answers);
        }
        if let Some(enabled) = enabled {
            out["enabled"] = json!(enabled);
        }
        if let Some(id) = stored {
            out["routineId"] = json!(id);
            out["baseRevision"] = json!(self.revision);
        }
        Ok(out)
    }
}
