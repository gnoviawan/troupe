//! The code editor tab (`components/editor/EditorPanel.tsx` with `CodeEditor`): the file's text
//! with its gutter, caret, selection, syntax colours and soft wrap, the find and replace widget,
//! go to line, and the draft conflict bar.
//!
//! [`Editors`] is the state the app keeps: the model's open files (`model::editor`) plus each
//! tab's view state. Its methods are the user's actions; [`Editors::effects`] collects what
//! needs the server (reads and writes), which the app drains. [`view`] draws one file.

mod document;
mod frontmatter;
mod keys;
mod markdown;
mod outline;
mod outline_menu;
pub mod outline_progress;
mod toc;
mod unavailable;
mod view;
mod view_find;

#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod press_tests;
#[cfg(test)]
mod frontmatter_tests;
#[cfg(test)]
mod keymap_tests;
#[cfg(test)]
mod outline_progress_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unavailable_tests;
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
pub use toc::{Toc, TocSettings};
pub use view::{LINE, PreviewHost, surface_key, view, view_with};
pub(crate) use unavailable::unavailable;

/// The find widget over the editor's top right (`FindPanel` in `codemirror-find.tsx`).
#[derive(Default)]
pub struct FindBar {
    pub query: TextEdit,
    pub replace: TextEdit,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// [`Query::words`] of the file.
    words: &'static str,
    /// The replace row shows (Ctrl+H).
    pub replacing: bool,
    /// The query the selection last followed (find as you type).
    followed: Query,
    /// The matches and the buffer version and query they were read for.
    matches: RefCell<Option<(Version, Query, Matches)>>,
}

