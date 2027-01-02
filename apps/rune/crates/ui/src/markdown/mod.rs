//! Troupe's chat Markdown (`components/chat/chat-agent-prose.tsx` and its `chat-markdown-*`
//! plugins) on rune-kit's streaming [`Markdown`]: prose in the chat's type, code fences in a
//! framed card with Download and Copy, GFM tables in a framed card with Copy, Download and a
//! full-window view, images from the app's cache, bare file paths that open the file, and
//! `termul-plan` fences hidden.
//!
//! A reply renders as segments: runs of prose, runs of table lines and top-level code
//! fences, each its own `Markdown` keyed by its index. A stream only grows the last
//! segment or adds one after it, so earlier segments keep their keys, and a byte-at-a-time
//! stream ends on the same element tree as the whole reply drawn at once (`stream_tests.rs`).
//! New words draw on the frame they arrive. A chained word fade held the tail at alpha 0
//! (`pace_tests.rs`).

mod cards;
mod chips;
mod fences;
mod formulas;
mod gallery;
mod growing;
mod highlight;
mod kept;
mod links;
mod mermaid;
pub(crate) mod probe;
mod rendered;
mod segments;
mod style;
mod table;

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod fences_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod links_props_tests;
#[cfg(test)]
mod path_links_props_tests;
#[cfg(test)]
mod mermaid_tests;
#[cfg(test)]
mod rendered_tests;
#[cfg(test)]
mod pace_tests;
#[cfg(test)]
mod reveal_tests;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod seam_tests;
#[cfg(test)]
mod segments_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod links_utf8_tests;

use std::rc::Rc;

use rune::{El, Image, col, el, row, text};
use rune_kit::Markdown;
/// One window's part in the formulas its cards draw off the UI thread: its waker for when one is
/// ready, and whether any became ready since it last asked. Keep one per window.
pub use rune_kit::math::Client as Formulas;
use theme::Tokens;
use theme::icons as i;

pub use cards::{CardAsk, CardCall, CardEdit, CardHooks, CardPage, CardPageFace, CardReply, CardView, layer as card_layer};
pub use chips::{EXPLICIT_SCHEME, LinkChipView, bare_urls, rewrite_chips};
pub use fences::{PLAN_LANGUAGE, agent_prose, normalize_plan_fence_boundary, strip_empty_fences, strip_plan_fences};
pub use highlight::{highlighter, recut};
pub use growing::release_idle;
pub use kept::{Kept, kept_prose};
pub use links::{FILE_SCHEME, LinkTarget, classify, find_paths, link_file_paths};
pub use mermaid::{DIAGRAM_ZOOM, DiagramHooks, ZoomedDiagram, diagram_svg, diagram_zoom, fullscreen_fit, wake_on_web_diagrams};
pub(crate) use mermaid::diagram_controls;
pub use rendered::{Rendered, rendered_text};
pub use segments::{Segment, segments};
pub use style::{markdown_style, syntax_colour, syntax_theme};
pub use table::{TABLE_ZOOM, TABLE_ZOOM_COPY, ZoomedTable, table_csv, table_markdown, table_zoom};

use crate::type_::{MONO_TOUCH, MONO_XS, TEXT_TOUCH, TEXT_TOUCH_SEMIBOLD, TEXT_XS, TEXT_XS_SEMIBOLD};
use crate::{IconActionButton, IconActionSize, icon_action_group};
use crate::base::icon_swap::icon_swap_hover;

