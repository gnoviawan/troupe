//! What an open file looks like: a window over the page on a big screen, the whole screen of a phone.
//! The frame has its size before anything of the file is here, so nothing moves when it comes.

use std::rc::Rc;

use model::crew_table::{self, Letters};
use model::crew_viewer::{self as say, Shown, Trouble};
use rune::{Align, El, ScrollSpec, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::markdown::{Hooks, LinkTarget, TABLE_ZOOM, ZoomedTable};
use ui::overlay::ModalSurface as _;
use ui::overlay::mobile_sheet::safe_area_bottom;
use ui::paint::{clipped, shadows};
use ui::type_::{MONO_SM, MONO_TOUCH};
use ui::viewers::Viewers;
use ui::{Button, ButtonSize, ButtonVariant, ThinBar as _};

use super::about::{folder_actions_offered, folder_label};
use super::local_time;
use super::talk::Look;
use super::viewer::{Open, Since, Stage, VIEWER};
use crate::{State, explorer_host};

#[path = "viewer_table.rs"]
mod table;

/// The window on a big screen: at most this wide, and this far from every edge.
const WIDEST: f32 = 880.0;
const MARGIN: f32 = 40.0;
/// Lines longer than this are hard to read.
const MEASURE: f32 = 720.0;
const HEADER: f32 = 56.0;

struct Frame<'a> {
    s: &'a State,
    t: &'static Tokens,
    open: &'a Open,
    look: Look,
}

/// Draws the open file, when there is one.
pub(crate) fn layer(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(open) = s.crew_ui.viewer.open().filter(|_| s.overlays.is_open(VIEWER)) else { return };
    let c = &t.colors;
    let frame = Frame { s, t, open, look: Look { t, phone } };
    let content = col().h_full().child(frame.header()).child(frame.body()).children(frame.note());
    let panel = el().key("crew-viewer").role("dialog").label(open.file.name.clone()).fill(c.background);
    if phone {
        let page = panel.child(content.w_full()).absolute(0.0, 0.0).w_full().h_full().pb(safe_area_bottom());
        layer.push(page.transition(Transition::none()).modal_surface(false, State::close_open_file));
        return;
    }
    let (w, h) = ((window.0 - 2.0 * MARGIN).clamp(0.0, WIDEST), (window.1 - 2.0 * MARGIN).max(0.0));
    let card = clipped(panel.size(w, h).border(1.0, c.border), 16.0, content);
    let card = shadows(card, &t.shadows.elevation_lg).modal_surface(true, State::close_open_file);
    let whole = |key: &'static str| el().key(key).absolute(0.0, 0.0).w_full().h_full().transition(Transition::none());
    layer.push(whole("crew-viewer-scrim").fill(c.overlay.alpha(0.9)).a11y_hidden());
    layer.push(whole("crew-viewer-layer").child(col().w_full().h_full().center().child(card)));
}

/// In the picture viewer, while a file that was opened here is on its way: its name, and that it comes.
pub(crate) fn picture_coming(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(file) = s.crew_ui.viewer.picture() else { return };
    let place = file.places.first().map_or("", String::as_str);
    let is_here = s.session.chat.images.as_ref().and_then(|store| store.kept(place)).is_some_and(|image| image.is_ready());
    let Some([w, h]) = rune::memo::layout_size("overlay-root").filter(|_| !is_here) else { return };
    // Small and in the middle, so that a press beside it still reaches the picture viewer.
    let (width, height) = ((w - 32.0).min(280.0), 64.0);
    let look = Look { t, phone };
    layer.push(
        col()
            .key("crew-viewer-picture-coming")
            .role("status")
            .absolute((w - width) / 2.0, (h - height) / 2.0)
            .size(width, height)
            .center()
            .gap(12.0)
            .child(ui::Spinner::new().size(20.0).decorative().build(t.colors.foreground, false))
            .child(name(&file.name, look, look.small(500.0)))
            .modal_exempt(true)
            .transition(Transition::none()),
    );
}

/// Over the picture that is open in the picture viewer, once it is another one or gone. It lies in the
/// strip above the picture, so nothing moves.
pub(crate) fn picture_note(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    s.crew_ui.viewer.picture()?;
    let look = Look { t, phone };
    let (words, new) = match s.crew_ui.viewer.picture_since {
        Since::Same => return None,
        Since::Changed => (say::PICTURE_CHANGED, Some(show_new(look).on_press(State::show_new_picture))),
        Since::Gone => (say::PICTURE_GONE, None),
    };
    // A press beside the picture closes it. One on these words does nothing.
    let card = by_now(look, words, new).py(0.0).on_background_press(|_: &mut State| {});
    Some(row().pin(Some(8.0), Some(2.0), Some(8.0), None).justify_center().child(card))
}

