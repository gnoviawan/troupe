//! An answer that is still being written, without reading all of it again for every update.
//!
//! [`runs`] turns a reply into the runs it draws. For a streaming reply it keeps the result for
//! the part that is settled, and reads only what comes after that. What is drawn is the same as
//! from the whole text (`growing_props_tests.rs`).
//!
//! The settled part ends where a top-level block begins after a blank line. Nothing that comes
//! later changes how the text before it is read, with one exception: a reference definition
//! (`[label]: url`) also changes links above it. While the new part has one, and whenever
//! something else may reach across the cut (a plan fence, a fence that is open), the whole text
//! is read, as it is once at the end.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use pulldown_cmark::{Event, Parser};

use super::links::link_paths;
use super::segments::{self, Kind, Segment};
use super::{Hooks, LinkChipView, LinkChips, PLAN_LANGUAGE, agent_prose, display_source, fences, link_file_paths, probe, rewrite_chips};

/// One run of a reply, and what it needs from the others.
#[derive(Clone, Debug)]
pub(super) struct Run {
    pub part: Rc<Segment>,
    /// The definitions the reply makes in other runs, to put before this one's source.
    pub defs: Rc<str>,
    /// The space above it ([`segments::seam_margin`]).
    pub top: f32,
    /// [`probe::hash_of`] the part, for one that is kept.
    pub digest: Option<u64>,
}

/// The new part is cut again once it is this long.
const WORTH_A_CUT: usize = if cfg!(test) { 12 } else { 2048 };

/// The answers kept at once. More than this many rarely stream on one screen.
const KEPT: usize = 8;

/// How long an answer that nobody draws is kept, in seconds.
const IDLE: f64 = 10.0;

thread_local! {
    static GROWING: RefCell<HashMap<String, Growing>> = RefCell::new(HashMap::new());
    static RELEASED: Cell<f64> = const { Cell::new(0.0) };
}

/// Every [`IDLE`] seconds, forgets the answers that nobody drew since the last time: those of a
/// chat that was closed, deleted or left, or one that waits for a tool. If it goes on, it is read
/// in full once. Call it with the clock of the app on every poll.
pub fn release_idle(now: f64) {
    if (0.0..IDLE).contains(&(now - RELEASED.get())) {
        return;
    }
    RELEASED.set(now);
    GROWING.with_borrow_mut(|all| all.retain(|_, kept| std::mem::take(&mut kept.drawn)));
}

/// The runs that `raw` draws. `key` names the reply.
pub(super) fn runs<S>(key: &str, raw: &str, streaming: bool, hooks: &Hooks<S>) -> Vec<Run> {
    let kept = GROWING.with_borrow_mut(|all| all.remove(key));
    if !streaming {
        return whole(raw, streaming, hooks);
    }
    let mut kept = kept.unwrap_or_default();
    let runs = kept.runs(raw, hooks);
    kept.drawn = true;
    GROWING.with_borrow_mut(|all| {
        if all.len() >= KEPT {
            all.clear();
        }
        all.insert(key.to_owned(), kept);
    });
    runs
}

/// The runs, from the whole text.
fn whole<S>(raw: &str, streaming: bool, hooks: &Hooks<S>) -> Vec<Run> {
    of_split(segments::split(&display_source(raw, streaming, hooks)))
}

fn of_split(split: segments::Split) -> Vec<Run> {
    let mut at = 0;
    let mut out: Vec<Run> = Vec::new();
    for part in split.parts {
        let range = at..at + part.text().len();
        at = range.end;
        if !part.is_blank() {
            let defs = segments::definitions_outside(&split.defs, &range, &part).into();
            let top = segments::seam_margin(out.last().map(|above| &*above.part), &part);
            out.push(Run { part: Rc::new(part), defs, top, digest: None });
        }
    }
    out
}

/// The run a text ends with. It may go on in what comes next.
#[derive(Clone)]
struct Last {
    part: Segment,
    /// The run above it, as far as the space between them needs it.
    above: Kind,
    /// The space above it. None: it is prose below code or a table, and its own first block decides.
    top: Option<f32>,
    /// The margin below its last block in `part.text()[..read]`.
    bottom: Option<f32>,
    read: usize,
}