/// A press on a link: a file to open, a URL or a fragment.
pub type OnLink<S> = Rc<dyn Fn(&mut S, LinkTarget, &mut rune::Tx)>;
/// A right-click on a link: the destination and the press point.
pub type OnLinkSecondary<S> = Rc<dyn Fn(&mut S, &str, rune::PointerPress, &mut rune::Tx)>;
/// A request for a table's full-window view, with the table's own Markdown and what it draws.
pub type OnTableZoom<S> = Rc<dyn Fn(&mut S, ZoomedTable)>;
/// The app's picture for an image source, if it has one: in chat, an image source key (a
/// `data:` URL, an `https:` address or an absolute path, [`model::chat_media::ImageSource::key`]).
pub type Images = Rc<dyn Fn(&str) -> Option<Image>>;
/// The chip view for one bare web URL, or None to leave it a plain link.
pub type LinkChips = Rc<dyn Fn(&str, bool) -> Option<LinkChipView>>;
/// Reports one rendered chat message for link scanning (session, message,
/// whether the report is part of the visible-row snapshot).
pub type LinkScan = Rc<dyn Fn(&str, &model::acp::types::ChatMessage, bool)>;
/// Reports the row keys in the transcript's visible snapshot (session, keys); true when
/// it changed state the view reads.
pub type VisibleRows<S> = Rc<dyn Fn(&mut S, &str, Vec<String>) -> bool>;
/// A text download a Markdown action asks the app to start.
pub type OnDownload<S> = Rc<dyn Fn(&mut S, Download, &mut rune::Tx)>;
/// Whether one Copy button is showing its Copied tick in this frame.
pub type Copied = Rc<dyn Fn(&str) -> bool>;
/// How a link to a crew member draws as a mention chip.
#[derive(Clone)]
pub struct Mentions {
    /// The chip for a link's destination, or None for any other link.
    pub pill: Rc<dyn Fn(&str) -> Option<(rune::PillStyle, Option<rune::Pixels>)>>,
    /// Changes when a chip would look different, so a drawn reply is not drawn again before.
    pub key: u64,
}
/// Copies text and starts the Copy button's tick (`useMessageCopy`).
pub type OnCopy<S> = Rc<dyn Fn(&mut S, &str, String, &mut rune::Tx)>;
/// Opens a table Download menu anchored to its trigger.
pub type OnTableDownloadMenu<S> = Rc<dyn Fn(&mut S, TableDownload)>;
/// Opens a Mermaid Download menu anchored to its trigger.
pub type OnMermaidDownloadMenu<S> = Rc<dyn Fn(&mut S, MermaidDownload)>;

/// A text file a Markdown Download button saves (`downloadCodeFile`, the table downloads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub filename: String,
    pub contents: String,
    pub mime: String,
    /// The save dialog's title on desktop.
    pub title: String,
    /// The toast title when the download cannot start or write.
    pub error: String,
}

/// The table whose Download menu is open: the trigger key it anchors to and what renders it
/// (with the reply's reference definitions).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDownload {
    pub key: String,
    pub drawn: String,
}

/// The diagram whose Download menu is open: the trigger key it anchors to and its Mermaid
/// source (`ye()`'s default `diagram` file name is the app's to choose a format for).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MermaidDownload {
    pub key: String,
    pub source: String,
}

/// Whether the worker of a chat waits for the person, for the work row of a turn that runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waits {
    #[default]
    No,
    /// The row says so in place of "is working".
    InRow,
    /// A line beside what the person can press says so, and the row tells what was done.
    Beside,
}

