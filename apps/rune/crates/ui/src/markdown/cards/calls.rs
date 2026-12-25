//! What a card's program asks of the project's tools. A `Query` reads by itself once its reply is
//! written; a `Mutation` runs when a button is pressed. The card asks the app, which calls the
//! tool and answers with a [`CardReply`]. A tool that can change things comes back as
//! [`CardReply::Asks`] without having run, and the card shows the reader what it wants to do. That
//! panel is the app's own, under the card, where no program can draw.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use openui_lang::runtime::{Effect, Runtime, SavedRead};
use openui_lang::{Plan, Step, Value};
use rune::{El, col, icon, row, text};
use theme::icons as i;

use super::draw::Pen;
use super::view::{CardAsk, CardRun, CardView};
use super::{CardEdit, Page};
use crate::base::button::{Button, ButtonSize, ButtonVariant};
use crate::pointer;
use crate::type_::{MONO_XS, TEXT_SM_MEDIUM, TEXT_XS, floored};

/// One call of a tool, for the statement of the program that names it.
#[derive(Clone, Debug, PartialEq)]
pub struct CardCall {
    pub card: String,
    pub program: String,
    pub statement: String,
    pub tool: String,
    pub args: serde_json::Value,
    /// Whether a press asked for it, rather than the card's own reading.
    pub mutation: bool,
}

impl CardCall {
    /// Whether both ask the same of the same tool.
    #[must_use]
    pub fn same(&self, other: &CardCall) -> bool {
        (&self.statement, &self.tool, &self.args) == (&other.statement, &other.tool, &other.args)
    }
}

/// How a call ended.
#[derive(Clone, Debug, PartialEq)]
pub enum CardReply {
    Done(serde_json::Value),
    /// The tool can change things, so it waits for the reader's word.
    Asks,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Read {
    call: CardCall,
    value: Value,
}

#[derive(Clone, Debug, PartialEq)]
enum Write {
    Runs,
    Done(Value),
    Failed(String),
}

/// Every call of one card so far, by statement.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Calls {
    reads: BTreeMap<String, Arc<Read>>,
    writes: BTreeMap<String, Write>,
    /// The calls that wait for the reader (None) or failed, and why.
    stopped: BTreeMap<String, (CardCall, Option<String>)>,
    /// Reads to do again although nothing they ask changed.
    stale: BTreeSet<String>,
    /// What is left of a press once this statement's tool has run.
    rest: BTreeMap<String, CardRun>,
    /// The reads that had to be allowed, so they never run again by themselves.
    guarded: BTreeSet<String>,
    /// The reads that repeat: when each is next due (None until the first tick after its answer),
    /// and how many seconds apart.
    refresh: BTreeMap<String, (Option<f64>, f64)>,
}

/// The shortest time between two readings, in seconds.
const MIN_REFRESH: f64 = 10.0;

/// No program needs more steps to settle than this.
const MAX_STEPS: usize = 256;

fn run_step(statement: &str) -> Plan {
    Plan { steps: vec![Step::Run { statement: statement.to_owned(), mutation: true }] }
}

impl Calls {
    /// What was read, for a program that is only drawn.
    pub(super) fn saved<Kept: FromIterator<(String, SavedRead)>>(&self) -> Kept {
        let kept = |(name, read): (&String, &Arc<Read>)| (name.clone(), SavedRead { args: Value::from_json(&read.call.args), at_ms: 0, value: read.value.clone() });
        self.reads.iter().map(kept).collect()
    }