impl Last {
    /// `part` below `above`; `code`: what is complete ends with a code block.
    fn below(above: Option<&Last>, code: bool, part: Segment) -> Self {
        // A blank run is not drawn, even where the parser sees a paragraph in it (a no-break space).
        let above = above.filter(|last| !last.part.is_blank());
        let kind = above.map_or(if code { Kind::Code } else { Kind::Prose }, |last| last.part.kind());
        let top = match (kind, part.kind()) {
            (Kind::Prose, Kind::Code) => above.map_or(Some(0.0), |last| Some(last.margin_below())),
            (Kind::Code | Kind::Table, Kind::Prose) => None,
            _ => Some(0.0),
        };
        Last { part, above: kind, top, bottom: None, read: 0 }
    }

    fn margin_below(&self) -> f32 {
        segments::edge(&self.part.text()[self.read..], false).or(self.bottom).unwrap_or(0.0)
    }

    /// Keeps the margins, so that what is there now is not read again for them. `next` comes
    /// after it. Margins are read from a run on its own, and there an HTML comment can begin that
    /// is none in the whole reply, so the cut has to be one in the run too.
    fn keep(&mut self, next: &str) {
        let new = &self.part.text()[self.read..];
        if self.part.kind() == Kind::Prose && fresh_block(&format!("{new}{next}"), new.len()) {
            self.top = self.top.or_else(|| segments::edge(new, true).map(|edge| segments::above_prose(self.above, edge)));
            self.bottom = segments::edge(new, false).or(self.bottom);
            self.read = self.part.text().len();
        }
    }

    /// Nothing comes after it that belongs to it.
    fn complete(self, done: &mut Vec<Run>) {
        if !self.part.is_blank() {
            let edge = || segments::edge(&self.part.text()[self.read..], true).unwrap_or(0.0);
            let top = self.top.unwrap_or_else(|| segments::above_prose(self.above, edge()));
            done.push(Run { part: Rc::new(self.part), defs: "".into(), top, digest: None });
        }
    }
}

/// Adds the runs `parts` after the complete ones and the last one.
fn go_on(done: &mut Vec<Run>, last: &mut Option<Last>, parts: Vec<Segment>) {
    for part in parts {
        match last {
            Some(last) if last.part.takes(&part) => last.part.push(part.text()),
            _ => {
                let code = done.last().is_some_and(|run| run.part.kind() == Kind::Code);
                let next = Last::below(last.as_ref(), code, part);
                if let Some(above) = last.replace(next) {
                    above.complete(done);
                }
            }
        }
    }
}

/// What is kept of an answer: the runs of its settled start.
#[derive(Default)]
struct Growing {
    /// The settled start, as it arrived.
    raw: String,
    /// The runs in it that are complete.
    done: Vec<Run>,
    last: Option<Last>,
    /// Whether web links were rewritten in it, the links that were asked for, and the label each got.
    chips: bool,
    asked: Vec<Asked>,
    /// No cut was found in a new part shorter than this.
    tried: usize,
    /// Drawn since the last [`release_idle`].
    drawn: bool,
}

/// A link, and the label of its chip.
type Asked = (String, Option<String>);

impl Growing {
    fn runs<S>(&mut self, raw: &str, hooks: &Hooks<S>) -> Vec<Run> {
        let chips = hooks.link_chips.as_ref();
        let label = |url: &str| chips.and_then(|chips| chips(url, false)).map(|chip| chip.label);
        let holds = raw.starts_with(&self.raw) && self.chips == chips.is_some() && self.asked.iter().all(|(url, was)| label(url) == *was);
        if !holds {
            *self = Self { chips: chips.is_some(), ..Self::default() };
        }
        let new = &raw[self.raw.len()..];
        if new.contains(PLAN_LANGUAGE) {
            return whole(raw, true, hooks);
        }
        let mut asked = Vec::new();
        let src = shown(new, chips, &mut asked);
        let split = segments::split(&src);
        if !split.defs.is_empty() {
            if self.raw.is_empty() {
                return of_split(split);
            }
            // From now on the new part is the whole text, so that it is read once and not twice.
            *self = Self { chips: self.chips, ..Self::default() };
            return whole(raw, true, hooks);
        }
        // An empty fence at the end goes with the line break before it, which is kept already.
        if src.is_empty() && !new.is_empty() {
            return whole(raw, true, hooks);
        }
        let (mut out, mut last) = (self.done.clone(), self.last.clone());
        go_on(&mut out, &mut last, split.parts);
        if let Some(last) = last {
            last.complete(&mut out);
        }
        if new.len() >= WORTH_A_CUT.max(self.tried) {
            self.tried = new.len() * 2;
            if let Some(at) = cut(new) {
                self.settle(new, at, &src, asked);
            }
        }
        out
    }

