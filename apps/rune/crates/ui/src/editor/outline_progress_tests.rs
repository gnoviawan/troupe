//! The outline's "Loading outline" skeleton (`OutlineSkeleton`) and its footer's read progress
//! (`use-scroll-progress.ts`): the percent follows the viewport's scroll offset, and the
//! footer hides while the outline loads, has no headings, or the document fits.

use model::editor::{Event, Read, sha256_hex};
use rune::{Color, El, Env, Runtime};

use super::outline_progress::{Progress, percent};
use super::Editors;

const PATH: &str = "/p/guide.md";
const TEXT: &str = "# Guide\n\n## Install\n\n## Use\n";

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    let t = theme::tokens("termul", true);
    super::view(s, |e| e, |e| e, t, PATH).unwrap_or_else(rune::el)
}

fn open(text: &str, source: bool) -> Runtime<Editors> {
    let mut e = Editors::default();
    e.open(PATH, None);
    let read = Read { content: text.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(text)) };
    e.step(Event::Loaded { path: PATH.to_owned(), result: Ok(read) });
    e.effects.clear();
    e.set_preview(PATH, !source);
    let mut rt = Runtime::new(e, view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// The skeleton is on screen: a gone one stays listed while it plays its exit.
fn loading(rt: &Runtime<Editors>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some("Loading outline"))
}

fn has(rt: &Runtime<Editors>, key: &str) -> bool {
    rt.find(&format!("{key}-{PATH}")).is_some()
}

#[test]
fn percent_is_the_rounded_scroll_ratio_and_none_when_the_document_fits() {
    assert_eq!(percent(0.0, 400.0), Some(0));
    assert_eq!(percent(100.0, 400.0), Some(25));
    assert_eq!(percent(400.0, 400.0), Some(100));
    assert_eq!(percent(401.0, 400.0), Some(100), "an overscroll clamps");
    assert_eq!(percent(-5.0, 400.0), Some(0));
    assert_eq!(percent(1.0, 1.0), None, "a range of 1 px or less does not scroll");
    assert_eq!(percent(0.0, 0.0), None);
}

#[test]
fn the_live_label_and_bar_follow_each_scroll_report() {
    let progress = Progress::default();
    assert!(progress.shows(), "until the viewport reports, the footer waits for it");
    progress.observe(150.0, 600.0, Color::WHITE);
    assert_eq!(&*progress.label.get(), "25% read");
    assert_eq!(progress.read(), Some(25));
    progress.observe(600.0, 600.0, Color::WHITE);
    assert_eq!(&*progress.label.get(), "100% read");
    progress.observe(0.0, 0.0, Color::WHITE);
    assert!(!progress.shows(), "a document that fits hides the footer");
    assert_eq!(&*progress.label.get(), "0% read");
}

#[test]
fn the_source_outline_shows_the_loading_skeleton_until_the_editor_has_laid_out() {
    let mut rt = open(TEXT, true);
    rt.update_if(|s, _| {
        s.panes.get_mut(PATH).expect("pane").columns = 0;
        true
    });
    rt.frame(0.032);
    let status = rt.elements().into_iter().find(|e| !e.exiting && e.role == "status" && e.label.as_deref() == Some("Loading outline"));
    assert!(status.is_some(), "the skeleton is a status named Loading outline");
    assert!(!has(&rt, "toc-rows") && !has(&rt, "toc-footer"), "no rows and no footer while it loads");
    assert!(rt.find(&format!("toc-depth-{PATH}")).is_some(), "the depth menu stays");
}

#[test]
fn the_source_outline_lists_headings_once_laid_out_and_the_document_outline_never_loads() {
    let mut rt = open(TEXT, true);
    assert!(has(&rt, "toc-rows"), "laid out: the headings");
    assert!(!loading(&rt));
    let mut rt = open(TEXT, false);
    rt.update_if(|s, _| {
        s.panes.get_mut(PATH).expect("pane").columns = 0;
        true
    });
    rt.frame(0.032);
    assert!(!loading(&rt), "the document view's outline is not loading");
    assert!(has(&rt, "toc-rows"));
}

#[test]
fn the_footer_shows_for_a_scrolling_document_with_headings_and_hides_otherwise() {
    let mut rt = open(TEXT, true);
    // The four-line document fits the viewport, which reported so after its first layout.
    assert!(!has(&rt, "toc-footer"), "the document fits");
    assert_eq!(rt.state.panes[PATH].toc.progress.read(), None);
    rt.update_if(|s, _| {
        s.panes[PATH].toc.progress.observe(50.0, 100.0, Color::WHITE);
        true
    });
    rt.frame(0.048);
    assert!(has(&rt, "toc-footer"));
    let mut rt = open("just text\n", true);
    assert!(!has(&rt, "toc-footer"), "no headings, no footer");
    rt.frame(0.032);
    assert!(rt.find(&format!("toc-empty-{PATH}")).is_some());
}

#[test]
fn scrolling_the_viewport_moves_the_footers_percent() {
    let text = format!("# Guide\n\n## Install\n\n{}", "A line of text\n".repeat(3000));
    let mut rt = open(&text, true);
    assert!(has(&rt, "toc-footer"), "a long document scrolls");
    assert_eq!(rt.state.panes[PATH].toc.progress.read(), Some(0), "at the top");
    let (x, y) = rt.find(&format!("editor-viewport-{PATH}")).expect("the viewport");
    // A wheel turned away from the user scrolls the document down.
    for _ in 0..40 {
        rt.wheel(x, y, -400.0);
        rt.frame(1.0 / 60.0);
    }
    let read = rt.state.panes[PATH].toc.progress.read().expect("it still scrolls");
    assert!(read > 0, "the report follows the scroll: {read}%");
    assert_eq!(&*rt.state.panes[PATH].toc.progress.label.get(), &format!("{read}% read"));
}