    /// Brings `runtime`, whose program is set, to where the calls left it. The reads it still
    /// needs.
    pub(super) fn replay(&self, runtime: &mut Runtime, card: &str, program: &str) -> Vec<CardCall> {
        for (statement, write) in &self.writes {
            for effect in runtime.act("", None, Some(&run_step(statement))) {
                let Effect::Fetch { id, mutation: true, .. } = effect else { continue };
                let result = match write {
                    Write::Runs => continue,
                    Write::Done(value) => Ok(value.clone()),
                    Write::Failed(why) => Err(openui_lang::runtime::ToolError::Failed(why.clone())),
                };
                let _ = runtime.deliver(id, result, 0);
            }
        }
        let mut queue = VecDeque::from(runtime.stream_ended());
        let mut needed = Vec::new();
        for _ in 0..MAX_STEPS {
            let Some(effect) = queue.pop_front() else { break };
            let Effect::Fetch { id, statement, tool, args, mutation: false } = effect else { continue };
            let call = CardCall { card: card.to_owned(), program: program.to_owned(), statement, tool, args: args.to_json(), mutation: false };
            let read = self.reads.get(&call.statement).filter(|read| read.call.same(&call));
            if let Some(read) = read {
                queue.extend(runtime.deliver(id, Ok(read.value.clone()), 0));
            }
            if read.is_none() || self.stale.contains(&call.statement) {
                needed.push(call);
            }
        }
        // One that waits for the reader, or failed, is not asked again until its question changes.
        needed.retain(|call| self.stopped.get(&call.statement).is_none_or(|(held, _)| !held.same(call)));
        needed
    }

    /// Whether any read repeats.
    pub(super) fn repeats(&self) -> bool {
        !self.refresh.is_empty()
    }

    /// Marks the reads that are due again. Whether any is, and when the next will be. Each counts
    /// from its last answer, so a card nobody sees stops reading.
    pub(super) fn tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let before = self.refresh.len();
        let stale = &mut self.stale;
        self.refresh.retain(|name, (due, every)| {
            let waits = now < *due.get_or_insert(now + *every);
            if !waits {
                stale.insert(name.clone());
            }
            waits
        });
        (self.refresh.len() < before, self.refresh.values().filter_map(|(due, _)| *due).reduce(f64::min))
    }
}

/// How many seconds apart the program of `runtime`, answered at time 0, reads `statement` again.
fn every(runtime: &mut Runtime, statement: &str) -> Option<f64> {
    let mut at = 0;
    for _ in 0..MAX_STEPS {
        let effects = runtime.tick(at);
        if effects.iter().any(|effect| matches!(effect, Effect::Fetch { statement: due, .. } if due == statement)) {
            return Some((at as f64 / 1000.0).max(MIN_REFRESH));
        }
        at = effects.iter().find_map(|effect| if let Effect::Wake { at_ms } = effect { Some(*at_ms) } else { None })?;
    }
    None
}

impl CardView {
    /// Runs a button's steps up to the first tool it calls: `$state` changes here, the rest is for
    /// the app.
    pub fn run(&mut self, mut run: CardRun) -> Vec<CardAsk> {
        let mut page = Page::open(&run.program, &run.card, self, true);
        let effects = page.runtime.act(&run.label, None, run.plan.as_ref());
        let mut asks: Vec<CardAsk> = Vec::new();
        for effect in effects {
            match effect {
                Effect::Fetch { statement, tool, args, mutation: true, .. } => {
                    let call = CardCall { card: run.card.clone(), program: run.program.clone(), statement, tool, args: args.to_json(), mutation: true };
                    asks.push(CardAsk::Call { call, allowed: false });
                }
                effect => asks.extend(super::view::ask(effect, &run.entries)),
            }
        }
        let calls = self.calls_mut();
        let steps = run.plan.as_mut().map(|plan| std::mem::take(&mut plan.steps)).unwrap_or_default();
        let mut steps = steps.into_iter();
        for step in steps.by_ref() {
            match step {
                Step::Run { statement, mutation: false } => {
                    calls.stopped.remove(&statement);
                    calls.stale.insert(statement);
                }
                Step::Run { statement, mutation: true } => {
                    let started = asks.iter().any(|ask| matches!(ask, CardAsk::Call { call, .. } if call.statement == statement));
                    if started {
                        calls.stopped.remove(&statement);
                        calls.writes.insert(statement.clone(), Write::Runs);
                        run.plan = Some(Plan { steps: steps.collect() });
                        calls.rest.insert(statement, run.clone());
                    }
                    break;
                }
                _ => {}
            }
        }
        self.settled(&page, run.program);
        asks
    }

