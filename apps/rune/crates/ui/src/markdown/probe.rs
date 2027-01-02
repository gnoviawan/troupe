//! A subtree drawn through [`Hooks`], built once and reused while nothing it showed changed
//! ([`cached`]). The hooks answer from app state the caller cannot hash (the picture cache, link
//! previews, Copied ticks, skills, note colours, diagram and card views, formulas), so each answer a build got is
//! recorded with the subtree, and a later commit reuses the subtree only while the caller's
//! inputs hold and the hooks still give every recorded answer. A picture that lands, a preview
//! that resolves or a Copied tick that starts or ends builds it again.
//!
//! Asking again on a reuse is also what keeps the picture cache warm: each ask marks the picture
//! as drawn, as the build would have.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use rune::{El, Image};
use theme::Tokens;

use super::Hooks;

/// One question a build asked the hooks.
#[derive(Clone, Debug)]
enum Query {
    Image(String),
    /// Whether the read of a message's picture failed.
    Failed(String),
    Chip(String, bool),
    Copied(String),
    Skill(String),
    Note(String),
    Diagram(String),
    Card(String),
    /// The formulas the card of this key drew before they were ready.
    Formulas(String),
    /// Whether the rasters of a drawing that was left out, until all of them are there, are ready.
    Rasters(Vec<Image>),
    /// Whether a picture that still had to be read, and was left out, is here.
    Here(Rc<Cell<bool>>),
    /// How a card's page stands. Asking again also keeps it running.
    Page(super::CardPage),
    /// A clip's face holds an element, which has no digest: a subtree that asked for one
    /// builds on every commit, as it did before it was cached.
    Clip,
}

#[derive(Clone, Debug)]
struct Probe {
    query: Query,
    answer: u64,
}

struct Entry {
    inputs: u64,
    probes: Vec<Probe>,
    version: u64,
}

/// How many cached subtrees the table keeps before it starts over: a few screens of rows in
/// each of a few chats.
const KEPT: usize = 2048;

