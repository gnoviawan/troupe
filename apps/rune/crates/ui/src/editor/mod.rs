//! The code editor tab (`components/editor/EditorPanel.tsx` with `CodeEditor`): the file's text
//! with its gutter, caret, selection, syntax colours and soft wrap, the find and replace widget,
//! go to line, and the draft conflict bar.
//!
//! [`Editors`] is the state the app keeps: the model's open files (`model::editor`) plus each
//! tab's view state. Its methods are the user's actions; [`Editors::effects`] collects what
//! needs the server (reads and writes), which the app drains. [`view`] draws one file.

mod keys;
mod markdown;
mod outline;
mod outline_menu;
mod view;
mod view_find;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod markdown_tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use model::Level;
use model::editor::{self as store, Docs, Draft, Effect, Event};
use rune::TextEdit;
use troupe_editor::find::{self, Matches, Query};
use troupe_editor::highlight::Highlights;
use troupe_editor::{Command, Selection};

pub use keys::Outcome;
pub use markdown::{is_markdown, is_svg, svg_points};
pub use model::editor::html_preview::Mode as HtmlMode;
pub use outline_menu::layer;
pub use view::{LINE, PreviewHost, surface_key, view, view_with};
pub(crate) use view::unavailable;

/// The find widget over the editor's top right (`FindPanel` in `codemirror-find.tsx`).
pub struct FindBar {
    pub query: TextEdit,
    pub replace: TextEdit,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// The replace row shows (Ctrl+H).
    pub replacing: bool,
    /// The query the selection last followed (find as you type).
    followed: Query,
    /// The matches and the buffer version and query they were read for.
    matches: RefCell<Option<(Version, Query, Matches)>>,
}

impl FindBar {
    fn new(seed: String, replacing: bool) -> Self {
        Self {
            query: TextEdit::new(seed),
            replace: TextEdit::new(""),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            replacing,
            followed: Query::default(),
            matches: RefCell::new(None),
        }
    }

    #[must_use]
    pub fn query(&self) -> Query {
        Query {
            text: self.query.text.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }

    /// The matches in `doc`, read again only when the text or the query changed.
    pub fn matches(&self, doc: &store::Doc) -> Matches {
        let query = self.query();
        let revision = doc.version();
        let mut cache = self.matches.borrow_mut();
        if let Some((r, q, m)) = cache.as_ref()
            && *r == revision
            && *q == query
        {
            return m.clone();
        }
        let m = find::matches(doc.editor.rope(), &query);
        *cache = Some((revision, query, m.clone()));
        m
    }
}

/// A buffer's text version: [`store::Doc::version`].
type Version = (u64, u64);

/// Markdown blocks keyed by the buffer version they were split at.
type BlockCache = RefCell<Option<(Version, Vec<model::editor::markdown::Block>)>>;

/// Table-of-contents settings shared by every Markdown editor, as the React
/// `toc-settings-store` shares them. Persistence is the app's shell settings' job; collapse
/// keys stay on the file's pane for the session.
#[derive(Clone, Debug)]
pub struct TocSettings {
    pub open: bool,
    pub width: f32,
    pub depth: u8,
}

impl Default for TocSettings {
    fn default() -> Self {
        Self { open: true, width: outline::DEFAULT_WIDTH, depth: 3 }
    }
}

/// One file's table-of-contents presentation state.
#[derive(Clone, Debug, Default)]
pub struct Toc {
    pub collapsed: BTreeSet<String>,
    pub resize_start: Option<f32>,
    pub strip_open: bool,
}

/// One editor tab's view state.
pub struct Pane {
    pub highlights: RefCell<Highlights>,
    pub find: Option<FindBar>,
    /// The go-to-line field, while it shows.
    pub goto: Option<TextEdit>,
    /// The input method's composition at the caret.
    pub preedit: Option<String>,
    /// Columns that fit the text area; the soft wrap width.
    pub columns: usize,
    /// Rows that fit the viewport, for Page Up and Page Down.
    pub page: usize,
    /// The caret's chunk to scroll into view after the next frame.
    pub reveal: bool,
    /// A Markdown file: it has the toolbar's Preview / Source switch.
    pub markdown: bool,
    /// An SVG file: the same Preview / Source switch, preview by default.
    pub svg: bool,
    /// Drawn as a document (`markdown` or `svg`), not as source.
    pub preview: bool,
    /// An HTML file: it has the toolbar's Preview / Split / Source switch.
    pub html: bool,
    /// The HTML file's view.
    pub html_mode: HtmlMode,
    /// The Markdown blocks, and the buffer version they were split at.
    blocks: BlockCache,
    /// Bracket and selection-copy ranges, read again only when the text or the caret changed.
    washes: RefCell<Option<view::WashCache>>,
    /// The outline/table of contents.
    pub toc: Toc,
    /// The last measured editor width, for the narrow-pane outline.
    pub width: f32,
}

impl Pane {
    fn new(path: &str) -> Self {
        Self {
            highlights: RefCell::new(Highlights::for_path(path)),
            find: None,
            goto: None,
            preedit: None,
            columns: 0,
            page: 20,
            reveal: false,
            markdown: is_markdown(path),
            svg: is_svg(path),
            preview: is_markdown(path) || is_svg(path),
            html: model::editor::html_preview::is_html(path),
            html_mode: HtmlMode::default(),
            blocks: RefCell::new(None),
            washes: RefCell::new(None),
            toc: Toc::default(),
            width: 0.0,
        }
    }