fn show_new(look: Look) -> El {
    let size = if look.phone { ButtonSize::Touch } else { ButtonSize::Xs };
    Button::new(say::SHOW_NEW).variant(ButtonVariant::Secondary).size(size).build(look.t).key("crew-viewer-show-new").shrink_by(0.0)
}

/// What became of a file while it is open, with the button for the `new` one.
fn by_now(look: Look, words: &str, new: Option<El>) -> El {
    let c = &look.t.colors;
    let words = text(words.to_owned()).role("status").font(look.small(400.0)).color(c.popover_foreground).wrap().min_w(0.0).shrink();
    let card = row()
        .key("crew-viewer-changed")
        .max_w_full()
        .items_center()
        .gap(12.0)
        .pl(12.0)
        .pr(if new.is_some() { 6.0 } else { 12.0 })
        .py(6.0)
        .min_h(40.0)
        .radius(12.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .child(words)
        .children(new);
    shadows(card, &look.t.shadows.elevation_md)
}

/// The name on one line. Where there is no room its middle goes, and the ending stays.
fn name(whole: &str, look: Look, font: rune::TextStyle) -> El {
    let part = |words: &str| text(words.to_owned()).font(font).color(look.t.colors.foreground).single_line().a11y_hidden();
    let (head, tail) = say::parts(whole);
    let line = row().key("crew-viewer-name").role("heading").label(whole.to_owned()).help(whole.to_owned()).max_w_full().min_w(0.0);
    if head.is_empty() {
        return line.child(part(tail).truncate().min_w(0.0));
    }
    line.child(part(head).truncate().min_w(0.0).shrink()).child(part(tail).shrink_by(0.0))
}

/// "today 08:14". Another day has no time beside it.
fn moment(at: f64, now: f64) -> String {
    let (at, now) = (at as i64, now as i64);
    match local_time::days_from(at, now) {
        0 => format!("today {}", local_time::clock(at)),
        -1 => format!("yesterday {}", local_time::clock(at)),
        _ => local_time::ended(at, now),
    }
}

fn pages(s: &State) -> &Viewers {
    &s.crew_ui.viewer.pages
}

fn pages_mut(s: &mut State) -> &mut Viewers {
    &mut s.crew_ui.viewer.pages
}

impl Frame<'_> {
    /// This device is the computer the file is on.
    fn here(&self) -> bool {
        self.open.path().is_some() && folder_actions_offered(self.s)
    }

    fn header(&self) -> El {
        let (c, look, open) = (&self.t.colors, self.look, self.open);
        let when = open.file.at.map(|at| moment(at, crate::ids::now_ms()));
        let under = open.file.by.clone().into_iter().chain(when).collect::<Vec<_>>().join(" · ");
        // Its line is there before anybody knows the time, so the name stays where it is.
        let words = col()
            .key("crew-viewer-words")
            .grow(1.0)
            .min_w(0.0)
            .child(name(&open.file.name, look, look.body(600.0)))
            .child(text(under).key("crew-viewer-under").font(look.time()).color(c.muted_foreground).single_line().truncate().min_h(look.time().line_height));
        let close = if look.phone { ButtonSize::IconLg } else { ButtonSize::IconSm };
        let close = Button::icon_only(&i::X, "Close", close).variant(ButtonVariant::Ghost).build(self.t).key("crew-viewer-close").autofocus();
        row()
            .key("crew-viewer-header")
            .w_full()
            .h(HEADER)
            .shrink_by(0.0)
            .items_center()
            .gap(if look.phone { 0.0 } else { 4.0 })
            .pl(if look.phone { 16.0 } else { 20.0 })
            .pr(if look.phone { 4.0 } else { 12.0 })
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            .child(words)
            .children(self.tools())
            .child(close.on_press(State::close_open_file))
    }

    /// What there is to do with a file that is shown. While it comes these stand here already and wait.
    /// What is not shown has them under the words that say why.
    fn tools(&self) -> Vec<El> {
        let open = self.open;
        if matches!(open.stage, Stage::Not(_)) {
            return Vec::new();
        }
        let waits = matches!(open.stage, Stage::Coming);
        let save = self.tool(&i::DOWNLOAD, say::SAVE, "crew-viewer-save", waits || self.s.keeps_viewed());
        let save = if waits { save } else { save.on_press(|s: &mut State, tx: &mut Tx| s.save_viewed_file(tx)) };
        let own = (self.here() && say::opens_in_own_app(&open.file.name)).then(|| {
            let button = self.tool(&i::EXTERNAL_LINK, say::OWN_APP, "crew-viewer-own-app", waits);
            self.opens_outside(button)
        });
        std::iter::once(save).chain(own).collect()
    }

    /// Words on a big screen, and a picture as big as a finger on a phone.
    fn tool(&self, glyph: &'static rune::Icon, words: &str, key: &'static str, waits: bool) -> El {
        let button = if self.look.phone { Button::icon_only(glyph, words, ButtonSize::IconLg) } else { Button::new(words).icon(glyph).size(ButtonSize::Sm) };
        button.variant(ButtonVariant::Ghost).disabled(waits).build(self.t).key(key).shrink_by(0.0)
    }

    fn opens_outside(&self, button: El) -> El {
        match self.open.path() {
            Some(path) => {
                let path = path.to_owned();
                button.on_press(move |s: &mut State| explorer_host::open_external(s, &path))
            }
            None => button,
        }
    }

    fn body(&self) -> El {
        let body = col().key("crew-viewer-body").w_full().grow(1.0).min_h(0.0).transition(Transition::none());
        match &self.open.stage {
            Stage::Coming => body.child(self.coming()),
            Stage::Words(words) => body.child(self.words(words)),
            Stage::Pages => {
                let shown = ui::viewers::pdf_pages(self.s, pages, pages_mut, self.t, &self.open.page_key(), self.look.phone);
                body.child(shown.unwrap_or_else(|| self.coming()))
            }
            Stage::Table(table, _) => body.child(self.table(table)),
            Stage::Page(_) => body.child(self.web_page()),
            Stage::Not(why) => body.child(self.trouble(*why)),
        }
    }

    fn coming(&self) -> El {
        let spinner = ui::Spinner::new().size(20.0).label("Opening the file").build(self.t.colors.muted_foreground, false);
        col().key("crew-viewer-coming").w_full().grow(1.0).center().child(spinner)
    }

    fn words(&self, whole: &str) -> El {
        let (c, look) = (&self.t.colors, self.look);
        let (shown, is_all) = say::beginning(whole);
        let quiet = |words: &str| text(words.to_owned()).font(look.body(400.0)).color(c.muted_foreground).wrap();
        let words = if shown.trim().is_empty() {
            quiet(say::EMPTY)
        } else if self.open.kind == Shown::Markdown {
            ui::markdown::prose(self.t, "crew-viewer-text", shown, false, &self.hooks())
        } else {
            text(shown.to_owned()).key("crew-viewer-text").font(self.letters()).color(c.foreground).wrap().selectable(true)
        };
        let side = if look.phone { 16.0 } else { 24.0 };
        let page = col()
            .w_full()
            .max_w(MEASURE + 2.0 * side)
            .px(side)
            .pt(if look.phone { 16.0 } else { 24.0 })
            .pb(48.0)
            .gap(24.0)
            .children((self.open.letters == Letters::Lost).then(|| quiet(crew_table::LOST).key("crew-viewer-lost")))
            .child(words)
            .children((!is_all).then(|| quiet(say::REST).key("crew-viewer-rest")));
        col()
            .key(format!("{}-scroll", self.open.page_key()))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(page)
            .thin_bar(self.t)
    }

    /// Plain words are read as words. Every other text may have columns, which stand under each other
    /// only with letters of one width.
    fn letters(&self) -> rune::TextStyle {
        let is_words = self.open.file.name.to_lowercase().ends_with(".txt");
        match (is_words, self.look.phone) {
            (true, _) => self.look.prose(),
            (false, true) => MONO_TOUCH,
            (false, false) => MONO_SM,
        }
    }

    /// A Markdown file as reading: its links ask first, a link to a file beside it opens that here, and
    /// no picture is fetched for it.
    fn hooks(&self) -> Hooks<State> {
        let folder = self.open.path().and_then(|path| path.rsplit_once('/')).map(|(folder, _)| folder.to_owned());
        Hooks {
            on_link: Rc::new(move |s: &mut State, target: LinkTarget, _tx: &mut Tx| match target {
                LinkTarget::Url(url) => s.request_link_open(&url),
                LinkTarget::File(path) => s.view_linked_file(None, &path, (folder.as_deref(), None)),
                LinkTarget::Fragment(_) => {}
            }),
            on_table_zoom: Rc::new(|s: &mut State, table: ZoomedTable| {
                s.session.chat.zoomed_table = Some(table);
                s.session.chat.zoomed_session = None;
                s.session.chat.copy_ticks.remove(ui::markdown::TABLE_ZOOM_COPY);
                s.overlays.open(TABLE_ZOOM);
            }),
            on_download: Some(Rc::new(State::download_markdown_text)),
            on_copy: Some(crate::chat_view::on_copy()),
            copied: Some(crate::chat_view::copied(self.s)),
            body_font: Some(self.look.prose()),
            scope: Rc::from(self.open.page_key()),
            ..Hooks::default()
        }
    }

    /// A web page, which only a browser shows. Once there is another one, this address leads nowhere.
    fn web_page(&self) -> El {
        let is_same = self.open.since == Since::Same;
        let size = if self.look.phone { ButtonSize::Touch } else { ButtonSize::Sm };
        let open = Button::new(say::OPEN_PAGE).size(size).disabled(!is_same).build(self.t).key("crew-viewer-browser");
        let open = if is_same { open.on_press(|s: &mut State, tx: &mut Tx| s.open_viewed_page(tx)) } else { open };
        self.instead("crew-viewer-web-page", say::PAGE.to_owned(), vec![open])
    }

    /// Why there is nothing to show, and what there is to do instead.
    fn trouble(&self, why: Trouble) -> El {
        let (look, open) = (self.look, self.open);
        let button = |words: &str, variant: ButtonVariant, key: &'static str| {
            let size = if look.phone { ButtonSize::Touch } else { ButtonSize::Sm };
            Button::new(words).variant(variant).size(size).build(self.t).key(key)
        };
        // Without the new one there is nothing to ask for: its ids come with the news of it.
        let has_newer = self.s.crew_ui.viewer.has_newer();
        let new = has_newer.then(|| button(say::SHOW_NEW, ButtonVariant::Outline, "crew-viewer-show-new").on_press(State::read_viewed));
        let again = (why.is_for_now() && !has_newer)
            .then(|| button(say::TRY_AGAIN, ButtonVariant::Outline, "crew-viewer-again").on_press(State::read_viewed));
        let saving = self.s.keeps_viewed();
        let save = open.can_save().then(|| {
            let size = if look.phone { ButtonSize::Touch } else { ButtonSize::Sm };
            let save = Button::new(say::SAVE).variant(ButtonVariant::Outline).size(size).disabled(saving).build(self.t).key("crew-viewer-save");
            save.on_press(|s: &mut State, tx: &mut Tx| s.save_viewed_file(tx))
        });
        let at_hand = self.here() && why.is_there();
        let own = (at_hand && say::opens_in_own_app(&open.file.name))
            .then(|| self.opens_outside(button(say::OWN_APP, ButtonVariant::Outline, "crew-viewer-own-app")));
        let folder = open.path().filter(|_| at_hand).map(ToOwned::to_owned).map(|path| {
            button(folder_label(), ButtonVariant::Ghost, "crew-viewer-folder").on_press(move |s: &mut State| explorer_host::reveal(s, &path))
        });
        let ways: Vec<El> = again.into_iter().chain(new).chain(save).chain(own).chain(folder).collect();
        // Of a file that is asked for by ids `by` says who it is from, and not where it is.
        let folder_of = if open.is_by_ids() { open.path().and_then(|path| self.s.folder_owner(path)) } else { open.file.by.clone() };
        self.instead("crew-viewer-trouble", why.words(folder_of.as_deref()), ways)
    }

    /// In the middle, instead of the file: what it is, `words`, and the `ways` to go on.
    fn instead(&self, key: &'static str, words: String, ways: Vec<El>) -> El {
        let words = text(words).key("crew-viewer-why").role("status").font(self.look.body(400.0)).color(self.t.colors.foreground).align(Align::Center).wrap();
        let picture = icon(i::file(&self.open.file.name, self.t.dark), 40.0).a11y_hidden();
        col()
            .key(key)
            .w_full()
            .grow(1.0)
            .center()
            .gap(16.0)
            .px(24.0)
            .child(picture)
            .child(words.max_w(360.0))
            .children((!ways.is_empty()).then(|| row().flex_wrap().justify_center().gap(8.0).children(ways)))
    }

    /// The file is not what is shown any more. It lies over the end of the page and moves nothing.
    fn note(&self) -> Option<El> {
        let words = match self.open.since {
            Since::Same => return None,
            Since::Changed => say::CHANGED,
            Since::Gone => say::GONE_SINCE,
        };
        let new = (self.open.since == Since::Changed).then(|| show_new(self.look).on_press(State::read_viewed));
        let card = by_now(self.look, words, new);
        Some(row().pin(Some(12.0), None, Some(12.0), Some(16.0)).justify_center().child(card))
    }
}