impl FindBar {
    #[must_use]
    pub fn query(&self) -> Query {
        Query {
            text: self.query.text.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            words: self.words,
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

/// How the view follows a caret that a key press in the text didn't move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Just into view (Find).
    Near,
    /// The middle of the code, or the top of the document (a file opened at a line).
    Jump,
}

/// One editor tab's view state.
pub struct Pane {
    pub highlights: RefCell<Highlights>,
    pub find: Option<FindBar>,
    /// The bar that was closed last: find opens with its query again.
    closed_find: Option<FindBar>,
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
    /// The caret went somewhere on its own, and [`Editors::show_revealed`] has to show it.
    pub show: Option<Show>,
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
    /// The document surface's width: the pane without the outline beside it.
    pub surface: f32,
    /// Opening lines the user folded (`foldState`).
    pub closed: BTreeSet<usize>,
    /// Bumped when `closed` changes, so the virtual rows measure their new height.
    pub fold_gen: u64,
    /// Fold ranges for the buffer version they were read at.
    fold_cache: RefCell<Option<(Version, Vec<troupe_editor::fold::Span>)>>,
    /// How the file is read for them.
    lex: troupe_editor::fold::Lex,
    /// The toolbar's word count and read time, for the buffer version counted.
    stats: RefCell<Option<(Version, model::editor::stats::Stats)>>,
}

impl Pane {
    fn new(path: &str) -> Self {
        Self {
            highlights: RefCell::new(Highlights::for_path(path)),
            find: None,
            closed_find: None,
            goto: None,
            preedit: None,
            columns: 0,
            page: 20,
            reveal: false,
            show: None,
            markdown: is_markdown(path),
            svg: is_svg(path),
            preview: is_markdown(path) || is_svg(path),
            html: model::editor::html_preview::is_html(path),
            html_mode: HtmlMode::default(),
            blocks: RefCell::new(None),
            washes: RefCell::new(None),
            toc: Toc::default(),
            width: 0.0,
            surface: 0.0,
            closed: BTreeSet::new(),
            fold_gen: 0,
            fold_cache: RefCell::new(None),
            lex: troupe_editor::fold::Lex::for_path(path),
            stats: RefCell::new(None),
        }
    }

    /// Fold ranges of `doc`, read again only when the text changed.
    pub fn fold_spans(&self, doc: &store::Doc) -> Vec<troupe_editor::fold::Span> {
        let revision = doc.version();
        let mut cache = self.fold_cache.borrow_mut();
        if let Some((v, spans)) = cache.as_ref()
            && *v == revision
        {
            return spans.clone();
        }
        let spans = troupe_editor::fold::spans_with(doc.editor.rope(), self.fold_lex());
        *cache = Some((revision, spans.clone()));
        spans
    }

    /// An edit of `delta` lines at `edit_line` moves folds that start below it.
    /// `move_line` is set when the edit is at column 0, so the fold on that line moves too.
    fn shift_closed(&mut self, edit_line: usize, delta: isize, move_line: bool) {
        if delta == 0 {
            return;
        }
        let moves = |start: usize| if move_line { start >= edit_line } else { start > edit_line };
        let next: BTreeSet<usize> = self
            .closed
            .iter()
            .filter_map(|start| {
                if moves(*start) {
                    start.checked_add_signed(delta).filter(|n| moves(*n))
                } else {
                    Some(*start)
                }
            })
            .collect();
        if next != self.closed {
            self.closed = next;
            self.fold_gen = self.fold_gen.wrapping_add(1);
        }
    }

    /// Move folds for one edit, then drop a fold the caret landed in or that no longer exists.
    fn retarget_closed(&mut self, edit_line: usize, delta: isize, move_line: bool, caret: usize, spans: &[troupe_editor::fold::Span]) {
        self.shift_closed(edit_line, delta, move_line);
        let before = self.closed.len();
        self.closed.retain(|start| {
            spans.iter().find(|s| s.start == *start).is_some_and(|s| caret <= s.start || caret >= s.end)
        });
        if self.closed.len() != before {
            self.fold_gen = self.fold_gen.wrapping_add(1);
        }
    }

    fn fold_lex(&self) -> troupe_editor::fold::Lex {
        self.lex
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

    /// `doc`'s word count and read time, counted again only when the text changed.
    pub fn stats(&self, doc: &store::Doc) -> model::editor::stats::Stats {
        let revision = doc.version();
        let mut cache = self.stats.borrow_mut();
        if let Some((r, stats)) = cache.as_ref()
            && *r == revision
        {
            return *stats;
        }
        let stats = model::editor::stats::document_stats(&doc.editor.text());
        *cache = Some((revision, stats));
        stats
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
    /// In-progress front matter fields, by file path (`FrontmatterProperties`).
    pub fm: BTreeMap<String, frontmatter::File>,
    /// Files someone asked to save (Ctrl+S, the toolbar, a dialog's Save) since the app last
    /// took them: such a save toasts, even when it waits behind an auto save.
    pub asked: BTreeSet<String>,
    /// The document view's Mermaid views, by diagram key (`PanZoom`).
    pub diagram_views: BTreeMap<String, model::diagram_view::PanZoom>,
}

/// A Save file binding as the app's shortcuts hold it, and whether a key fires it (the
/// workspace's capture-phase `handleSaveShortcut`). Mod-s saves as well, as CodeMirror's keymap
/// keeps it.
#[derive(Clone)]
pub struct SaveShortcut {
    pub binding: String,
    pub matches: std::rc::Rc<dyn Fn(&rune::KeyEvent) -> bool>,
}

/// The line a text change starts on, and whether that change is at column 0.
fn changed_line(before: &troupe_editor::Rope, after: &troupe_editor::Rope) -> (usize, bool) {
    let pre = common_prefix(before, after);
    if pre >= before.len_chars() {
        return (before.len_lines(), false);
    }
    let line = before.char_to_line(pre);
    (line, pre == before.line_to_char(line))
}

fn common_prefix(before: &troupe_editor::Rope, after: &troupe_editor::Rope) -> usize {
    let n = before.len_chars().min(after.len_chars());
    let mut i = 0;
    while i < n {
        let step = (n - i).min(256);
        if before.slice(i..i + step) != after.slice(i..i + step) {
            let mut j = 0;
            while j < step && before.char(i + j) == after.char(i + j) {
                j += 1;
            }
            return i + j;
        }
        i += step;
    }
    n
}

/// A load, refresh, or kept draft replaces the buffer outside [`Editors::apply`].
fn buffer_replaced(docs: &store::Docs, event: &Event) -> Option<String> {
    match event {
        Event::Loaded { path, result: Ok(_) } => Some(path.clone()),
        Event::ResolveDraft { path, keep_draft: true } => Some(path.clone()),
        Event::Refreshed { path, result: Ok(_) } => {
            let doc = docs.docs.get(path)?;
            let kept = doc.is_dirty() || doc.draft_conflict.is_some() || doc.saving.is_some() || doc.load == store::Load::Loading;
            (!kept).then(|| path.clone())
        }
        _ => None,
    }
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
        let mut replaced = buffer_replaced(&self.docs, &event);
        // An earlier tab's save can replace the text of this one.
        let landed = match &event {
            Event::Written { path, .. } | Event::ReadBack { path, .. } => self.docs.docs.get(path).map(|doc| (path.clone(), doc.version().0)),
            _ => None,
        };
        let touched = match &event {
            Event::Rename { from, to } => (Some(from.clone()), Some(to.clone())),
            Event::Open { path, .. }
            | Event::Loaded { path, .. }
            | Event::Save { path }
            | Event::Written { path, .. }
            | Event::ResolveDraft { path, .. }
            | Event::Reload { path }
            | Event::Refreshed { path, .. }
            | Event::Overwrite { path }
            | Event::ReadBack { path, .. }
            | Event::Close { path } => (None, Some(path.clone())),
        };
        let saving: Vec<String> = self.docs.docs.iter().filter(|(_, doc)| doc.saving.is_some()).map(|(path, _)| path.clone()).collect();
        let fx = store::step(&mut self.docs, event, self.now);
        if let Some((path, loads)) = landed
            && self.docs.docs.get(&path).is_some_and(|doc| doc.version().0 != loads)
        {
            replaced = Some(path);
        }
        for effect in &fx {
            if let Effect::Saved { path, .. } = effect
                && saving.iter().any(|saved| saved == path)
            {
                self.saved_until.insert(path.clone(), self.now + 1500.0);
            }
        }
        self.effects.extend(fx);
        if let Some(path) = &replaced {
            self.drop_folds(path);
        }
        if let Some(from) = touched.0 {
            self.fm.remove(&from);
        }
        if let Some(path) = touched.1 {
            self.sync_frontmatter_path(&path);
        }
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
            pane.show = Some(Show::Jump);
        }
    }

    fn show_found(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.show = Some(Show::Near);
        }
    }

    /// Scrolls to where [`Self::reveal_line`] or Find went, once `path` is on screen.
    pub fn show_revealed(&mut self, path: &str, tx: &mut rune::Tx) -> bool {
        let Some(show) = self.panes.get_mut(path).and_then(|pane| pane.show.take()) else { return false };
        log::debug!("[editor] scroll to the caret: {show:?}");
        view::show_caret(self, path, show == Show::Jump, tx);
        true
    }

    /// Opens `path` (an editor tab mounted), with the draft the record kept for it.
    pub fn open(&mut self, path: &str, draft: Option<Draft>) {
        self.panes.entry(path.to_owned()).or_insert_with(|| Pane::new(path));
        self.step(Event::Open { path: path.to_owned(), draft });
    }

    pub fn close(&mut self, path: &str) {
        self.panes.remove(path);
        self.lines.remove(path);
        // A diagram's pan and zoom belong to its file: React's preview drops them on close.
        // Keys are `editor-diagram-<path>-<ordinal>-<frame>`; what follows the path's
        // separator is the ordinal, so a file named `<name>-x.md` keeps its own views.
        let prefix = format!("editor-diagram-{path}-");
        let before = self.diagram_views.len();
        self.diagram_views.retain(|key, _| match key.strip_prefix(&prefix) {
            Some(rest) => !rest.chars().all(|c| c.is_ascii_digit() || c == '-'),
            None => true,
        });
        if self.diagram_views.len() != before {
            log::info!("[editor] diagram views dropped with their file");
        }
        if self.focused.as_deref() == Some(path) {
            self.focused = None;
        }
        if self.toc_menu.as_deref() == Some(path) {
            self.toc_menu = None;
        }
        self.step(Event::Close { path: path.to_owned() });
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
        self.asked.insert(path.to_owned());
        self.step(Event::Save { path: path.to_owned() });
    }

    /// Runs `command` on `path`'s buffer, unless the buffer is read-only. Returns whether
    /// anything changed.
    pub fn apply(&mut self, path: &str, command: Command) -> bool {
        let has_folds = self.panes.get(path).is_some_and(|p| !p.closed.is_empty());
        let text_edit = !matches!(
            command,
            Command::Move { .. }
                | Command::Select(_)
                | Command::Press { .. }
                | Command::Drag(_)
                | Command::SelectAll
                | Command::SelectLine
                | Command::MatchBracket(_)
        );
        let now = self.now / 1000.0;
        let (changed, fold_touch) = {
            let Some(doc) = self.docs.docs.get_mut(path) else {
                return false;
            };
            if text_edit && doc.read_only() {
                return false;
            }
            let lex = self.panes.get(path).map(|pane| pane.fold_lex()).unwrap_or_else(troupe_editor::fold::Lex::c_like);
            // History stores the whole rope, not the edited line. The changed
            // line is where the before and after text first differ.
            let before = has_folds.then(|| doc.editor.rope().clone());
            doc.editor.set_language(troupe_editor::highlight::language_for_path(path));
            let changed = doc.editor.apply(command, now);
            let fold_touch = if changed && let Some(before) = before {
                let after = doc.editor.rope();
                let (edit_line, move_line) = changed_line(&before, after);
                let delta = after.len_lines() as isize - before.len_lines() as isize;
                let caret = after.char_to_line(doc.editor.selection().head);
                let spans = troupe_editor::fold::spans_with(after, lex);
                Some((edit_line, delta, move_line, caret, spans))
            } else {
                None
            };
            (changed, fold_touch)
        };
        if changed && let Some(pane) = self.panes.get_mut(path) {
            pane.reveal = true;
            if let Some((edit_line, delta, move_line, caret, spans)) = fold_touch {
                pane.retarget_closed(edit_line, delta, move_line, caret, &spans);
            }
        }
        if changed && text_edit {
            self.sync_frontmatter_path(path);
        }
        changed
    }

    /// The gutter click on `line` (`foldGutter`): fold its region, or open it.
    pub fn toggle_fold(&mut self, path: &str, line: usize) {
        let spans = {
            let Some(doc) = self.docs.docs.get(path) else { return };
            troupe_editor::fold::spans_with(doc.editor.rope(), self.panes.get(path).map(|pane| pane.fold_lex()).unwrap_or_else(troupe_editor::fold::Lex::c_like))
        };
        let Some(span) = troupe_editor::fold::opening(&spans, line) else { return };
        let Some(pane) = self.panes.get_mut(path) else { return };
        if !pane.closed.remove(&span.start) {
            pane.closed.insert(span.start);
        }
        pane.fold_gen = pane.fold_gen.wrapping_add(1);
    }

    /// A press at char offset `at`; with `extend`, the selection grows to it.
    pub fn press(&mut self, path: &str, at: usize, extend: bool) {
        self.focused = Some(path.to_owned());
        let at = self.docs.docs.get(path).map_or(at, |doc| doc.editor.whole_character(at));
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
            // `defaultQuery`: a long selection is no query, and a line break is written as one types it.
            .filter(|s| s.encode_utf16().count() <= 100)
            .map(|s| s.replace('\n', "\\n"))
            .unwrap_or_default();
        let Some(pane) = self.panes.get_mut(path) else {
            return;
        };
        pane.goto = None;
        let mut bar = pane.find.take().or_else(|| pane.closed_find.take()).unwrap_or_default();
        bar.words = troupe_editor::word_characters(troupe_editor::highlight::language_for_path(path));
        bar.replacing |= replacing;
        if !seed.is_empty() {
            bar.query.replace_text(seed);
        }
        // Opening it moves no selection.
        bar.followed = bar.query();
        pane.find = Some(bar);
    }

    pub fn close_find(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.closed_find = pane.find.take().or(pane.closed_find.take());
            pane.goto = None;
        }
    }