    /// `doc`'s Markdown blocks, split again only when the text changed.
    pub fn blocks(&self, doc: &store::Doc) -> Vec<model::editor::markdown::Block> {
        let revision = doc.version();
        let mut cache = self.blocks.borrow_mut();
        if let Some((r, blocks)) = cache.as_ref()
            && *r == revision
        {
            return blocks.clone();
        }
        let blocks = model::editor::markdown::blocks(doc.editor.rope());
        *cache = Some((revision, blocks.clone()));
        blocks
    }
}

/// The open text files and their tabs' view state.
#[derive(Default)]
pub struct Editors {
    pub docs: Docs,
    pub panes: BTreeMap<String, Pane>,
    /// What the files ask of the server and the log, in order.
    pub effects: Vec<Effect>,
    /// The file the keyboard is in.
    pub focused: Option<String>,
    /// Milliseconds since the epoch, set by the app each frame.
    pub now: f64,
    /// A field for handlers whose file closed under them.
    pub spare: TextEdit,
    /// Lines to put the caret on once their file has loaded (an explorer search match).
    pub lines: BTreeMap<String, usize>,
    /// The app's picture for a Markdown image, by file path and source as written.
    pub images: Option<Images>,
    /// The app's raster of an SVG buffer (`ImageCache::svg`).
    pub svg: Option<std::rc::Rc<dyn Fn(&str) -> rune::Image>>,
    /// Shared Markdown outline settings (`toc-settings-store`).
    pub toc: TocSettings,
    /// The file whose outline depth menu is open (`OutlineDepthMenu`).
    pub toc_menu: Option<String>,
    /// The app's Save file binding, which saves the buffer before any editor key sees it.
    pub save_shortcut: Option<SaveShortcut>,
    /// A save that landed: the tab shows its check until this epoch millisecond.
    pub saved_until: BTreeMap<String, f64>,
}

/// A Save file binding as the app's shortcuts hold it, and whether a key fires it (the
/// workspace's capture-phase `handleSaveShortcut`). Mod-s saves as well, as CodeMirror's keymap
/// keeps it.
#[derive(Clone)]
pub struct SaveShortcut {
    pub binding: String,
    pub matches: std::rc::Rc<dyn Fn(&rune::KeyEvent) -> bool>,
}

/// What an editor tab's close slot shows (`operationStatus` on `EditorTab`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorSlot {
    #[default]
    Idle,
    Saving,
    Reloading,
    Saved,
}