/// What a reply's Markdown hands back to the app.
pub struct Hooks<S> {
    pub on_link: OnLink<S>,
    /// Right-click (or the context-menu key) on a link. None leaves the press alone.
    pub on_link_secondary: Option<OnLinkSecondary<S>>,
    pub on_table_zoom: OnTableZoom<S>,
    /// Starts a code or table download. Chat transcripts set it.
    pub on_download: Option<OnDownload<S>>,
    /// Copy-button tick lookup for this frame. Chat transcripts set it.
    pub copied: Option<Copied>,
    /// Copy with its tick. Chat transcripts set it; without it Copy still writes the clipboard.
    pub on_copy: Option<OnCopy<S>>,
    /// Opens the table Download format menu. Chat transcripts set it.
    pub on_table_download_menu: Option<OnTableDownloadMenu<S>>,
    /// Opens the Mermaid Download format menu. Chat transcripts set it.
    pub on_mermaid_download_menu: Option<OnMermaidDownloadMenu<S>>,
    pub images: Images,
    /// Link-chip lookup. Chat replies set it; Markdown outside chat leaves it None.
    pub link_chips: Option<LinkChips>,
    /// Rendered-message report for link scanning. Chat transcripts set it.
    pub link_scan: Option<LinkScan>,
    /// Visible transcript row keys. Chat transcripts set it.
    pub visible_rows: Option<VisibleRows<S>>,
    /// Chat images. Chat transcripts set it: a reply's image sources resolve as
    /// `chatMediaFromMarkdown` has them before `images` sees their key, and a shown image is
    /// a button that opens the viewer. Without it `images` gets each source as written.
    pub chat_media: Option<ChatMedia<S>>,
    /// The bubble chips' skill index and note colours. Chat transcripts set it.
    pub chips: Option<crate::chat::user_chips::ChipHooks>,
    /// The words of a crew member's "Hired" row, from its host time. A member's chat sets it;
    /// without it the marker reads as the user's message.
    pub hired: Option<Rc<dyn Fn(f64) -> String>>,
    /// Who answers in the chat, over the first row of each answer. A member's chat sets it.
    pub speaker: Option<Speaker<S>>,
    /// What stands under each answer once its turn left something. A member's chat sets it.
    pub noted: Option<Noted<S>>,
    /// What stands under the last answer is not known yet, so its actions wait and come in one frame
    /// with that.
    pub end_open: bool,
    /// The presses in the line of Copy under an answer. The chat a member has with the person sets it.
    pub beside: Option<Beside<S>>,
    /// What a person's message answers. A member's chat sets it.
    pub replied: Option<Replied<S>>,
    /// The switch markers, by id, where a new topic began and no agent changed. A member's chat has some.
    pub topics: Vec<String>,
    /// Whose chat this is, when a crew member has it: a turn's work row says their name.
    pub worker: Option<String>,
    pub worker_waits: Waits,
    /// What of the chat stands somewhere else as well, one line for each run. A member's chat sets
    /// it.
    pub folds: Option<crate::chat::folds::Folds<S>>,
    /// Where the chat and some of its messages are in the window. A member's chat sets it.
    pub watched: Option<crate::chat::watched::Watched<S>>,
    /// Mermaid pan, zoom and full-window views. Chat transcripts set it.
    pub diagrams: Option<DiagramHooks<S>>,
    /// Cards drawn from `openui` fences. Chat transcripts set it while the setting is on.
    pub cards: Option<CardHooks<S>>,
    /// A configured MCP server's icon, by the name a tool call parsed.
    /// None when that server has no resolved icon.
    pub mcp_icon: std::rc::Rc<dyn Fn(&str) -> Option<rune::Image>>,
    /// What the hooks' handlers capture besides the session and message (the chat's session,
    /// workspace and pane), so a cached subtree whose handlers would name another builds again.
    pub scope: Rc<str>,
    /// `on_link` gets every link but a `#fragment` as [`LinkTarget::Url`] with its href as
    /// written (query, fragment and scheme kept), for a confirm that shows what was pressed
    /// (the document view's `createExternalLinkClickExtension`). Chat leaves it off.
    pub href_as_written: bool,
    /// The body's size and line, where a surface sets its own (the subagent detail's 15/24);
    /// None keeps the chat's.
    pub body_font: Option<rune::TextStyle>,
    /// Members named in a reply. A group's conversation sets it.
    pub mentions: Option<Mentions>,
    /// Whether TeX between `$$` or in a `math` fence draws as a formula. A card's own text does.
    pub formulas: bool,
}