    /// Enter in find, or its arrows: select the next (or previous) match from the caret.
    pub fn find_step(&mut self, path: &str, forward: bool) {
        let (Some(doc), Some(pane)) = (self.docs.docs.get(path), self.panes.get(path)) else {
            return;
        };
        let Some(bar) = &pane.find else { return };
        if let Some(next) = find::next_match(&doc.editor, &bar.query(), !forward) {
            self.apply(path, Command::Select(Selection { anchor: next.start, head: next.end }));
            self.show_found(path);
        }
    }

    pub fn replace_next(&mut self, path: &str) {
        let now = self.now / 1000.0;
        let before = self.docs.docs.get(path).map(|doc| (doc.version(), doc.editor.selection().range()));
        let has_folds = self.panes.get(path).is_some_and(|p| !p.closed.is_empty());
        let fold_touch = {
            let Some(doc) = self.docs.docs.get_mut(path) else { return };
            let Some(pane) = self.panes.get(path) else { return };
            let Some(bar) = &pane.find else { return };
            if doc.read_only() {
                return;
            }
            let edit_line = doc.editor.rope().char_to_line(doc.editor.selection().range().start);
            let before_lines = doc.editor.len_lines();
            let lex = pane.fold_lex();
            let replaced = find::replace_next(&mut doc.editor, &bar.query(), &bar.replace.text.clone(), now);
            // A miss still selects the next match. That selection can sit inside a fold.
            has_folds.then(|| {
                let delta = if replaced { doc.editor.len_lines() as isize - before_lines as isize } else { 0 };
                let caret = doc.editor.rope().char_to_line(doc.editor.selection().head);
                let spans = troupe_editor::fold::spans_with(doc.editor.rope(), lex);
                (edit_line, delta, caret, spans)
            })
        };
        if let Some(pane) = self.panes.get_mut(path) {
            pane.reveal = true;
            // Without a match nothing happened, and the view stays where it was scrolled to.
            if self.docs.docs.get(path).map(|doc| (doc.version(), doc.editor.selection().range())) != before {
                pane.show = Some(Show::Near);
            }
            if let Some((edit_line, delta, caret, spans)) = fold_touch {
                pane.retarget_closed(edit_line, delta, false, caret, &spans);
            }
        }
    }