thread_local! {
    /// The probe lists of the builds running now, innermost last: an answer joins every one.
    static RECORDING: RefCell<Vec<Vec<Probe>>> = const { RefCell::new(Vec::new()) };
    static ENTRIES: RefCell<HashMap<String, Entry>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(1) };
    #[cfg(test)]
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn hash_of(value: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// The look's identity: each theme is one `'static` set, drawn solid or on glass. The set's
/// alignment leaves the lowest bit free for that.
pub(crate) fn tokens_id(t: &'static Tokens) -> usize {
    std::ptr::from_ref(t) as usize | usize::from(crate::glass::on())
}

/// How many cached subtrees decided to build again on this thread, for tests: a reuse that a
/// debug build checks by building it again does not count.
#[cfg(test)]
pub(crate) fn builds() -> usize {
    BUILDS.with(Cell::get)
}

fn record(query: impl FnOnce() -> Query, answer: u64) {
    RECORDING.with_borrow_mut(|stack| {
        let Some((innermost, outer)) = stack.split_last_mut() else { return };
        let probe = Probe { query: query(), answer };
        for log in outer {
            log.push(probe.clone());
        }
        innermost.push(probe);
    });
}

fn image_answer(image: Option<&Image>) -> u64 {
    hash_of(&image.map(|i| (i.id(), i.is_ready(), i.error().is_some(), i.size())))
}

fn chip_answer(chip: Option<&super::LinkChipView>) -> u64 {
    hash_of(&chip.map(|c| (&c.label, c.icon.as_ref().map(|p| p.signature().0))))
}

fn note_answer(color: Option<model::notes::NoteColor>) -> u64 {
    hash_of(&color.map(|c| std::mem::discriminant(&c)))
}

fn page_answer(face: super::CardPageFace) -> u64 {
    hash_of(&format!("{face:?}"))
}

fn diagram_answer(view: &model::diagram_view::PanZoom) -> u64 {
    hash_of(&format!("{view:?}"))
}

/// `hooks` with every answer it gives recorded into the builds running now.
pub(crate) fn recording<S: 'static>(hooks: &Hooks<S>) -> Hooks<S> {
    let mut out = hooks.clone();
    let images = hooks.images.clone();
    out.images = Rc::new(move |src: &str| {
        let found = images(src);
        record(|| Query::Image(src.to_owned()), image_answer(found.as_ref()));
        found
    });
    if let Some(chips) = hooks.link_chips.clone() {
        out.link_chips = Some(Rc::new(move |url: &str, resolve: bool| {
            let chip = chips(url, resolve);
            record(|| Query::Chip(url.to_owned(), resolve), chip_answer(chip.as_ref()));
            chip
        }));
    }
    if let Some(copied) = hooks.copied.clone() {
        out.copied = Some(Rc::new(move |key: &str| {
            let on = copied(key);
            record(|| Query::Copied(key.to_owned()), u64::from(on));
            on
        }));
    }
    if let Some(chips) = out.chips.as_mut() {
        let skill_file = chips.skill_file.clone();
        chips.skill_file = Rc::new(move |name: &str| {
            let file = skill_file(name);
            record(|| Query::Skill(name.to_owned()), hash_of(&file));
            file
        });
        let note_color = chips.note_color.clone();
        chips.note_color = Rc::new(move |id: &str| {
            let color = note_color(id);
            record(|| Query::Note(id.to_owned()), note_answer(color));
            color
        });
    }
    if let Some(diagrams) = out.diagrams.as_mut() {
        let view = diagrams.view.clone();
        diagrams.view = Rc::new(move |key: &str| {
            let shown = view(key);
            record(|| Query::Diagram(key.to_owned()), diagram_answer(&shown));
            shown
        });
    }
    if let Some(cards) = out.cards.as_mut() {
        let view = cards.view.clone();
        cards.view = Rc::new(move |key: &str| {
            let shown = view(key);
            record(|| Query::Card(key.to_owned()), hash_of(&shown));
            shown
        });
        let page = cards.page.clone();
        cards.page = Rc::new(move |asked: &super::CardPage| {
            let face = page(asked);
            record(|| Query::Page(asked.clone()), page_answer(face));
            face
        });
    }
    if let Some(again) = out.chat_media.as_mut().and_then(|media| media.again.as_mut()) {
        let failed = again.failed.clone();
        again.failed = Rc::new(move |src: &str| {
            let is = failed(src);
            record(|| Query::Failed(src.to_owned()), u64::from(is));
            is
        });
    }
    if let Some(clips) = out.chat_media.as_mut().and_then(|media| media.clips.as_mut()) {
        let face = clips.face.clone();
        clips.face = Rc::new(move |clip: &model::chat_media::ChatClip, message: &str| {
            record(|| Query::Clip, 0);
            face(clip, message)
        });
    }
    out
}

/// The card `key` that `build` returns, built again when a formula it drew too early is ready.
pub(super) fn with_formulas<R>(key: &str, build: impl FnOnce() -> R) -> R {
    // Read before the build, so a formula that is ready before the build ends still counts.
    let version = rune_kit::math::version(key);
    let built = rune_kit::math::collect(key, build);
    record(|| Query::Formulas(key.to_owned()), version);
    built
}

/// The builds running now left a drawing out, because one of its `rasters` is not ready: they are
/// built again when all are.
pub(crate) fn until_ready(rasters: Vec<Image>) {
    record(|| Query::Rasters(rasters), 0);
}

/// The builds running now left a picture out, because it still has to be read: they are built again
/// when `here` says it is there.
pub(crate) fn until_here(here: &Rc<Cell<bool>>) {
    record(|| Query::Here(here.clone()), 0);
}