/// Draws who answers: from the id of the message it answers and the host time the answer began,
/// when they are known, and whether this is the phone shell.
pub type Speaker<S> = Rc<dyn Fn(&S, &'static Tokens, Option<&str>, Option<f64>, bool) -> El>;

/// Draws what an answer left behind, from the id of the message it answers and whether this is the
/// phone shell. None when there is nothing.
pub type Noted<S> = Rc<dyn Fn(&S, &'static Tokens, &str, bool) -> Option<El>>;

/// Draws the press that goes beside Copy and the one that ends the line, from the id of the answer,
/// whether it is the last row and whether this is the phone shell.
pub type Beside<S> = Rc<dyn Fn(&S, &'static Tokens, &str, bool, bool) -> [Option<El>; 2]>;

/// Draws what a person's message answers, as a quote, with the id of the message it leads to where
/// that has a row. None when it answers nothing.
pub type Replied<S> = Rc<dyn Fn(&S, &'static Tokens, &model::acp::types::ChatMessage, &dyn Fn(&str) -> bool, bool) -> Option<(El, Option<String>)>>;

/// How a chat reply's images resolve and open.
pub struct ChatMedia<S> {
    /// Opens the image viewer (`ImageLightbox`).
    pub open: crate::chat::attachments::OnImageOpen<S>,
    /// What a press on a message's picture that could not be read does.
    pub again: Option<crate::chat::picture::Again<S>>,
    /// The chat's folder: a relative image path reads from it.
    pub cwd: Option<String>,
    /// A subagent's own checkout, while its panel shows: its file links resolve there
    /// (`useRecordFilePathContext`).
    pub workspace: Option<String>,
    /// Inline video and audio. Without it a clip shows its alt text.
    pub clips: Option<crate::chat::playable::Clips<S>>,
    /// A decoded 1×1 picture so a video or audio image can be replaced by its player.
    /// None until that picture is ready. The image cache wakes the app when it is.
    pub mark: Option<rune::Image>,
    /// The message these images belong to. Two messages with the same video each get a player.
    pub message_id: Option<String>,
}

impl<S> Clone for ChatMedia<S> {
    fn clone(&self) -> Self {
        ChatMedia {
            open: self.open.clone(),
            again: self.again.clone(),
            cwd: self.cwd.clone(),
            workspace: self.workspace.clone(),
            clips: self.clips.clone(),
            mark: self.mark.clone(),
            message_id: self.message_id.clone(),
        }
    }
}

impl<S> Clone for Hooks<S> {
    fn clone(&self) -> Self {
        Hooks {
            on_link: self.on_link.clone(),
            on_link_secondary: self.on_link_secondary.clone(),
            on_table_zoom: self.on_table_zoom.clone(),
            on_download: self.on_download.clone(),
            copied: self.copied.clone(),
            on_copy: self.on_copy.clone(),
            on_table_download_menu: self.on_table_download_menu.clone(),
            on_mermaid_download_menu: self.on_mermaid_download_menu.clone(),
            images: self.images.clone(),
            link_chips: self.link_chips.clone(),
            link_scan: self.link_scan.clone(),
            visible_rows: self.visible_rows.clone(),
            chat_media: self.chat_media.clone(),
            chips: self.chips.clone(),
            hired: self.hired.clone(),
            speaker: self.speaker.clone(),
            noted: self.noted.clone(),
            end_open: self.end_open,
            beside: self.beside.clone(),
            replied: self.replied.clone(),
            topics: self.topics.clone(),
            worker: self.worker.clone(),
            worker_waits: self.worker_waits,
            folds: self.folds.clone(),
            watched: self.watched.clone(),
            diagrams: self.diagrams.clone(),
            cards: self.cards.clone(),
            mcp_icon: self.mcp_icon.clone(),
            scope: self.scope.clone(),
            href_as_written: self.href_as_written,
            body_font: self.body_font,
            mentions: self.mentions.clone(),
            formulas: self.formulas,
        }
    }
}

impl<S> Default for Hooks<S> {
    fn default() -> Self {
        Hooks {
            on_link: Rc::new(|_, _, _| {}),
            on_link_secondary: None,
            on_table_zoom: Rc::new(|_, _| {}),
            on_download: None,
            copied: None,
            on_copy: None,
            on_table_download_menu: None,
            on_mermaid_download_menu: None,
            images: Rc::new(|_| None),
            link_chips: None,
            link_scan: None,
            visible_rows: None,
            chat_media: None,
            chips: None,
            hired: None,
            speaker: None,
            noted: None,
            end_open: false,
            beside: None,
            replied: None,
            topics: Vec::new(),
            worker: None,
            worker_waits: Waits::No,
            folds: None,
            watched: None,
            diagrams: None,
            cards: None,
            mcp_icon: Rc::new(|_| None),
            scope: Rc::from(""),
            href_as_written: false,
            body_font: None,
            mentions: None,
            formulas: false,
        }
    }
}

/// The Markdown a reply draws from `raw`: plan fences gone, file paths linked and bare URLs as
/// their link chips. A whole-message excerpt reads this, so it says what the bubble says.
pub fn display_source<S>(raw: &str, streaming: bool, hooks: &Hooks<S>) -> String {
    let base = link_file_paths(&agent_prose(raw, streaming));
    match &hooks.link_chips {
        Some(chips) => {
            let chips = chips.clone();
            rewrite_chips(&base, !streaming, &mut move |url, resolve| chips(url, resolve))
        }
        None => base,
    }
}

/// An agent reply's prose: `raw` is the message text as the store holds it (plan fences and
/// all); `streaming` while the reply is still arriving. `key` names this reply's root.
pub fn prose<S: 'static>(t: &'static Tokens, key: &str, raw: &str, streaming: bool, hooks: &Hooks<S>) -> El {
    prose_in(t, key, raw, streaming, hooks, false)
}

/// [`prose`] for a transcript reply, inside its cached row with recording hooks
/// ([`probe::recording`]): while it streams, each settled segment is its own cached subtree, so
/// a token builds only the growing last one.
pub(crate) fn reply_prose<S: 'static>(t: &'static Tokens, key: &str, raw: &str, streaming: bool, hooks: &Hooks<S>) -> El {
    prose_in(t, key, raw, streaming, hooks, true)
}

fn prose_in<S: 'static>(t: &'static Tokens, key: &str, raw: &str, streaming: bool, hooks: &Hooks<S>, settle: bool) -> El {
    let runs = growing::runs(key, raw, streaming, hooks);
    let last = runs.len().saturating_sub(1);
    let mut blocks = Vec::with_capacity(runs.len());
    for (n, growing::Run { part, defs, top, digest }) in runs.into_iter().enumerate() {
        // Only the last segment is still being written. Every segment draws its words on this
        // frame: a fade would hold the tail invisible (`stream_reveal`).
        let live = Live { parse: streaming && n == last, fade: streaming };
        let build = || {
            // The other runs' definitions draw nothing; Copy and the full view keep the run's own text.
            let linked = |src: &str| format!("{defs}{src}");
            let block = match &*part {
                Segment::Prose(src) => prose_run(t, &format!("{key}-seg{n}"), linked(src), live, streaming, hooks),
                Segment::Table(src) => table::framed(t, src, &linked(src), live, hooks, &format!("{key}-table-{n}")),
                // A fence is its own card. Its text is not a prose run, so it is not parsed as one.
                Segment::Code(src) => {
                    let key = format!("{key}-seg{n}");
                    cards::fenced(t, &key, src, live, streaming, hooks)
                        .unwrap_or_else(|| prose_run(t, &key, src.clone(), Live { fade: false, ..live }, streaming, hooks))
                }
            };
            let block = block.key(format!("seg{n}"));
            if top > 0.0 { block.mt(top) } else { block }
        };
        blocks.push(if settle && streaming && n < last {
            let inputs = (digest.unwrap_or_else(|| probe::hash_of(&*part)), &*defs, top.to_bits(), live, probe::tokens_id(t));
            probe::cached(format!("seg{n}"), format!("{key}-seg{n}"), inputs, hooks, build)
        } else {
            build()
        });
    }
    col().key(key.to_owned()).w_full().min_w(0.0).children(blocks)
}

/// A thought's markdown (`.thought-markdown`): 12-point muted text, 15 on the phone, bold in the foreground
/// ink, headings at the body's size, code in a plain frame. `raw` is already shaped by
/// `thoughtMarkdown`.
pub fn thought_prose<S: 'static>(t: &'static Tokens, key: &str, raw: &str, streaming: bool, hooks: &Hooks<S>, phone: bool) -> El {
    let c = &t.colors;
    let (body, heading, code) = if phone { (TEXT_TOUCH, TEXT_TOUCH_SEMIBOLD, MONO_TOUCH) } else { (TEXT_XS, TEXT_XS_SEMIBOLD, MONO_XS) };
    let style = markdown_style(t)
        .text(c.muted_foreground)
        .body_font(body)
        .heading_font(1, heading)
        .heading_font(2, heading)
        .heading_font(3, heading)
        .inline_code_bg(c.muted.alpha(0.45))
        .code_block_font(code)
        .code_block_text(c.muted_foreground)
        .table_font(body);
    let md = markdown(t, link_file_paths(raw), streaming, hooks).render(&style);
    col().key(key.to_owned()).w_full().min_w(0.0).child(md)
}

