//! What the reader did in one card, and what a button of it asks of the app.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use openui_lang::runtime::Effect;
use openui_lang::{Map, Plan, Value};
use rune::TextEdit;

use super::Page;
use super::calls::{CardCall, Calls};

/// Where a control keeps its value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    /// The program's `$name`, which other parts of the card read.
    State(String),
    /// Its own, by the control's place in the card. Only its form sends it.
    Own(String),
}

/// How a text field's words stand for its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Text,
    /// A number, or null for anything that is not one.
    Number,
}

impl Typed {
    pub(super) fn value(self, words: &str) -> Value {
        match self {
            Typed::Text => Value::Str(words.to_owned()),
            Typed::Number => words.trim().parse().ok().filter(|n: &f64| n.is_finite()).map_or(Value::Null, Value::Num),
        }
    }
}

/// What the reader did in one card: the open item of each tab strip and accordion they touched,
/// by widget, the values they entered, and the panel that is open. What they left alone is absent
/// and draws its default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardView {
    picks: BTreeMap<String, Option<usize>>,
    pub(super) state: Arc<Map>,
    own: BTreeMap<String, Value>,
    /// Each text field's words, and the card's value they stand for. The words run ahead of it from a
    /// key press until [`CardView::typed`].
    texts: BTreeMap<Slot, (TextEdit, Value)>,
    float: Option<Float>,
    /// The program whose dialog is open over the page.
    dialog: Option<String>,
    /// The notices a press showed, by the `$name` that shows them, and when each hides.
    notices: BTreeMap<String, Option<f64>>,
    /// The countdowns that run, with the clock time of their next second (None until the first
    /// [`CardView::tick`]) and what they hold.
    counts: BTreeMap<Slot, (Option<f64>, f64)>,
    /// The forms whose send found something wrong: their fields say what.
    tried: BTreeSet<String>,
    /// What its tools answered. Behind an `Arc`, as an app copies its views on every build.
    calls: Arc<Calls>,
    /// Counts the changes to everything but `picks`, which stand in for it in the hash.
    changes: u64,
}

impl Hash for CardView {
    fn hash<H: Hasher>(&self, into: &mut H) {
        self.picks.hash(into);
        self.changes.hash(into);
    }
}

/// The one panel a card holds open over the page, and the program that draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Float {
    pub widget: String,
    pub program: String,
}

/// One thing the reader did in a card that changes only that card.
#[derive(Clone, Debug, PartialEq)]
pub enum CardEdit {
    /// Opened `item` of a tab strip or accordion, or closed the open one (`None`).
    Open { widget: String, item: Option<usize> },
    /// Moved or picked in a control.
    Write { slot: Slot, value: Value },
    /// Opened a list, a calendar or a popover, or closed the open one.
    Float(Option<Float>),
    /// Closed whatever is over the page, as when its chat is left.
    Away,
    /// Started a countdown at `from` seconds, or stopped it.
    Count { slot: Slot, from: Option<f64> },
    /// Pressed a button that sends the form of this name while a field of it is wrong.
    Tried(String),
    /// Lets the read of this statement, which failed, be asked again.
    Retry(String),
}

/// A press on a button of `program`: its steps, or without any, sending `label`.
#[derive(Clone, Debug, PartialEq)]
pub struct CardRun {
    pub card: String,
    pub program: String,
    pub plan: Option<Plan>,
    pub label: String,
    /// What the fields of the button's form hold, by label, which go with a message it sends.
    pub entries: Vec<(String, String)>,
    /// Whether a message waits until every field of the form is right.
    pub checks: bool,
}

/// What a press asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum CardAsk {
    /// Send this to the agent as the reader's message.
    Send(String),
    OpenUrl(String),
    /// Call this tool, then [`CardView::answer`]. Unless the reader `allowed` it, only when the tool
    /// changes nothing.
    Call { call: CardCall, allowed: bool },
    Copy(String),
}

impl CardView {
    /// The open item of `widget`, or `default` until the reader picks one.
    pub(super) fn pick(&self, widget: &str, default: Option<usize>) -> Option<usize> {
        self.picks.get(widget).copied().unwrap_or(default)
    }

    /// What the reader entered in `slot`, or None while they left it alone.
    pub(super) fn entered(&self, slot: &Slot) -> Option<&Value> {
        match slot {
            Slot::State(name) => self.state.get(name),
            Slot::Own(place) => self.own.get(place),
        }
    }

    /// The caret and words of the text field at `slot`, while they stand for `value`.
    pub(super) fn typing(&self, slot: &Slot, value: &Value) -> Option<&TextEdit> {
        self.texts.get(slot).filter(|(_, stands)| stands == value).map(|(edit, _)| edit)
    }

    /// The text field at `slot`, to type in. `start` is what it drew while nothing was entered.
    /// Rune asks for it again after a key press and before it says the words changed, so only a
    /// value that changed elsewhere replaces them.
    pub fn text(&mut self, slot: &Slot, start: &Value) -> &mut TextEdit {
        self.changes += 1;
        let value = self.entered(slot).unwrap_or(start).clone();
        let (edit, stands) = self.texts.entry(slot.clone()).or_insert_with(|| (TextEdit::new(&super::draw::words(&value)), value.clone()));
        if *stands != value {
            edit.replace_text(super::draw::words(&value));
            *stands = value;
        }
        edit
    }