/// What the hooks answer to `query` now, or None when it has no digest to compare.
fn answer<S>(hooks: &Hooks<S>, query: &Query) -> Option<u64> {
    match query {
        Query::Image(src) => Some(image_answer((hooks.images)(src.as_str()).as_ref())),
        Query::Failed(src) => {
            hooks.chat_media.as_ref().and_then(|media| media.again.as_ref()).map(|again| u64::from((again.failed)(src.as_str())))
        }
        Query::Chip(url, resolve) => hooks.link_chips.as_ref().map(|chips| chip_answer(chips(url.as_str(), *resolve).as_ref())),
        Query::Copied(key) => hooks.copied.as_ref().map(|copied| u64::from(copied(key.as_str()))),
        Query::Skill(name) => hooks.chips.as_ref().map(|chips| hash_of(&(chips.skill_file)(name.as_str()))),
        Query::Note(id) => hooks.chips.as_ref().map(|chips| note_answer((chips.note_color)(id.as_str()))),
        Query::Diagram(key) => hooks.diagrams.as_ref().map(|diagrams| diagram_answer(&(diagrams.view)(key.as_str()))),
        Query::Card(key) => hooks.cards.as_ref().map(|cards| hash_of(&(cards.view)(key.as_str()))),
        Query::Page(page) => hooks.cards.as_ref().map(|cards| page_answer((cards.page)(page))),
        Query::Formulas(key) => Some(rune_kit::math::version(key)),
        Query::Rasters(rasters) => Some(u64::from(rasters.iter().all(Image::is_ready))),
        Query::Here(here) => Some(u64::from(here.get())),
        Query::Clip => None,
    }
}

/// What a subtree reads from `hooks` besides their answers: which hooks are set, the folders
/// media resolve in, whether the clip picture is ready, how members' chips and the body's font
/// look, and what the handlers capture. The
/// debug region check compares elements without their handlers, so `scope` is the only guard
/// against a reused handler naming an old pane.
fn hooks_inputs<S>(hooks: &Hooks<S>) -> u64 {
    let media = hooks.chat_media.as_ref().map(|m| {
        (&m.cwd, &m.workspace, &m.message_id, m.again.is_some(), m.clips.is_some(), m.mark.as_ref().map(|i| (i.id(), i.is_ready())))
    });
    let set = [
        hooks.on_link_secondary.is_some(),
        hooks.on_download.is_some(),
        hooks.copied.is_some(),
        hooks.on_copy.is_some(),
        hooks.on_table_download_menu.is_some(),
        hooks.on_mermaid_download_menu.is_some(),
        hooks.link_chips.is_some(),
        hooks.chips.is_some(),
        hooks.diagrams.is_some(),
        hooks.cards.is_some(),
        hooks.cards.as_ref().is_some_and(|cards| cards.sends),
    ];
    let look = (hooks.mentions.as_ref().map(|names| names.key), hooks.body_font, hooks.formulas, hooks.href_as_written);
    hash_of(&(media, set, look, &*hooks.scope))
}

/// The subtree `build` returns, reused while `inputs` hold and `hooks` still answer as they did
/// for its last build. The check asks `hooks` again through [`recording`], so inside an enclosing
/// build a reused subtree's answers join the enclosing subtree's probes as a built one's do. `id` names the subtree among its siblings' memos and must be the key
/// `build` gives its root; `entry` names it on this thread across commits. `inputs` must cover
/// everything else the build reads, and everything its handlers capture.
pub(crate) fn cached<S>(id: String, entry: String, inputs: impl Hash, hooks: &Hooks<S>, build: impl FnOnce() -> El) -> El {
    let inputs = hash_of(&(inputs, hooks_inputs(hooks)));
    let held = ENTRIES.with_borrow(|entries| {
        entries
            .get(&entry)
            .filter(|e| e.inputs == inputs && e.probes.iter().all(|p| answer(hooks, &p.query) == Some(p.answer)))
            .map(|e| e.version)
    });
    let version = held.unwrap_or_else(|| {
        #[cfg(test)]
        BUILDS.with(|n| n.set(n.get() + 1));
        NEXT.with(|n| {
            let v = n.get();
            n.set(v + 1);
            v
        })
    });
    rune::region_with(id, version, move || {
        RECORDING.with_borrow_mut(|stack| stack.push(Vec::new()));
        let el = build();
        let probes = RECORDING.with_borrow_mut(Vec::pop).unwrap_or_default();
        ENTRIES.with_borrow_mut(|entries| {
            if entries.len() >= KEPT && !entries.contains_key(&entry) {
                entries.clear();
            }
            entries.insert(entry, Entry { inputs, probes, version });
        });
        el
    })
}