/// Markdown on a card that takes the composer's place for a while, as written and without the
/// transcript's toolbars. The kit keeps no memo of its blocks: Rune parks a memo that left the
/// screen, and a debug build can fail its check of parked elements ("dead slot has non-empty
/// topo") when the next card comes.
pub(crate) fn card_prose<S: 'static>(t: &'static Tokens, key: &str, raw: &str, hooks: &Hooks<S>) -> El {
    // A capturing hook without a cache key turns the kit's memo off.
    let captured = Rc::new(());
    let md = markdown(t, raw.to_owned(), false, hooks)
        .on_inline_text(move |_, _| {
            let _ = &captured;
            Default::default()
        })
        .selectable(true)
        .render(&markdown_style(t));
    col().key(key.to_owned()).w_full().min_w(0.0).child(md)
}

/// How one segment of a reply is still arriving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Live {
    /// The segment's source is still growing: parse its unfinished tail (`parseIncompleteMarkdown`).
    pub parse: bool,
    /// The reply is streaming: table and code actions stay inert (`disabled={isAnimating}`).
    pub fade: bool,
}

/// Leave `md` without a word fade.
///
/// `Markdown::reveal` spaces new words 5.5–20 ms apart and holds each at alpha 0 until its
/// turn, then fades it for `--stream-fade` (350 ms). There is no cap. A stream faster than
/// the 5.5 ms floor never catches up. Measured before this stopped calling `reveal`: an
/// append of 300 words stayed fading for 120 frames (2.0 s), and 80 frames of 8 words were
/// still fading 129 frames (2.15 s) after the last chunk (`pace_tests`). React starts each
/// word within 320 ms (`MAX_WORD_DELAY_MS`) because its fade is a CSS opacity delay.
/// Streamdown's `maxBacklogMs` is the cap. This `reveal` call has no such argument, so a
/// streaming run keeps the toolkit default: words draw on the frame they arrive
/// (`with_reveal` uses `reveal(0)` while `streaming`). Reduced motion is that same path.
pub(crate) fn stream_reveal(_t: &Tokens, md: Markdown, _live: Live) -> Markdown {
    md
}