    pub fn replace_all(&mut self, path: &str) {
        let now = self.now / 1000.0;
        let n = {
            let Some(doc) = self.docs.docs.get_mut(path) else { return };
            let Some(pane) = self.panes.get(path) else { return };
            let Some(bar) = &pane.find else { return };
            if doc.read_only() {
                return;
            }
            find::replace_all(&mut doc.editor, &bar.query(), &bar.replace.text.clone(), now)
        };
        if n > 0 {
            // One delta cannot describe edits at several lines. Drop the folds.
            self.drop_folds(path);
        }
        if let Some(pane) = self.panes.get_mut(path) {
            pane.reveal = true;
        }
        self.effects.push(Effect::Log { level: Level::Info, message: format!("editor replace all: {n} matches") });
    }

    /// A reload or a draft restore replaced the buffer, so the old fold lines no longer apply.
    fn drop_folds(&mut self, path: &str) {
        let Some(pane) = self.panes.get_mut(path) else { return };
        if pane.closed.is_empty() {
            return;
        }
        pane.closed.clear();
        pane.fold_gen = pane.fold_gen.wrapping_add(1);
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
            let from = doc.editor.selection().range().start;
            if let Some(m) = find::match_from(doc.editor.rope(), &query, from) {
                moves.push((path.clone(), m));
            }
        }
        for (path, m) in moves {
            self.apply(&path, Command::Select(Selection { anchor: m.start, head: m.end }));
            self.show_found(&path);
        }
    }

    /// Ctrl+G.
    pub fn open_goto(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.closed_find = pane.find.take().or(pane.closed_find.take());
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
