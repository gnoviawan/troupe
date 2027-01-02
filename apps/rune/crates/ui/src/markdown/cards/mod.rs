//! Cards an agent writes as OpenUI Lang (openui.com) in a fenced `openui` block: the fence draws
//! as tables, charts, tabs and text in Troupe's own components instead of as code.
//!
//! The program is data. It names components from one of two lists and nothing else: a report's
//! ([`library.json`](library.json)), or a tool's ([`tool.json`](tool.json)), whose controls
//! change the program's own `$state` and draw it again, and whose buttons may ask the app to send
//! a message, open a link or copy text ([`CardAsk`]). It runs no code but a page's own, in a
//! sandbox of the app's ([`CardPage`]), and reaches the project's own tools through the app alone
//! ([`CardCall`]): one that can change things runs only after the reader allowed it. What draws is a function of the fence's text and
//! the reader's [`CardView`], so a stored reply draws the same card again. A fence that draws
//! nothing, or a surface with no [`CardHooks`], stays a code block.

mod blocks;
mod buttons;
mod calls;
mod chart;
mod draw;
mod entry;
mod fields;
mod functions;
mod glyph;
mod page;
mod paint;
mod plot;
mod report;
mod round;
mod shapes;
mod tiles;
mod tool;
mod view;

use std::cmp::Reverse;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use openui_lang::runtime::Runtime;
use openui_lang::{Element, Library, Node, Parsed, Problem, Value};
use rune::{El, Tx, col, text};
use theme::Tokens;

use super::{Hooks, Live, fences};
pub(super) use draw::fence;
pub use calls::{CardCall, CardReply};
pub use page::{CardPage, CardPageFace};
pub use view::{CardAsk, CardEdit, CardRun, CardView, Float, Slot, Typed};
use crate::base::shimmer_text::shimmer_text;
use crate::type_::{TEXT_SM, TEXT_XS, floored};

/// Whether `url` is an address a card may open or show.
fn is_web(url: &str) -> bool {
    model::link_previews::is_http_url(url.trim())
}

/// The longest program drawn as a card, in bytes. A longer one stays code.
const MAX_PROGRAM: usize = 64 * 1024;

static LIBRARY: LazyLock<Arc<Library>> = LazyLock::new(|| {
    let mut library = Library::from_text(include_str!("library.json")).expect("the bundled card library parses");
    // The published list has the built-ins alone. An agent that knows the others uses them here too.
    // A component keeps its name, as a call is read before one: `Slice` is a part of a pie here.
    let calls = TOOL.calls.iter().filter(|(name, _)| !library.components.contains_key(*name));
    library.calls.extend(calls.map(|(name, call)| (name.clone(), call.clone())));
    Arc::new(library)
});

/// The published Intelligent UI library's names and params, as far as they are drawn here.
static TOOL: LazyLock<Arc<Library>> =
    LazyLock::new(|| Arc::new(Library::from_text(include_str!("tool.json")).expect("the bundled tool library parses")));

/// A program with the reader's state in it, ready to draw or to run a button's steps.
struct Page {
    runtime: Runtime,
    /// Whether it is written in the tool's components rather than a report's.
    tool: bool,
    problems: Vec<Problem>,
    /// What its queries still have to read.
    needed: Vec<CardCall>,
}

impl Page {
    /// `program` of the card `card` as `view` left it. Its queries read only once it is `whole`.
    fn open(program: &str, card: &str, view: &CardView, whole: bool) -> Page {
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
        let _ = runtime.set_program(parsed, true);
        runtime.restore(&view.state, view.calls().saved());
        let needed = if whole { view.calls().replay(&mut runtime, card, program) } else { Vec::new() };
        Page { runtime, tool, problems, needed }
    }
}

impl Page {
    /// Whether a flag prop is set, read through its `$name` when it is bound to one.
    fn truth(&self, e: &Element, prop: &str) -> bool {
        let set = |v: &Value| *v == Value::Bool(true) || *v == Value::Str("true".to_owned());
        match e.props.get(prop) {
            Some(Value::Bind(name)) => self.runtime.store().get(name).is_some_and(set),
            Some(v) => set(v),
            None => false,
        }
    }