    /// Takes the new part up to `at` into what is kept, if it reads the same when it is cut there.
    fn settle(&mut self, new: &str, at: usize, src: &str, asked: Vec<Asked>) {
        let (before, after) = new.split_at(at);
        let (mut head, mut all) = (String::new(), String::new());
        let open = link_paths(&agent_prose(before, true), &mut head);
        link_paths(&agent_prose(new, true), &mut all);
        if open || fences::ends_open(before) || !all.starts_with(&head) || !fresh_block(&all, head.len()) {
            return;
        }
        // The labels the new part just got, so that nobody is asked again.
        let labels: HashMap<String, Option<String>> = asked.into_iter().collect();
        let chips: LinkChips = Rc::new(move |url, _| Some(LinkChipView { label: labels.get(url)?.clone()?, icon: None }));
        let chips = self.chips.then_some(&chips);
        let mut asked = Vec::new();
        let head = shown(before, chips, &mut asked);
        let tail = shown(after, chips, &mut Vec::new());
        if src.strip_prefix(head.as_str()) != Some(tail.as_str()) || !fresh_block(src, head.len()) {
            return;
        }
        let split = segments::split(&head);
        if split.open {
            return;
        }
        let kept = self.done.len();
        go_on(&mut self.done, &mut self.last, split.parts);
        // Nothing goes on in a code block that is closed.
        if let Some(code) = self.last.take_if(|last| last.part.kind() == Kind::Code) {
            code.complete(&mut self.done);
        }
        if let Some(last) = &mut self.last {
            last.keep(&tail);
        }
        for run in &mut self.done[kept..] {
            run.digest = Some(probe::hash_of(&*run.part));
        }
        self.raw.push_str(before);
        self.asked.append(&mut asked);
        self.tried = 0;
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        let done: usize = self.done.iter().map(|run| run.part.text().len()).sum();
        let asked: usize = self.asked.iter().map(|(url, label)| url.len() + label.as_ref().map_or(0, String::len)).sum();
        self.raw.len() + done + self.last.as_ref().map_or(0, |last| last.part.text().len()) + asked
    }
}

/// [`display_source`] of a piece of a streaming reply, and the links it asked for.
fn shown(raw: &str, chips: Option<&LinkChips>, asked: &mut Vec<Asked>) -> String {
    let base = link_file_paths(&agent_prose(raw, true));
    let Some(chips) = chips else { return base };
    rewrite_chips(&base, false, &mut |url, resolve| {
        let chip = chips(url, resolve);
        asked.push((url.to_owned(), chip.as_ref().map(|chip| chip.label.clone())));
        chip
    })
}

/// Where the last top-level block begins that follows a blank line and whose first line is
/// complete. A line that is still being written can become something else: `-` a list item.
fn cut(new: &str) -> Option<usize> {
    block_starts(new).filter(|&at| at > 0 && after_blank(new, at)).last()
}

/// Whether `text` is read at `at` as if it began there.
fn fresh_block(text: &str, at: usize) -> bool {
    at == 0 || after_blank(text, at) && block_starts(text).any(|start| start == at)
}

/// Whether `at` begins a complete line, without an indent, that follows a blank one.
fn after_blank(text: &str, at: usize) -> bool {
    let Some(above) = text[..at].strip_suffix('\n') else { return false };
    let blank = above.rsplit('\n').next().is_some_and(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r')));
    blank && !text[at..].starts_with([' ', '\t', '\r', '\n']) && text[at..].contains('\n')
}

/// Where each top-level block begins.
fn block_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut depth = 0usize;
    Parser::new_ext(text, segments::options()).into_offset_iter().filter_map(move |(event, range)| {
        let top = depth == 0;
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Rule => {}
            _ => return None,
        }
        (top && !matches!(event, Event::End(_))).then_some(range.start)
    })
}

#[cfg(test)]
#[path = "growing_props_tests.rs"]
mod tests;