    /// Takes the answer to `call`. What the steps that waited for it ask of the app.
    pub fn answer(&mut self, call: CardCall, reply: CardReply) -> Vec<CardAsk> {
        // The arguments of a read can change while it is out. Its answer is then to an old question.
        if !call.mutation && !Page::open(&call.program, &call.card, self, true).needed.iter().any(|now| now.same(&call)) {
            return Vec::new();
        }
        self.changed();
        let calls = self.calls_mut();
        let name = call.statement.clone();
        calls.stale.remove(&name);
        calls.stopped.remove(&name);
        if !call.mutation {
            calls.refresh.remove(&name);
            match reply {
                CardReply::Done(value) => {
                    let (program, card) = (call.program.clone(), call.card.clone());
                    calls.reads.insert(name.clone(), Arc::new(Read { value: Value::from_json(&value), call }));
                    if !calls.guarded.contains(&name) && let Some(every) = every(&mut Page::open(&program, &card, self, true).runtime, &name) {
                        self.calls_mut().refresh.insert(name, (None, every));
                    }
                }
                CardReply::Asks => {
                    calls.guarded.insert(name.clone());
                    calls.stopped.insert(name, (call, None));
                }
                CardReply::Failed(why) => drop(calls.stopped.insert(name, (call, Some(why)))),
            }
            return Vec::new();
        }
        match reply {
            CardReply::Done(value) => {
                calls.writes.insert(name.clone(), Write::Done(Value::from_json(&value)));
                match calls.rest.remove(&name) {
                    Some(rest) if rest.plan.as_ref().is_some_and(|plan| !plan.steps.is_empty()) => self.run(rest),
                    _ => Vec::new(),
                }
            }
            CardReply::Asks => {
                calls.stopped.insert(name, (call, None));
                Vec::new()
            }
            CardReply::Failed(why) => {
                calls.rest.remove(&name);
                calls.writes.insert(name.clone(), Write::Failed(why.clone()));
                calls.stopped.insert(name, (call, Some(why)));
                Vec::new()
            }
        }
    }

    /// The reader's word on `shown`, the call they read: the call, to run, when they allow it.
    /// Nothing when another call has taken its place since.
    pub fn decide(&mut self, shown: &CardCall, allow: bool) -> Option<CardCall> {
        let calls = self.calls_mut();
        calls.stopped.get(&shown.statement).filter(|(held, why)| why.is_none() && held == shown)?;
        let (call, _) = calls.stopped.remove(&shown.statement)?;
        if allow {
            self.changed();
            return Some(call);
        }
        let _ = self.answer(call, CardReply::Failed(DECLINED.to_owned()));
        None
    }

    /// Lets a read that failed be asked again.
    pub(super) fn retry(&mut self, statement: &str) {
        let calls = self.calls_mut();
        calls.stopped.remove(statement);
        calls.stale.insert(statement.to_owned());
    }
}

/// How `tool` reads to a person: `mcp__github__list_issues` is "list_issues on github".
fn spoken(tool: &str) -> String {
    let named = tool.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).or_else(|| tool.split_once('.'));
    named.map_or_else(|| tool.to_owned(), |(server, tool)| format!("{tool} on {server}"))
}

/// `args` for a person to check before they allow them: one line for each, and whether that is
/// all of them. Nobody can allow what they cannot read in full.
fn listed(args: &serde_json::Value) -> (String, bool) {
    const LONGEST: usize = 4_000;
    let one = |value: &serde_json::Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let lines = match args {
        serde_json::Value::Object(map) => map.iter().map(|(name, value)| format!("{name}: {}", one(value))).collect::<Vec<_>>().join("\n"),
        other => one(other),
    };
    match lines.char_indices().nth(LONGEST) {
        Some((at, _)) => (format!("{}…\n({} characters in all)", &lines[..at], lines.chars().count()), false),
        None => (lines, true),
    }
}