/// What a pressed `url` gives `on_link`: [`classify`]'s target, or with `as_written` the href
/// itself for anything but a fragment.
pub(crate) fn link_target(url: &str, as_written: bool) -> LinkTarget {
    match classify(url) {
        LinkTarget::Fragment(f) => LinkTarget::Fragment(f),
        _ if as_written => LinkTarget::Url(url.trim().strip_prefix(EXPLICIT_SCHEME).unwrap_or(url.trim()).to_owned()),
        target => target,
    }
}

/// The rune-kit `Markdown` for one prose run, with Troupe's hooks.
pub(crate) fn markdown<S: 'static>(t: &'static Tokens, src: String, streaming: bool, hooks: &Hooks<S>) -> Markdown {
    let link = hooks.on_link.clone();
    let as_written = hooks.href_as_written;
    let images = hooks.images.clone();
    let formulas = formulas::may_have_any(&src);
    let mut md = Markdown::new(src)
        .streaming(streaming)
        .on_link_tx(move |s: &mut S, url: &str, tx: &mut rune::Tx| {
            if tx.button() != rune::PointerButton::Middle {
                link(s, link_target(url, as_written), tx);
            }
        })
        .images(move |src| images(chips::image_source(src)))
        .highlighter(highlighter());
    if formulas {
        md = if hooks.formulas { formulas::drawn(md, t.colors.muted_foreground) } else { formulas::as_text(md) };
    }
    if let Some(secondary) = hooks.on_link_secondary.clone() {
        md = md.on_link_secondary(move |s: &mut S, url: &str, at, tx: &mut rune::Tx| {
            secondary(s, url.strip_prefix(EXPLICIT_SCHEME).unwrap_or(url), at, tx)
        });
    }
    if let Some(media) = hooks.chat_media.clone() {
        let images = hooks.images.clone();
        let cwd = media.cwd.clone();
        let clip_cwd = media.cwd.clone();
        let mark = media.mark.clone();
        md = md
            .images(move |src| {
                let raw = chips::image_source(src);
                // A video or audio image has to resolve to a picture or rune-kit draws the broken
                // glyph instead of letting `image_frame` swap in the player. On the web the
                // picture is ready a frame later; `Image::wait` cannot run there.
                if model::chat_media::markdown_clip(raw, "", clip_cwd.as_deref()).is_some() {
                    return mark.clone().filter(|image| image.is_ready());
                }
                model::chat_media::markdown_image(raw, cwd.as_deref()).and_then(|source| images(source.key()))
            })
            .image_frame(image_button(
                t,
                media.open,
                media.cwd,
                media.clips,
                media.message_id.clone().unwrap_or_default(),
            ));
    }
    if let Some(chips) = &hooks.link_chips {
        let chips = chips.clone();
        let accent = t.colors.primary;
        md = md
            .link_favicon(move |url| chips(url, true).and_then(|chip| chip.icon))
            .link_help(move |url| model::link_previews::is_http_url(url).then(|| url.to_owned()))
            .link_style(move |url| {
                if !model::link_previews::is_http_url(url) {
                    return None;
                }
                let span = rune::Span::new(0, 0).color(accent).underline(accent).weight(500.0);
                Some((span, rune::LinkPaint::new().color(accent).underline(accent)))
            });
    }
    if let Some(mentions) = hooks.mentions.clone() {
        let pill = mentions.pill;
        // A talk of the crew. A long word or link breaks at the edge of its column, and code and
        // tables keep their lines and scroll sideways.
        md = md.link_pill(move |url| pill(url)).link_pill_key(mentions.key).wrap_anywhere(true).scroll_wide(true);
    }
    md
}

/// `ImageLightbox`'s trigger around a shown reply image: a button named "Open image: alt"
/// that opens the viewer on that one image (`ChatImage`). A video or audio image is the
/// inline player instead.
impl<S> Hooks<S> {
    /// The same hooks, with `message_id` on the chat media, so that message's video is its own.
    pub fn for_message(&self, message_id: &str) -> Self {
        let mut hooks = self.clone();
        if let Some(media) = hooks.chat_media.as_mut() {
            media.message_id = Some(message_id.to_owned());
        }
        hooks
    }
}

