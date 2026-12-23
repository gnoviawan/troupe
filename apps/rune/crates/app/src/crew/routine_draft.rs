//! What the routine dialog holds while a person checks or writes a routine: the picker, the
//! text fields it reads from, and the payload it saves.

use model::crew_routine_when::{self as when, Repeat, When};
use model::crew_routines::{CrewRoutine, MAX_MESSAGE_BYTES, MAX_NAME_CHARS, Missed, clip_bytes, name_from};
use rune::TextEdit;
use serde_json::{Value, json};

use super::routines::Then;

/// Where an error is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    When,
    What,
    /// Above the buttons.
    Form,
}

impl Field {
    /// The field a host validation message is about.
    pub fn of_issue(message: &str) -> Field {
        let message = message.to_lowercase();
        let about = |words: &[&str]| words.iter().any(|word| message.contains(word));
        if about(&["schedule", "cron", "timezone", "every_ms", "when", "trigger"]) {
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

/// What the dialog says when the host's routine changed under it.
pub(super) const CHANGED: &str = "This routine just changed. This is the newest version. Check it, then try again.";

/// What it says when the proposal it was moving to another member was approved meanwhile.
const STAYS: &str = "This routine was just approved, so it stays with its teammate. Check it, then try again.";

/// The parts of a routine a person can change here, as the host has them.
struct Stored {
    when: When,
    name: String,
    message: String,
    missed: Missed,
}

impl Stored {
    fn of(routine: &CrewRoutine, since: i64) -> Stored {
        Stored {
            when: with_moment(When::parse(&routine.when), since),
            name: routine.name.clone(),
            message: routine.message.clone(),
            missed: routine.missed,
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

pub(crate) struct Draft {
    pub member: String,
    /// The member the host has the routine under.
    home: String,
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
    /// The sentence this device sent the member and got this routine for, to quote.
    pub sentence: Option<String>,
    /// Started by something arriving: the picker does not apply.
    pub event: bool,
    /// The host's words for a schedule the picker cannot say.
    pub when_label: String,
    pub when: When,
    pub time: TextEdit,
    pub dates: TextEdit,
    pub every: TextEdit,
    pub message: TextEdit,
    pub missed: Missed,
    /// The When row is unfolded into the picker.
    pub when_open: bool,
    /// It ran once from here.
    pub tried: bool,
    /// Something was stored from here, so closing takes nothing back.
    pub stored: bool,
    /// What the request on the wire is for, and its fingerprint: only its own answer settles
    /// this dialog.
    pub saving: Option<Then>,
    pub sent: u64,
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
    pub fn new(member: &str, now: i64) -> Draft {
        let mut draft = Draft {
            member: member.to_owned(),
            home: member.to_owned(),
            routine: None,
            revision: 0,
            proposed: false,
            turns_on: true,
            fresh: true,
            enabled: false,
            name: TextEdit::default(),
            named: false,
            sentence: None,
            event: false,
            when_label: String::new(),
            when: When::default(),
            time: TextEdit::default(),
            dates: TextEdit::default(),
            every: TextEdit::default(),
            message: TextEdit::default(),
            missed: Missed::default(),
            when_open: false,
            tried: false,
            stored: false,
            saving: None,
            sent: 0,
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
        let mut draft = Draft::new(&routine.member_id, now);
        draft.routine = Some(routine.id.clone());
        draft.turns_on = false;
        draft.fresh = false;
        draft.listed = true;
        draft.sentence = sentence;
        draft.load(routine);
        draft
    }

    /// Take the stored routine as it stands.
    fn load(&mut self, routine: &CrewRoutine) {
        let stored = Stored::of(routine, self.since);
        self.slots(routine, self.opened.as_ref().is_some_and(|old| old.when == stored.when));
        self.stand(routine);
        self.revision = routine.revision;
        self.event = routine.is_event();
        self.when_label = routine.when_label.clone();
        self.name = TextEdit::new(&stored.name);
        self.named = true;
        self.message = TextEdit::new(&stored.message);
        self.missed = stored.missed;
        self.show(stored.when.clone());
        self.opened = Some(stored);
    }

    /// Whether it is on and approved. Every frame says: a switch never raises the revision, and
    /// only newer hosts raise it for the first approval.
    fn stand(&mut self, routine: &CrewRoutine) {
        self.enabled = routine.enabled;
        self.proposed = routine.proposed;
        // Only a proposal can go to another member.
        if !routine.proposed && self.member != self.home {
            self.member.clone_from(&self.home);
            self.error = Some((Field::Form, STAYS.to_owned()));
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

    fn show(&mut self, when: When) {
        self.time = TextEdit::new(&format!("{:02}:{:02}", when.hour, when.minute));
        self.dates = TextEdit::new(&when::dates_text(&when.dates));
        self.every = TextEdit::new(&when.every.to_string());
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
        let Some(old) = self.opened.take() else { return self.load(routine) };
        let new = Stored::of(routine, self.since);
        self.slots(routine, old.when == new.when);
        let mut kept = false;
        let mut clashes = Vec::new();
        // Whether a part typed here stays, noting it when the host's changed as well.
        let mut keeps = |name: &'static str, typed: bool, changed: bool| {
            kept |= typed;
            if typed && changed {
                clashes.push(name);
            }
            typed
        };
        if !keeps("name", self.name.text != old.name, new.name != old.name && new.name != self.name.text) {
            self.name = TextEdit::new(&new.name);
        }
        let picked = self.picked().ok();
        let typed = picked.as_ref() != Some(&old.when);
        if !keeps("time", typed, new.when != old.when && picked.as_ref() != Some(&new.when)) {
            self.event = routine.is_event();
            self.when_label = routine.when_label.clone();
            self.show(new.when.clone());
        }
        let typed = self.message.text != old.message;
        if !keeps("message", typed, new.message != old.message && new.message != self.message.text) {
            self.message = TextEdit::new(&new.message);
        }
        let typed = self.missed != old.missed;
        if !keeps("asleep setting", typed, new.missed != old.missed && new.missed != self.missed) {
            self.missed = new.missed;
        }
        self.revision = routine.revision;
        self.opened = Some(new);
        self.tried = false;
        let words = if !clashes.is_empty() {
            format!(
                "This routine just changed, and so did the same {} here. Yours is still here. Check it, then try again.",
                clashes.join(", ")
            )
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

    /// The routine this dialog saved to try it out: what it holds is now what the host has.
    pub fn saved(&mut self, routine: &CrewRoutine) {
        self.routine = Some(routine.id.clone());
        self.home = routine.member_id.clone();
        self.member = routine.member_id.clone();
        self.saving = None;
        self.error = None;
        self.stored = true;
        self.listed = false;
        self.load(routine);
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

    /// Approved, and off at the host: nothing starts it, whatever its schedule says.
    pub fn off(&self) -> bool {
        self.routine.is_some() && !self.proposed && !self.enabled
    }

    /// Whether another member can be picked: nobody has turned the routine on yet.
    pub fn can_move(&self) -> bool {
        self.routine.is_none() || self.proposed
    }

    /// The proposal that a save for another member takes the place of. The host never moves a
    /// routine between members, so that save makes a new one.
    pub fn replaces(&self) -> Option<&String> {
        self.routine.as_ref().filter(|_| self.member != self.home)
    }

    /// Nothing differs from what the host has.
    pub fn untouched(&self) -> bool {
        let Some(stored) = &self.opened else { return false };
        self.replaces().is_none()
            && self.name.text == stored.name
            && self.message.text == stored.message
            && self.missed == stored.missed
            && self.picked().is_ok_and(|picked| picked == stored.when)
    }

    /// The slots ahead of the schedule on screen, or None where only the host could count them.
    pub fn next(&self, now: i64) -> Option<Vec<i64>> {
        let picked = self.picked().ok()?;
        match picked.repeat {
            Repeat::Once => None,
            Repeat::Every => Some(picked.next_every(self.since, now, 2)),
            _ => {
                self.opened.as_ref().filter(|stored| stored.when == picked)?;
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
            self.name = TextEdit::new(&name_from(&self.message.text));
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
        let when = self
            .picked()
            .and_then(|picked| picked.compile(zone, now, self.since))
            .map_err(|error| (Field::When, error.to_owned()))?;
        let message = self.message.text.trim();
        if message.is_empty() {
            return Err((Field::What, "Say what to do.".to_owned()));
        }
        let name = if self.named { self.name.text.trim().to_owned() } else { name_from(message) };
        if name.is_empty() {
            return Err((Field::Name, "Give it a name.".to_owned()));
        }
        let mut out = json!({
            "memberId": self.member,
            "name": name,
            "message": message,
            "when": when,
            "missed": self.missed.wire(),
        });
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