    /// Whether a `Modal` is open, and the `$name`s that show a `Callout`, which hides itself.
    fn showing(&self) -> (bool, Vec<String>) {
        fn walk(page: &Page, value: &Value, out: &mut (bool, Vec<String>)) {
            match value {
                Value::Element(e) => {
                    out.0 |= e.name == "Modal" && page.truth(e, "open");
                    if let (Some(Value::Bind(name)), true) = (e.props.get("visible"), e.name == "Callout" && page.truth(e, "visible")) {
                        out.1.push(name.clone());
                    }
                    e.props.values().for_each(|v| walk(page, v, out));
                }
                Value::List(items) => items.iter().for_each(|v| walk(page, v, out)),
                _ => {}
            }
        }
        let mut out = (false, Vec::new());
        if let (Some(root), _) = self.runtime.tree() {
            walk(self, &Value::Element(Box::new(root)), &mut out);
        }
        out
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
    /// The same view, to change. An app that sees something [`CardView::over`] the page draws [`layer`]
    /// over its window.
    pub card: Rc<dyn for<'a> Fn(&'a mut S, &str) -> &'a mut CardView>,
    pub ask: Rc<dyn Fn(&mut S, CardAsk, &mut Tx)>,
    /// Whether [`CardAsk::Send`] gets anywhere from here. Else what would ask for it is disabled.
    pub sends: bool,
    /// Runs a page at the element of its key. Asked again on every build that shows the card.
    pub page: Rc<dyn Fn(&CardPage) -> CardPageFace>,
    /// The reads a card that draws still needs, each time it is built. The app calls the tools that
    /// change nothing and answers with [`CardView::answer`].
    pub calls: Rc<dyn Fn(&[CardCall])>,
}

impl<S> Clone for CardHooks<S> {
    fn clone(&self) -> Self {
        CardHooks { view: self.view.clone(), card: self.card.clone(), ask: self.ask.clone(), sends: self.sends, page: self.page.clone(), calls: self.calls.clone() }
    }
}

/// The program inside `src`, one top-level fence, when its language is `openui`.
fn program(src: &str) -> Option<&str> {
    let (opener, body) = src.split_once('\n')?;
    let (open, info) = fences::parse_fence(opener)?;
    let language = info.split_whitespace().next()?;
    // The second is what the language's own documents write.
    if !["openui", "openui-lang"].iter().any(|name| language.eq_ignore_ascii_case(name)) {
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
    let page = Page::open(program, key, &view, !live.parse);
    if !page.needed.is_empty() {
        (cards.calls)(&page.needed);
    }
    let (root, evaluated) = page.runtime.tree();
    let problems: Vec<&Problem> = page.problems.iter().chain(&evaluated).collect();
    let pen = draw::Pen::new(t, key, program, &page, &view, streaming, hooks, cards);
    let drawn = root.and_then(|root| super::probe::with_formulas(key, || pen.element(&root, "0")));
    let card = |body: El| col().role("group").label("Card").w_full().min_w(0.0).my(8.0).gap(8.0).child(body);
    if live.parse {
        return Some(card(drawn.unwrap_or_else(|| shimmer_text(t, "Drawing the card", floored(TEXT_SM), false))));
    }
    let problem = problems.iter().find(|p| !p.warning);
    if let Some(p) = problem {
        log::debug!("[chat] card {key}: {} ({}), {} problems", p.code, p.component.as_deref().unwrap_or("-"), problems.len());
    }
    let mut out = card(drawn?).children(pen.calls());
    if problem.is_some() || pen.cut() {
        out = out.child(text("Part of this card could not be drawn.").font(floored(TEXT_XS)).color(t.colors.muted_foreground).wrap());
    }
    Some(out)
}

/// Draws what the card `key` holds open into `layer`, over the page: a dialog, and a panel of a
/// control in the card or in the dialog. A panel hangs from its trigger, wherever that is on
/// screen; without it the panel does not show.
pub fn layer<S: 'static>(t: &'static Tokens, key: &str, hooks: &Hooks<S>, layer: &mut Vec<El>) {
    let Some(cards) = hooks.cards.as_ref() else { return };
    let view = (cards.view)(key);
    let Some(program) = view.over() else { return };
    let page = Page::open(program, key, &view, true);
    let pen = draw::Pen::new(t, key, program, &page, &view, false, hooks, cards);
    // The panel is drawn by the widget that opened it, on the way through the whole card.
    if let (Some(root), _) = page.runtime.tree() {
        let _ = pen.element(&root, "0");
    }
    layer.append(&mut pen.floating());
}

#[cfg(test)]
mod guide_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
