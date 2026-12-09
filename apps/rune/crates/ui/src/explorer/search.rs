//! The explorer's search field and results (`explorer-search.tsx`): the field under the
//! header, then, while a query is in it, the Content and Files tabs of the matches with the
//! search's status and its truncation note.

use crate::overlay::FieldMenu as _;
use model::explorer::search::{FOLDED_MATCHES, FileHits, Tab, highlights, split_path};
use rune::{El, Key, Span, Tx, col, el, icon, rich, row, text};
use theme::Tokens;

use super::Explorer;
use super::view::{Hooks, TREE_KEY};
use crate::base::Segmented;
use crate::type_::{MICRO, mono, sans};

type Get<S> = fn(&S) -> &Explorer;
type Lens<S> = fn(&mut S) -> &mut Explorer;

pub const SEARCH_KEY: &str = "explorer-search";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// `ExplorerSearchField`: a 32 pt field with the search glyph, and a clear button while it
/// holds text.
pub fn field<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens) -> El {
    let x = get(s);
    let c = &t.colors;
    let label = "Search files and content";
    let input = crate::base::panel_field(t, &x.query, label, false)
        .key(SEARCH_KEY)
        .w_full()
        .h(32.0)
        .pl(28.0)
        .pr(28.0)
        .on_edit_menu(move |s: &mut S| &mut lens(s).query)
        .on_input_key(move |s: &mut S, key, tx| match key.key {
            Key::Escape if !lens(s).query.text.is_empty() => {
                clear(s, lens, tx);
                true
            }
            Key::Down => {
                // Down goes to what shows below: the tree, or the first search result.
                let x = lens(s);
                match first_result(x) {
                    Some(key) if !x.tree.search.shows_tree() => tx.focus(key, false),
                    _ => tx.focus(TREE_KEY, false),
                }
                true
            }
            _ => false,
        });
    let mut stack = col().w_full().child(input).child(
        row()
            .pin(Some(10.0), Some(0.0), None, Some(0.0))
            .items_center()
            .child(icon(glyph("Search"), 13.0).color(c.muted_foreground))
            .a11y_hidden(),
    );
    if !x.query.text.is_empty() {
        let clear_button = crate::base::quiet_icon_button(t, glyph("X"), "Clear search", 20.0, 11.0)
            .key("explorer-search-clear")
            .pin(None, Some(6.0), Some(6.0), None)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| clear(s, lens, tx));
        stack = stack.child(clear_button);
    }
    row().key("explorer-search-field").w_full().px(8.0).pb(8.0).child(stack)
}

/// The key of the first result row on screen.
fn first_result(x: &Explorer) -> Option<String> {
    let search = &x.tree.search;
    match search.tab {
        Tab::Files => search.files.as_deref().and_then(<[String]>::first).map(|p| format!("explorer-search-file-{p}")),
        Tab::Content => search.results.first().map(|h| format!("explorer-search-file-{}", h.path)),
    }
}

/// A result row presses on a click and on Return while it has focus (Space presses any
/// focused control already).
fn pressable<S: 'static>(r: El, press: impl Fn(&mut S) + Clone + 'static) -> El {
    let on_return = press.clone();
    r.on_press(press).on_key(move |s: &mut S, key, _tx| {
        if key.key == Key::Enter && key.mods == rune::Mods::default() {
            on_return(s);
            return true;
        }
        false
    })
}

fn clear<S>(s: &mut S, lens: Lens<S>, tx: &mut Tx) {
    let x = lens(s);
    x.query = rune::TextEdit::default();
    x.tree.search.clear();
    tx.focus(SEARCH_KEY, false);
}

/// `ExplorerSearchResults`, while a query is in the field.
pub fn results<S: 'static>(x: &Explorer, lens: Lens<S>, t: &'static Tokens, hooks: Hooks<S>) -> El {
    let search = &x.tree.search;
    let c = &t.colors;
    let root = x.tree.root.clone().unwrap_or_default();
    let files = search.files.as_deref().unwrap_or(&[]);
    let mut out = col().key("explorer-search-results").w_full().px(8.0).pb(8.0);
    let any = !search.results.is_empty() || !files.is_empty();
    if any {
        let file_count = if search.files.is_none() { "\u{2026}".to_owned() } else { files.len().to_string() };
        let labels = [format!("Content {}", search.results.len()), format!("Files {file_count}")];
        let items = [labels[0].as_str(), labels[1].as_str()];
        let active = usize::from(search.tab == Tab::Files);
        let tabs = Segmented::new("Search result types", &items, active).build(t, "explorer-search-tab", false, move |s: &mut S, i| {
            lens(s).tree.search.pick_tab(if i == 0 { Tab::Content } else { Tab::Files });
        });
        out = out.child(tabs.w_full().mb(4.0));
    }
    match search.tab {
        Tab::Files => {
            for path in files {
                let opened = path.clone();
                out = out.child(pressable(file_row(t, path, &root, false, None), move |s: &mut S| (hooks.open_match)(s, &opened, 1)));
            }
        }
        Tab::Content => {
            for hits in &search.results {
                out = out.child(content_result(x, lens, t, hits, &root, hooks));
            }
        }
    }
    if let Some((title, hint)) = search.status() {
        out = out.child(
            col()
                .key("explorer-search-status")
                .role("status")
                .w_full()
                .px(4.0)
                .pt(6.0)
                .gap(2.0)
                .child(text(title).font(sans(MICRO, 500.0, 16.0)).color(c.muted_foreground).wrap().w_full())
                .child(text(hint).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground.alpha(0.8)).wrap().w_full()),
        );
    }
    if let Some(note) = search.note() {
        out = out.child(text(note).key("explorer-search-note").font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground).wrap().w_full().px(4.0).pt(6.0));
    }
    out
}

