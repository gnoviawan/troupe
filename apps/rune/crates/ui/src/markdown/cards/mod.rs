//! Cards an agent writes as OpenUI Lang (openui.com) in a fenced `openui` block: the fence draws
//! as tables, charts, tabs and text in Troupe's own components instead of as code.
//!
//! The program is data. It names components from one of two lists and nothing else: a report's
//! ([`library.json`](library.json)), or a tool's ([`tool.json`](tool.json)), whose sliders and
//! buttons change the program's own `$state` and draw it again. It runs no code and reaches no
//! network (`Query` and `Mutation` never run). What draws is a function of the fence's text and
//! the reader's [`CardView`], so a stored reply draws the same card again. A fence that draws
//! nothing, or a surface with no [`CardHooks`], stays a code block.

mod chart;
mod draw;
mod functions;
mod number_text;
mod tool;

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use openui_lang::runtime::Runtime;
use openui_lang::{Library, Map, Node, Parsed, Plan, Problem, Value};
use rune::{El, col, text};
use theme::Tokens;

use super::{Hooks, Live, fences};
use crate::base::shimmer_text::shimmer_text;
use crate::type_::{TEXT_SM, TEXT_XS};

/// The longest program drawn as a card, in bytes. A longer one stays code.
const MAX_PROGRAM: usize = 64 * 1024;

static LIBRARY: LazyLock<Arc<Library>> =
    LazyLock::new(|| Arc::new(Library::from_text(include_str!("library.json")).expect("the bundled card library parses")));

/// The published Intelligent UI library's names and params, as far as they are drawn here.
static TOOL: LazyLock<Arc<Library>> =
    LazyLock::new(|| Arc::new(Library::from_text(include_str!("tool.json")).expect("the bundled tool library parses")));

/// What the reader did in one card: the open item of each tab strip and accordion they touched,
/// by widget, and the `$state` they changed. What they left alone is absent and draws its default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardView {
    picks: BTreeMap<String, Option<usize>>,
    state: Arc<Map>,
    /// Counts the changes to `state`, which stand in for it in the hash.
    changes: u64,
}

impl Hash for CardView {
    fn hash<H: Hasher>(&self, into: &mut H) {
        self.picks.hash(into);
        self.changes.hash(into);
    }
}

impl CardView {
    /// The open item of `widget`, or `default` until the reader picks one.
    fn pick(&self, widget: &str, default: Option<usize>) -> Option<usize> {
        self.picks.get(widget).copied().unwrap_or(default)
    }

    pub fn apply(&mut self, edit: CardEdit) {
        match edit {
            CardEdit::Open { widget, item } => {
                self.picks.insert(widget, item);
            }
            CardEdit::Write { name, value } => {
                if self.state.get(&name) != Some(&value) {
                    Arc::make_mut(&mut self.state).insert(name, value);
                    self.changes += 1;
                }
            }
            CardEdit::Run { program, plan } => {
                let mut page = Page::open(&program, &self.state);
                let _ = page.runtime.act("", None, Some(&plan));
                self.state = Arc::new(page.runtime.store().changed());
                self.changes += 1;
            }
        }
    }
}

/// One thing the reader did in a card.
#[derive(Clone, Debug, PartialEq)]
pub enum CardEdit {
    /// Opened `item` of a tab strip or accordion, or closed the open one (`None`).
    Open { widget: String, item: Option<usize> },
    /// Moved a control bound to `$name`.
    Write { name: String, value: Value },
    /// Pressed a button of `program` whose steps set or reset `$state`.
    Run { program: String, plan: Plan },
}

/// A program with the reader's state in it, ready to draw or to run a button's steps.
struct Page {
    runtime: Runtime,
    /// Whether it is written in the tool's components rather than a report's.
    tool: bool,
    problems: Vec<Problem>,
}