/// The app's picture for an image `src` of the Markdown file `path`, if it has one yet.
pub type Images = std::rc::Rc<dyn Fn(&str, &str) -> Option<rune::Image>>;

impl Editors {
    pub fn step(&mut self, event: Event) {
        let saving: Vec<String> = self.docs.docs.iter().filter(|(_, doc)| doc.saving.is_some()).map(|(path, _)| path.clone()).collect();
        let fx = store::step(&mut self.docs, event, self.now);
        for effect in &fx {
            if let Effect::Saved { path, .. } = effect
                && saving.iter().any(|saved| saved == path)
            {
                self.saved_until.insert(path.clone(), self.now + 1500.0);
            }
        }
        self.effects.extend(fx);
        let waiting: Vec<String> = self.lines.keys().cloned().collect();
        for path in waiting {
            self.settle_line(&path);
        }
    }

    /// The close slot for `path` (`EditorTab`'s saving, reloading and saved check).
    #[must_use]
    pub fn editor_slot(&self, path: &str) -> EditorSlot {
        let Some(doc) = self.docs.docs.get(path) else {
            return EditorSlot::Idle;
        };
        if doc.saving.is_some() {
            return EditorSlot::Saving;
        }
        if doc.load == store::Load::Loading && doc.modified_at > 0.0 {
            return EditorSlot::Reloading;
        }
        if self.saved_until.get(path).is_some_and(|until| *until > self.now) {
            return EditorSlot::Saved;
        }
        EditorSlot::Idle
    }

    /// Drop checks whose 1500 ms have passed. True when one left the screen.
    pub fn expire_saved_flash(&mut self) -> bool {
        let now = self.now;
        let before = self.saved_until.len();
        self.saved_until.retain(|_, until| *until > now);
        before != self.saved_until.len()
    }

    /// Seconds until the next saved check should leave, on the editor clock.
    #[must_use]
    pub fn saved_flash_wait(&self) -> Option<f64> {
        self.saved_until.values().map(|until| (until - self.now) / 1000.0).filter(|wait| *wait > 0.0).reduce(f64::min)
    }

    /// Puts the caret at the start of `line` (1-based) and scrolls to it, now or once the file
    /// has loaded (`updateCursorPosition` with the `termul:reveal-line` event).
    pub fn reveal_line(&mut self, path: &str, line: usize) {
        self.lines.insert(path.to_owned(), line.max(1));
        self.settle_line(path);
    }

    fn settle_line(&mut self, path: &str) {
        let Some(&line) = self.lines.get(path) else { return };
        let Some(doc) = self.docs.docs.get(path) else { return };
        match doc.load {
            store::Load::Loading => return,
            store::Load::Ready => {
                if let Some(at) = find::go_to_line(&doc.editor, &line.to_string()) {
                    self.apply(path, Command::Select(Selection::caret(at)));
                }
            }
            store::Load::Unavailable(_) => {}
        }
        self.lines.remove(path);
        if let Some(pane) = self.panes.get_mut(path) {
            pane.reveal = true;
        }
    }

    /// Opens `path` (an editor tab mounted), with the draft the record kept for it.
    pub fn open(&mut self, path: &str, draft: Option<Draft>) {
        self.panes.entry(path.to_owned()).or_insert_with(|| Pane::new(path));
        self.step(Event::Open { path: path.to_owned(), draft });
    }

    pub fn close(&mut self, path: &str) {
        self.panes.remove(path);
        self.lines.remove(path);
        if self.focused.as_deref() == Some(path) {
            self.focused = None;
        }
        if self.toc_menu.as_deref() == Some(path) {
            self.toc_menu = None;
        }
        self.step(Event::Close { path: path.to_owned() });
    }

    /// Toggles the Markdown outline for every editor, as the shared React setting does.
    pub fn toggle_toc(&mut self, _path: &str) {
        self.toc.open = !self.toc.open;
    }

