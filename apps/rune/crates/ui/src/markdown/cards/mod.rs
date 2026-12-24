//! Cards an agent writes as OpenUI Lang (openui.com) in a fenced `openui` block: the fence draws
//! as tables, charts, tabs and text in Troupe's own components instead of as code.
//!
//! The program is data. It names components from [`library.json`](library.json) and nothing else;
//! it runs no code and reaches no network (`Query` and `Mutation` never run). What draws is a
//! function of the fence's text and the reader's [`CardView`], so a stored reply draws the same
//! card again. A fence that draws nothing, or a surface with no [`CardHooks`], stays a code block.

mod chart;
mod draw;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use openui_lang::Library;
use openui_lang::runtime::Runtime;
use rune::{El, col, text};
use theme::Tokens;

use super::{Hooks, Live, fences};
use crate::base::shimmer_text::shimmer_text;
use crate::type_::{TEXT_SM, TEXT_XS};

/// The longest program drawn as a card, in bytes. A longer one stays code.
const MAX_PROGRAM: usize = 64 * 1024;

static LIBRARY: LazyLock<Arc<Library>> =
    LazyLock::new(|| Arc::new(Library::from_text(include_str!("library.json")).expect("the bundled card library parses")));

/// What the reader picked in one card: the open item of each tab strip and accordion they
/// touched, by widget. A widget they left alone is absent and draws its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct CardView {
    picks: BTreeMap<String, Option<usize>>,
}

impl CardView {
    /// The open item of `widget`, or `default` until the reader picks one.
    fn pick(&self, widget: &str, default: Option<usize>) -> Option<usize> {
        self.picks.get(widget).copied().unwrap_or(default)
    }

    pub fn apply(&mut self, pick: CardPick) {
        self.picks.insert(pick.widget, pick.item);
    }
}

/// The reader opened `item` of a card's `widget`, or closed the open one (`None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPick {
    pub widget: String,
    pub item: Option<usize>,
}

/// What a reply's cards read and ask of the app, by card key. Without it an `openui` fence is code.
pub struct CardHooks<S> {
    pub view: Rc<dyn Fn(&str) -> CardView>,
    pub pick: Rc<dyn Fn(&mut S, &str, CardPick)>,
}

impl<S> Clone for CardHooks<S> {
    fn clone(&self) -> Self {
        CardHooks { view: self.view.clone(), pick: self.pick.clone() }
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
    let mut page = Runtime::new(LIBRARY.clone());
    let parsed = openui_lang::parse(program, &LIBRARY);
    let mut problems = parsed.errors.clone();
    // Always as a stream that has not ended: queries wait for its end, so none ever runs.
    let _ = page.set_program(parsed, true);
    let (root, evaluated) = page.tree();
    problems.extend(evaluated);
    let view = (cards.view)(key);
    let pen = draw::Pen::new(t, key, &view, streaming, hooks, cards);
    let drawn = root.and_then(|root| pen.element(&root, "0"));
    let card = |body: El| col().key("card").role("group").label("Card").w_full().min_w(0.0).my(8.0).gap(8.0).child(body);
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