    /// Takes what was typed at `slot` as its value.
    pub fn typed(&mut self, slot: &Slot, typed: Typed) {
        let Some((edit, stands)) = self.texts.get_mut(slot) else { return };
        let value = typed.value(&edit.text);
        if *stands != value {
            stands.clone_from(&value);
            self.apply(CardEdit::Write { slot: slot.clone(), value });
        }
    }

    pub(super) fn counts(&self, slot: &Slot) -> bool {
        self.counts.contains_key(slot)
    }

    /// Moves this card's countdowns to `now`, in seconds of the app's clock, and hides the notices
    /// that have been read. Whether anything changed, and when it next does; None once nothing will.
    pub fn tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut moved = Vec::new();
        self.counts.retain(|slot, (next, left)| {
            let due = next.get_or_insert(now + 1.0);
            if now < *due {
                return true;
            }
            let passed = (now - *due).floor() + 1.0;
            *due += passed;
            *left = (*left - passed).max(0.0);
            moved.push((slot.clone(), *left));
            *left > 0.0
        });
        let mut hidden = Vec::new();
        self.notices.retain(|name, due| {
            let stays = now < *due.get_or_insert(now + NOTICE);
            if !stays {
                hidden.push(name.clone());
            }
            stays
        });
        let changed = !moved.is_empty() || !hidden.is_empty();
        for (slot, left) in moved {
            self.apply(CardEdit::Write { slot, value: Value::Num(left) });
        }
        for name in hidden {
            self.apply(CardEdit::Write { slot: Slot::State(name), value: Value::Bool(false) });
        }
        // Asked first, as this runs each frame and `calls_mut` may copy.
        let (again, next) = if self.calls.repeats() { self.calls_mut().tick(now) } else { (false, None) };
        if again {
            self.changes += 1;
        }
        let due = self.notices.values().copied().flatten().chain(next);
        (changed | again, self.counts.values().filter_map(|(next, _)| *next).chain(due).reduce(f64::min))
    }

    /// The program that draws what is open over the page, if anything is.
    pub fn over(&self) -> Option<&str> {
        self.float.as_ref().map(|float| float.program.as_str()).or(self.dialog.as_deref())
    }

    /// The panel that is open over the page.
    pub(super) fn float(&self) -> Option<&Float> {
        self.float.as_ref()
    }

    pub(super) fn tried(&self, form: &str) -> bool {
        self.tried.contains(form)
    }

    /// Whether the reader changed anything in the card, rather than only drew it.
    pub(super) fn touched(&self) -> bool {
        self.changes > 0
    }

    pub fn apply(&mut self, edit: CardEdit) {
        match edit {
            CardEdit::Open { widget, item } => {
                self.picks.insert(widget, item);
                return;
            }
            CardEdit::Write { slot, value } => {
                if self.entered(&slot) == Some(&value) {
                    return;
                }
                match slot {
                    Slot::State(name) => drop(Arc::make_mut(&mut self.state).insert(name, value)),
                    Slot::Own(place) => drop(self.own.insert(place, value)),
                }
            }
            CardEdit::Float(float) => self.float = float,
            CardEdit::Away => (self.float, self.dialog) = (None, None),
            CardEdit::Count { slot, from: Some(left) } => drop(self.counts.insert(slot, (None, left))),
            CardEdit::Count { slot, from: None } => drop(self.counts.remove(&slot)),
            CardEdit::Tried(form) => drop(self.tried.insert(form)),
            CardEdit::Retry(statement) => self.retry(&statement),
        }
        self.changes += 1;
    }

    pub(super) fn calls(&self) -> &Calls {
        &self.calls
    }

    pub(super) fn calls_mut(&mut self) -> &mut Calls {
        Arc::make_mut(&mut self.calls)
    }

    pub(super) fn changed(&mut self) {
        self.changes += 1;
    }

    /// Keeps what a press left in `page`: its state, its dialog and its notices.
    pub(super) fn settled(&mut self, page: &Page, program: String) {
        self.state = Arc::new(page.runtime.store().changed());
        let (dialog, notices) = page.showing();
        self.dialog = dialog.then_some(program);
        self.notices.retain(|name, _| notices.contains(name));
        for name in notices {
            self.notices.entry(name).or_insert(None);
        }
        self.changes += 1;
    }
}

/// How long a notice stays, in seconds.
const NOTICE: f64 = 3.0;

/// The library's action that puts text on the clipboard.
pub(super) const COPY: &str = "CopyToClipboard";

pub(super) fn ask(effect: Effect, entries: &[(String, String)]) -> Option<CardAsk> {
    let Effect::Event(event) = effect else { return None };
    let param = |name: &str| event.params.get(name).map(super::draw::words).filter(|w| !w.is_empty());
    match event.kind.as_str() {
        "continue_conversation" => {
            let mut message = event.message;
            for (label, value) in entries {
                message += &format!("\n- {label}: {value}");
            }
            if let Some(context) = event.params.get("context").filter(|c| !matches!(c, Value::Null)) {
                let context = param("context").unwrap_or_else(|| context.to_json().to_string());
                message += &format!("\n\n{context}");
            }
            Some(CardAsk::Send(message))
        }
        "open_url" => param("url").filter(|url| super::is_web(url)).map(CardAsk::OpenUrl),
        COPY => param("text").map(CardAsk::Copy),
        _ => None,
    }
}