fn image_button<S: 'static>(
    t: &'static Tokens,
    open: crate::chat::attachments::OnImageOpen<S>,
    cwd: Option<String>,
    clips: Option<crate::chat::playable::Clips<S>>,
    message_id: String,
) -> impl Fn(El, &rune_kit::markdown::ImageFrame<'_>) -> El + 'static {
    move |shown: El, frame: &rune_kit::markdown::ImageFrame<'_>| {
        let raw = chips::image_source(frame.src);
        if let Some(clip) = model::chat_media::markdown_clip(raw, frame.alt, cwd.as_deref()) {
            let Some(clips) = &clips else { return shown };
            let element_key = match (&clip.kind, &clip.source) {
                (model::chat_media::ClipKind::Video, model::chat_media::ClipSource::Web(_)) => {
                    crate::chat::playable::page_key(&message_id, clip.source.key())
                }
                _ => clip.source.key().to_owned(),
            };
            let face = (clips.face)(&clip, &message_id);
            return crate::chat::playable::view(t, &element_key, &clip, face, &clips.play, false).unwrap_or(shown);
        }
        // Only an image showing its picture is framed, so its source resolved.
        let Some(source) = model::chat_media::markdown_image(raw, cwd.as_deref()) else { return shown };
        let image = model::chat_media::ChatImage { name: frame.alt.to_owned(), source };
        let open = open.clone();
        let alt = if frame.alt.is_empty() { "Image preview" } else { frame.alt };
        shown.role("button").label(format!("Open image: {alt}")).on_press(move |s: &mut S| open(s, vec![image.clone()], 0))
    }
}

fn prose_run<S: 'static>(t: &'static Tokens, key: &str, src: String, live: Live, streaming: bool, hooks: &Hooks<S>) -> El {
    if hooks.chat_media.is_some() && gallery::has_strip(&src) {
        return gallery::view(t, key, &src, live, streaming, hooks);
    }
    render_markdown(t, key, src, live, streaming, hooks)
}

pub(super) fn render_markdown<S: 'static>(t: &'static Tokens, key: &str, src: String, live: Live, streaming: bool, hooks: &Hooks<S>) -> El {
    let mut style = markdown_style(t);
    if let Some(body) = hooks.body_font {
        style = style.body_font(body);
    }
    if hooks.link_chips.is_some() {
        style = style.link_icons(14.0, 4.0);
    }
    // Selectable as one selection with the rest of the transcript (`SelectionContextLayer`).
    let code_hooks = hooks.clone();
    let code_key = key.to_owned();
    let diagram_hooks = hooks.clone();
    let diagram_key = key.to_owned();
    stream_reveal(t, markdown(t, src, live.parse, hooks), live)
        .selectable(true)
        .code_frame(move |card, frame| {
            if frame.language == Some(PLAN_LANGUAGE) {
                return el().a11y_hidden();
            }
            code_card::<S>(t, card, frame.index, frame.language.unwrap_or(""), frame.source.to_owned(), frame.open || streaming, &code_key, &code_hooks, None)
        })
        .diagram_frame(move |card, frame| {
            let key = format!("{diagram_key}-{}", frame.index);
            let (stage, fullscreen) = match &diagram_hooks.diagrams {
                Some(d) => mermaid::inline(t, card, &key, frame.source, frame.open || streaming, d),
                None => (card, None),
            };
            code_card::<S>(t, stage, frame.index, "mermaid", frame.source.to_owned(), frame.open || streaming, &diagram_key, &diagram_hooks, fullscreen)
        })
        .render(&style)
}

/// A press that copies `text` to the clipboard.
pub(crate) fn copies<S: 'static>(text: String) -> impl Fn(&mut S, &mut rune::Tx) + 'static {
    move |_: &mut S, tx: &mut rune::Tx| tx.copy(text.clone())
}

/// A Copy action with the web client's Copied tick: the glyph cross-fades to a success Check
/// and the label reads Copied while `hooks.copied` says the key is fresh. A `disabled` Copy
/// (a streaming reply) is dimmed and inert, as the web client's `disabled={isAnimating}`.
pub(crate) fn copy_button<S: 'static>(t: &'static Tokens, size: IconActionSize, key: &str, text: String, hooks: &Hooks<S>, disabled: bool) -> El {
    if disabled {
        return IconActionButton::new(&i::COPY, "Copy").size(size).disabled(true).build(t).key(format!("{key}-action"));
    }
    let copied = hooks.copied.as_ref().is_some_and(|copied| copied(key));
    let (glyph, state, ink) = if copied { (&i::CHECK, "copied", t.colors.success) } else { (&i::COPY, "copy", t.colors.muted_foreground) };
    let label = if copied { "Copied" } else { "Copy" };
    let button = IconActionButton::new(glyph, label)
        .size(size)
        .icon_element(icon_swap_hover(glyph, state, 14.0, ink, (!copied).then_some(t.colors.foreground)))
        .build(t)
        .key(format!("{key}-action"));
    if let Some(copy) = hooks.on_copy.clone() {
        let key = key.to_owned();
        button.on_press(move |s: &mut S, tx: &mut rune::Tx| copy(s, &key, text.clone(), tx))
    } else {
        button.on_press(copies::<S>(text))
    }
}