/// Why a call the reader turned down did not run.
const DECLINED: &str = "You did not allow it.";

impl<S: 'static> Pen<'_, S> {
    /// Under the card: the calls that wait for the reader, those that failed, and those that run.
    pub(super) fn calls(&self) -> Option<El> {
        let c = &self.t.colors;
        let calls = self.view.calls();
        let quiet = |words: String| text(words).font(floored(TEXT_XS)).color(c.muted_foreground).wrap().shrink();
        let mut rows: Vec<El> = Vec::new();
        for (statement, (call, why)) in &calls.stopped {
            let row = match why {
                None => self.asks(call),
                Some(why) => {
                    let failed = (why != DECLINED).then(|| icon(&i::ALERT_CIRCLE, 14.0).color(c.destructive).a11y_hidden());
                    let line = row().w_full().gap(8.0).items_center().children(failed).child(quiet(format!("{} {}: {why}", spoken(&call.tool), if why == DECLINED { "did not run" } else { "did not finish" })));
                    if call.mutation { line } else { line.child(self.again(statement)) }
                }
            };
            rows.push(row.key(format!("call-{statement}")));
        }
        let written = calls.writes.iter().filter(|(name, write)| **write == Write::Runs && !calls.stopped.contains_key(*name)).count();
        if written + self.page.needed.len() > 0 && !self.streaming {
            let tools: BTreeSet<String> = self.page.needed.iter().map(|call| spoken(&call.tool)).collect();
            let what = if tools.is_empty() { "Working…".to_owned() } else { format!("Reading {}…", tools.into_iter().collect::<Vec<_>>().join(", ")) };
            let spinner = crate::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false);
            rows.push(row().w_full().gap(8.0).items_center().child(spinner).child(quiet(what)).key("calls-running"));
        }
        (!rows.is_empty()).then(|| col().w_full().min_w(0.0).gap(8.0).children(rows))
    }

    fn small(&self, label: &str, look: ButtonVariant) -> El {
        let size = if pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Xs };
        Button::new(label.to_owned()).variant(look).size(size).build(self.t)
    }

    fn again(&self, statement: &str) -> El {
        let (edit, statement) = (self.edit(), statement.to_owned());
        self.small("Try again", ButtonVariant::Outline).on_press(move |s: &mut S| edit(s, CardEdit::Retry(statement.clone())))
    }

    fn asks(&self, call: &CardCall) -> El {
        let c = &self.t.colors;
        let decides = |allow: bool| {
            let (cards, key, shown) = (self.cards.clone(), self.key.to_owned(), call.clone());
            move |s: &mut S, tx: &mut rune::Tx| {
                if let Some(call) = (cards.card)(s, &key).decide(&shown, allow) {
                    (cards.ask)(s, CardAsk::Call { call, allowed: true }, tx);
                }
            }
        };
        let mut body = col().role("group").label("Tool approval").w_full().min_w(0.0).gap(8.0).padding(12.0).radius(8.0).border(1.0, c.border);
        body = body.child(text(format!("Allow {}?", spoken(&call.tool))).font(floored(TEXT_SM_MEDIUM)).color(c.foreground).wrap());
        body = body.child(text("This card wants to use a tool that can change things.").font(floored(TEXT_XS)).color(c.muted_foreground).wrap());
        let (args, whole) = listed(&call.args);
        if !args.is_empty() {
            body = body.child(text(args).font(floored(MONO_XS)).color(c.foreground).wrap().selectable(true));
        }
        if !whole {
            body = body.child(text("That is too much to check here, so this card cannot run it.").font(floored(TEXT_XS)).color(c.muted_foreground).wrap());
        }
        let allow = whole.then(|| self.small("Allow once", ButtonVariant::Default).on_press(decides(true)));
        let buttons = row().gap(8.0).children(allow).child(self.small("Don't allow", ButtonVariant::Outline).on_press(decides(false)));
        body.child(buttons)
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