impl Page {
    fn open(program: &str, state: &Map) -> Page {
        let mut parsed = openui_lang::parse(program, &TOOL);
        let mut tool = true;
        // Some names are on both lists, so the list that knows more of the program's names reads
        // it, or the one it breaks less.
        if !parsed.errors.is_empty() {
            let report = openui_lang::parse(program, &LIBRARY);
            let fit = |parsed: &Parsed, list: &Library| (known(parsed, list), Reverse(parsed.errors.len()));
            if fit(&report, &LIBRARY) > fit(&parsed, &TOOL) {
                (parsed, tool) = (report, false);
            }
        }
        let problems = parsed.errors.clone();
        let mut runtime = Runtime::new(if tool { TOOL.clone() } else { LIBRARY.clone() });
        runtime.functions = functions::call;
        // Always as a stream that has not ended: queries wait for its end, so none ever runs.
        let _ = runtime.set_program(parsed, true);
        runtime.restore(state, Default::default());
        Page { runtime, tool, problems }
    }
}

/// How many of the components a program calls are on `list`.
fn known(parsed: &Parsed, list: &Library) -> usize {
    let mut count = 0;
    for statement in parsed.statements.values() {
        statement.expr().walk(&mut |node| {
            if let Node::Call(call) = node {
                count += usize::from(list.component(&call.name).is_some());
            }
        });
    }
    count
}

/// What a reply's cards read and ask of the app, by card key. Without it an `openui` fence is code.
pub struct CardHooks<S> {
    pub view: Rc<dyn Fn(&str) -> CardView>,
    pub edit: Rc<dyn Fn(&mut S, &str, CardEdit)>,
}

impl<S> Clone for CardHooks<S> {
    fn clone(&self) -> Self {
        CardHooks { view: self.view.clone(), edit: self.edit.clone() }
    }
}

/// The program inside `src`, one top-level fence, when its language is `openui`.
fn program(src: &str) -> Option<&str> {
    let (opener, body) = src.split_once('\n')?;
    let (open, info) = fences::parse_fence(opener)?;
    if !info.split_whitespace().next()?.eq_ignore_ascii_case("openui") {
        return None;
    }
    let last = body.trim_end_matches(['\r', '\n']).rfind('\n').map_or(0, |at| at + 1);
    Some(if fences::closes(&body[last..], open) { &body[..last] } else { body })
}

/// The card the fence `src` draws, or None when it is to draw as code: another language, no
/// hooks, too long, or (once it has settled) a program that draws nothing. `live.parse` while the
/// fence is still arriving.
pub(super) fn fenced<S: 'static>(t: &'static Tokens, key: &str, src: &str, live: Live, streaming: bool, hooks: &Hooks<S>) -> Option<El> {
    let cards = hooks.cards.as_ref()?;
    let program = program(src).filter(|p| p.len() <= MAX_PROGRAM)?;
    let view = (cards.view)(key);
    let page = Page::open(program, &view.state);
    let (root, evaluated) = page.runtime.tree();
    let problems: Vec<&Problem> = page.problems.iter().chain(&evaluated).collect();
    let pen = draw::Pen::new(t, key, program, &page, &view, streaming, hooks, cards);
    let drawn = root.and_then(|root| pen.element(&root, "0"));
    let card = |body: El| col().role("group").label("Card").w_full().min_w(0.0).my(8.0).gap(8.0).child(body);
    if live.parse {
        return Some(card(drawn.unwrap_or_else(|| shimmer_text(t, "Drawing the card", TEXT_SM, false))));
    }
    let problem = problems.iter().find(|p| !p.warning);
    if let Some(p) = problem {
        log::debug!("[chat] card {key}: {} ({}), {} problems", p.code, p.component.as_deref().unwrap_or("-"), problems.len());
    }
    let mut out = card(drawn?);
    if problem.is_some() || pen.cut() {
        out = out.child(text("Part of this card could not be drawn.").font(TEXT_XS).color(t.colors.muted_foreground).wrap());
    }
    Some(out)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