/// A fenced block's source as a file: Troupe's `CodeDownloadAction`, where the fence language
/// itself is the extension.
pub(crate) fn code_download(language: &str, source: String) -> Download {
    let ext = if language.is_empty() || language == "text" { "txt" } else { language };
    Download {
        filename: format!("file.{ext}"),
        contents: source,
        mime: "text/plain;charset=utf-8".to_owned(),
        title: "Save code".to_owned(),
        error: "Failed to download".to_owned(),
    }
}

/// Streamdown's `CodeBlock`: a rounded card with the language and the Download and Copy
/// buttons over the code (or a diagram), which sits in its own inset panel.
#[allow(clippy::too_many_arguments)]
fn code_card<S: 'static>(
    t: &'static Tokens,
    code: El,
    index: usize,
    language: &str,
    source: String,
    open: bool,
    parent_key: &str,
    hooks: &Hooks<S>,
    fullscreen: Option<El>,
) -> El {
    let c = &t.colors;
    let download = IconActionButton::new(&i::DOWNLOAD, "Download")
        .size(IconActionSize::Sm)
        .disabled(open)
        .build(t);
    let trigger = format!("code-download-{parent_key}-{index}");
    let download = if open || source.is_empty() {
        download
    } else if language == "mermaid" && hooks.on_mermaid_download_menu.is_some() {
        let open_menu = hooks.on_mermaid_download_menu.clone().expect("checked above");
        let menu = MermaidDownload { key: trigger, source: source.clone() };
        download.key(menu.key.clone()).on_press(move |s: &mut S| open_menu(s, menu.clone()))
    } else if let Some(save) = hooks.on_download.clone() {
        let file = code_download(language, source.clone());
        download.key(trigger).on_press(move |s: &mut S, tx: &mut rune::Tx| save(s, file.clone(), tx))
    } else {
        download
    };
    let copy = if open {
        IconActionButton::new(&i::COPY, "Copy").size(IconActionSize::Sm).disabled(true).build(t)
    } else {
        let copy_key = format!("copy:{parent_key}:code:{index}");
        copy_button(t, IconActionSize::Sm, &copy_key, source, hooks, false)
    };
    let mut buttons = vec![download, copy];
    // A diagram's View fullscreen follows Copy (`mermaid-block-actions`).
    buttons.extend(fullscreen);
    col()
        .w_full()
        .my(16.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .padding(8.0)
        .child(
            row()
                .h(32.0)
                .pl(4.0)
                .items_center()
                .child(
                    text(if language.is_empty() { "text".to_owned() } else { language.to_owned() })
                        .font(MONO_XS)
                        .color(c.muted_foreground)
                        .grow(1.0),
                )
                .child(icon_action_group(t, false, buttons)),
        )
        .child(el().h(8.0))
        .child(col().key(code_key(index, language)).w_full().radius(6.0).fill(crate::glass::well(t, c.background)).border(1.0, c.border).clip_rounded(6.0).child(code))
}

/// The key of a code block's inset panel: its place and its language, so a text selection
/// inside one block can tell its language from its path ([`code_language`]).
fn code_key(index: usize, language: &str) -> String {
    let language: String = language.chars().filter(|c| c.is_ascii_alphanumeric() || "_+#.-".contains(*c)).collect();
    format!("{CODE_KEY}{index}~{language}")
}

const CODE_KEY: &str = "code-";

/// The language of the one code block holding every path, or None when a path sits outside
/// code blocks or the paths span two blocks (`readMessageSelection`'s code body check).
pub fn code_language<'a>(paths: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut found: Option<(&str, &str)> = None;
    for path in paths {
        let block = code_block_of(path)?;
        match found {
            None => found = Some(block),
            Some((prefix, _)) if prefix == block.0 => {}
            Some(_) => return None,
        }
    }
    found.map(|(_, language)| language.to_owned())
}

/// The path up to a code block's panel and its language.
fn code_block_of(path: &str) -> Option<(&str, &str)> {
    let mut at = 0;
    for segment in path.split('/') {
        let end = at + segment.len();
        if let Some((_, language)) = segment.strip_prefix(CODE_KEY).and_then(|rest| rest.split_once('~')) {
            return Some((&path[..end], language));
        }
        at = end + 1;
    }
    None
}