/// `SearchFileRow`: a chevron lane, the file's icon, its name, its folder and the hit count.
fn file_row(t: &'static Tokens, path: &str, root: &str, chevron: bool, count: Option<usize>) -> El {
    let c = &t.colors;
    let (name, folder) = split_path(path, root);
    let mut lane = el().size(14.0, 14.0).center();
    if chevron {
        lane = lane.child(icon(glyph("ChevronDown"), 11.0).color(c.muted_foreground.alpha(0.7)));
    }
    let mut r = row()
        .key(format!("explorer-search-file-{path}"))
        .role("button")
        .label(path.to_owned())
        .focusable(true)
        .w_full()
        .h(28.0)
        .pl(4.0)
        .pr(6.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.03))
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(lane.a11y_hidden())
        .child(icon(theme::icons::file(name, t.dark), 14.0).a11y_hidden())
        .child(text(name.to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate().ml(2.0).a11y_hidden())
        .child(text(folder.to_owned()).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().grow(1.0).min_w(0.0).a11y_hidden());
    if let Some(n) = count {
        r = r.child(
            row()
                .h(16.0)
                .px(6.0)
                .items_center()
                .radius(8.0)
                .fill(c.foreground.alpha(0.06))
                .child(text(n.to_string()).font(sans(MICRO, 400.0, 16.0).features("'tnum' 1")).color(c.muted_foreground))
                .a11y_hidden(),
        );
    }
    r
}

/// One file's content matches: its row, the first three matches (all once expanded) and the
/// Show more / Show less toggle.
fn content_result<S: 'static>(x: &Explorer, lens: Lens<S>, t: &'static Tokens, hits: &FileHits, root: &str, hooks: Hooks<S>) -> El {
    let c = &t.colors;
    let search = &x.tree.search;
    let expanded = search.expanded.contains(&hits.path);
    let first = hits.matches.first().map_or(1, |m| m.line);
    let opened = hits.path.clone();
    let mut out = col()
        .w_full()
        .pb(4.0)
        .child(pressable(file_row(t, &hits.path, root, true, Some(hits.matches.len())), move |s: &mut S| (hooks.open_match)(s, &opened, first)));
    let shown = if expanded { hits.matches.len() } else { hits.matches.len().min(FOLDED_MATCHES) };
    for (i, m) in hits.matches.iter().take(shown).enumerate() {
        let active = search.active.as_ref().is_some_and(|(p, l, n)| *p == hits.path && *l == m.line && *n == i);
        let spans: Vec<Span> = highlights(&m.text, &search.query)
            .into_iter()
            .map(|(a, b)| Span { color: Some(c.foreground), bg: Some(c.primary.alpha(0.2)), bg_pad: 1.0, ..Span::new(a, b) })
            .collect();
        let line_text = if spans.is_empty() { text(m.text.clone()) } else { rich(m.text.clone(), spans) };
        let (path, line) = (hits.path.clone(), m.line);
        let r = row()
            .key(format!("explorer-search-match-{}:{}:{i}", hits.path, m.line))
            .role("button")
            .label(format!("Line {}: {}", m.line, m.text))
            .focusable(true)
            .w_full()
            .h(24.0)
            .pl(4.0)
            .pr(6.0)
            .gap(8.0)
            .items_center()
            .radius(6.0)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(text(m.line.to_string()).font(mono(MICRO, 400.0, 16.0)).color(c.muted_foreground).w(20.0).align(rune::Align::End).a11y_hidden())
            .child(line_text.font(mono(MICRO, 400.0, 16.0)).color(c.foreground.alpha(0.9)).single_line().truncate().grow(1.0).min_w(0.0).a11y_hidden());
        let mut r = pressable(r, move |s: &mut S| {
            lens(s).tree.search.active = Some((path.clone(), line, i));
            (hooks.open_match)(s, &path, line);
        });
        r = if active { crate::paint::shadows(r.fill(c.keycap_fill), &t.shadows.keycap_shadow) } else { r.hover(c.foreground.alpha(0.03)) };
        out = out.child(r);
    }
    if hits.matches.len() > FOLDED_MATCHES {
        let hidden = hits.matches.len() - shown;
        let label = if expanded { "Show less".to_owned() } else { format!("Show {hidden} more") };
        let path = hits.path.clone();
        let more = row()
                .key(format!("explorer-search-more-{}", hits.path))
                .role("button")
                .label(label.clone())
                .focusable(true)
                .h(24.0)
                .pl(32.0)
                .pr(6.0)
                .items_center()
                .radius(6.0)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .child(text(label).font(sans(MICRO, 400.0, 16.0)).color(c.muted_foreground).a11y_hidden());
        out = out.child(pressable(more, move |s: &mut S| lens(s).tree.search.toggle_expanded(&path)));
    }
    out
}