    /// Sets the shared outline depth (`onMaxHeadingLevelChange`), H1 to H6.
    pub fn set_toc_depth(&mut self, level: u8) {
        self.toc.depth = level.clamp(1, 6);
    }

    /// Opens or closes `path`'s outline depth menu.
    pub fn toggle_toc_menu(&mut self, path: &str) {
        self.toc_menu = match self.toc_menu.as_deref() {
            Some(open) if open == path => None,
            _ => Some(path.to_owned()),
        };
    }

    pub fn close_toc_menu(&mut self) {
        self.toc_menu = None;
    }

    /// "Collapse all" and "Expand all": `path`'s outline collapses exactly `keys`.
    pub fn set_toc_collapsed(&mut self, path: &str, keys: impl IntoIterator<Item = String>) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.toc.collapsed = keys.into_iter().collect();
        }
    }

    pub fn toggle_toc_collapsed(&mut self, path: &str, key: &str) {
        if let Some(pane) = self.panes.get_mut(path)
            && !pane.toc.collapsed.remove(key)
        {
            pane.toc.collapsed.insert(key.to_owned());
        }
    }

    pub fn toggle_toc_strip(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.toc.strip_open = !pane.toc.strip_open;
        }
    }

    /// The file moved on disk (an explorer rename, or its folder's): the buffer, its unsaved
    /// edits and the keyboard follow it to `to` (`renameOpenFile`).
    pub fn rename(&mut self, from: &str, to: &str) {
        if from == to || !self.docs.docs.contains_key(from) {
            return;
        }
        self.panes.remove(from);
        self.panes.insert(to.to_owned(), Pane::new(to));
        if self.focused.as_deref() == Some(from) {
            self.focused = Some(to.to_owned());
        }
        self.step(Event::Rename { from: from.to_owned(), to: to.to_owned() });
    }

    pub fn save(&mut self, path: &str) {
        self.step(Event::Save { path: path.to_owned() });
    }

    /// Runs `command` on `path`'s buffer, unless the buffer is read-only. Returns whether
    /// anything changed.
    pub fn apply(&mut self, path: &str, command: Command) -> bool {
        let now = self.now / 1000.0;
        let Some(doc) = self.docs.docs.get_mut(path) else {
            return false;
        };
        let edits = !matches!(command, Command::Move { .. } | Command::Select(_) | Command::SelectAll);
        if edits && doc.read_only() {
            return false;
        }
        let changed = doc.editor.apply(command, now);
        if changed && let Some(pane) = self.panes.get_mut(path) {
            pane.reveal = true;
        }
        changed
    }

    /// A press at char offset `at`; with `extend`, the selection grows to it.
    pub fn press(&mut self, path: &str, at: usize, extend: bool) {
        self.focused = Some(path.to_owned());
        let anchor = match self.docs.docs.get(path) {
            Some(doc) if extend => doc.editor.selection().anchor,
            _ => at,
        };
        self.apply(path, Command::Select(Selection { anchor, head: at }));
    }

    /// Ctrl+F and Ctrl+H: open the find widget seeded with the selection, or focus it.
    pub fn open_find(&mut self, path: &str, replacing: bool) {
        let seed = self
            .docs
            .docs
            .get(path)
            .map(|doc| {
                let range = doc.editor.selection().range();
                doc.editor.rope().slice(range).to_string()
            })
            .filter(|s| !s.contains('\n'))
            .unwrap_or_default();
        let Some(pane) = self.panes.get_mut(path) else {
            return;
        };
        pane.goto = None;
        match pane.find.as_mut() {
            Some(bar) => {
                bar.replacing |= replacing;
                if !seed.is_empty() {
                    bar.query = TextEdit::new(seed);
                }
            }
            None => pane.find = Some(FindBar::new(seed, replacing)),
        }
    }

    pub fn close_find(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.find = None;
            pane.goto = None;
        }
    }

    /// Enter in find, or its arrows: select the next (or previous) match from the caret.
    pub fn find_step(&mut self, path: &str, forward: bool) {
        let (Some(doc), Some(pane)) = (self.docs.docs.get(path), self.panes.get(path)) else {
            return;
        };
        let Some(bar) = &pane.find else { return };
        let matches = bar.matches(doc);
        let sel = doc.editor.selection().range();
        let from = if forward { sel.end.max(sel.start + usize::from(!sel.is_empty())) } else { sel.start };
        if let Some(next) = find::next_match(&matches.ranges, from, !forward) {
            self.apply(path, Command::Select(Selection { anchor: next.start, head: next.end }));
        }
    }

    pub fn replace_next(&mut self, path: &str) {
        let now = self.now / 1000.0;
        let (Some(doc), Some(pane)) = (self.docs.docs.get_mut(path), self.panes.get_mut(path)) else {
            return;
        };
        let Some(bar) = &pane.find else { return };
        if doc.read_only() {
            return;
        }
        find::replace_next(&mut doc.editor, &bar.query(), &bar.replace.text.clone(), now);
        pane.reveal = true;
    }

    pub fn replace_all(&mut self, path: &str) {
        let now = self.now / 1000.0;
        let (Some(doc), Some(pane)) = (self.docs.docs.get_mut(path), self.panes.get_mut(path)) else {
            return;
        };
        let Some(bar) = &pane.find else { return };
        if doc.read_only() {
            return;
        }
        let n = find::replace_all(&mut doc.editor, &bar.query(), &bar.replace.text.clone(), now);
        self.effects.push(Effect::Log { level: Level::Info, message: format!("editor replace all: {n} matches") });
    }

    /// Find as you type (`FindPanel.commit`): when the query's pattern changed, the match under
    /// the caret stays selected while it still matches, else the next one is selected. The app
    /// calls this each frame.
    pub fn follow_find(&mut self) {
        let mut moves = Vec::new();
        for (path, pane) in &mut self.panes {
            let (Some(bar), Some(doc)) = (pane.find.as_mut(), self.docs.docs.get(path)) else { continue };
            let query = bar.query();
            if query == bar.followed {
                continue;
            }
            bar.followed = query.clone();
            if !query.is_valid() {
                continue;
            }
            let from = doc.editor.selection().range().start;
            if let Some(m) = find::next_match(&bar.matches(doc).ranges, from, false) {
                moves.push((path.clone(), m));
            }
        }
        for (path, m) in moves {
            self.apply(&path, Command::Select(Selection { anchor: m.start, head: m.end }));
        }
    }

    /// Ctrl+G.
    pub fn open_goto(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.find = None;
            pane.goto.get_or_insert_with(|| TextEdit::new(""));
        }
    }

    /// Return in the go-to-line field: move there and close it, or keep it open when the entry
    /// names no line.
    pub fn go_to_line(&mut self, path: &str) -> bool {
        let (Some(doc), Some(pane)) = (self.docs.docs.get(path), self.panes.get(path)) else {
            return false;
        };
        let Some(field) = &pane.goto else { return false };
        let Some(at) = find::go_to_line(&doc.editor, &field.text) else {
            return false;
        };
        self.apply(path, Command::Select(Selection::caret(at)));
        if let Some(pane) = self.panes.get_mut(path) {
            pane.goto = None;
            pane.reveal = true;
        }
        true
    }

    /// The find or go-to-line field a handler edits.
    pub fn field(&mut self, path: &str, which: Field) -> &mut TextEdit {
        let pane = self.panes.get_mut(path);
        match (pane, which) {
            (Some(Pane { find: Some(bar), .. }), Field::Query) => &mut bar.query,
            (Some(Pane { find: Some(bar), .. }), Field::Replace) => &mut bar.replace,
            (Some(Pane { goto: Some(field), .. }), Field::GoTo) => field,
            _ => &mut self.spare,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Query,
    Replace,
    GoTo,
}
