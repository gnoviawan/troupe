//! The files a member made, newest first, on the Memory tab: what each is, where it opens, and what
//! else there is to do with it.

use model::crew::CrewMemberView;
use model::crew_viewer::{self, Shown};
use model::editor::media::mime_for_path;
use rune::{El, col, el, icon};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::rows::{detail, leads, says, shell, title};
use super::{folder_actions_offered, folder_label, member_chat_id};
use crate::State;
use crate::composer::Host;
use crate::crew::about_folder::{Entry, changed_words};
use crate::crew::page;
use crate::crew::talk::file_name;
use crate::crew::viewer::Handed;
use crate::explorer_host;

/// The files the folder card names. The rest is a press away.
const SHOWN: usize = 8;

/// Kinds that Troupe's editor and viewers cannot show. The computer's own apps can.
const OTHER_APPS: [&str; 26] = [
    "doc", "docx", "odt", "rtf", "pages", "xls", "xlsx", "ods", "numbers", "ppt", "pptx", "odp", "key", "zip", "gz", "tar", "7z",
    "rar", "mp3", "m4a", "wav", "ogg", "heic", "tif", "tiff", "psd",
];

const NO_KIND: &str = "Troupe can't show this kind of file";

/// What a press on a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    /// Over this page (`crew::viewer`).
    Here,
    /// In a tab of Code.
    InCode,
    /// In the computer's own app for it.
    Outside,
    /// In the computer's file manager.
    Shown,
    /// Nothing here can, and why.
    Not(&'static str),
}

/// In Crew. `here` when this device is the computer that has the file.
fn opens_in_crew(name: &str, dir: bool, here: bool) -> Opens {
    match crew_viewer::shown(name) {
        _ if dir => opens(name, dir, here),
        Shown::Program => Opens::Not("a program, Troupe doesn't open it"),
        Shown::OtherApp if here && crew_viewer::opens_in_own_app(name) => Opens::Outside,
        // The computer hands over some kinds that nothing here shows. The viewer keeps a copy of them.
        Shown::OtherApp if !here && mime_for_path(name).is_none() => Opens::Not(NO_KIND),
        _ => Opens::Here,
    }
}

/// The same in Code.
fn opens(name: &str, dir: bool, here: bool) -> Opens {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).unwrap_or_default();
    match (dir, here) {
        (true, true) => Opens::Shown,
        (true, false) => Opens::Not("opens only in the app on your computer"),
        (false, _) if !OTHER_APPS.contains(&ending.as_str()) => Opens::InCode,
        (false, true) => Opens::Outside,
        (false, false) => Opens::Not(NO_KIND),
    }
}

/// The picture of what kind of file `name` is, as Code's file list has it.
pub(super) fn badge(t: &Tokens, name: &str, dir: bool, phone: bool) -> El {
    let glyph = if dir {
        i::folder(name, false, false, t.dark)
    } else {
        // Notes are text to whoever reads them, whatever they are written in.
        i::file(if ui::editor::is_markdown(name) { "notes.txt" } else { name }, t.dark)
    };
    icon(glyph, if phone { 20.0 } else { 16.0 }).a11y_hidden()
}

/// What a row without a "⋯" has in its place, so that the arrows stand under each other.
pub(super) fn no_more(phone: bool) -> El {
    el().key("no-more").w(if phone { 44.0 } else { 24.0 }).h(1.0).shrink_by(0.0).a11y_hidden()
}

pub(super) fn rows(s: &State, t: &'static Tokens, m: &CrewMemberView, entries: &[Entry], phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    if entries.is_empty() {
        let none = title(t, &format!("Files {} made: none yet", m.name), phone);
        let empty = shell("crew-memory-files-none", phone).child(badge(t, "", true, phone)).child(none.grow(1.0).min_w(0.0));
        return vec![empty];
    }
    let mut rows: Vec<El> = entries.iter().take(SHOWN).enumerate().map(|(n, entry)| file(s, t, m, n, entry, phone, layer)).collect();
    let rest = entries.len().saturating_sub(SHOWN);
    if rest > 0 {
        rows.push(says(t, "crew-memory-files-more", &format!("And {rest} more"), phone));
    }
    rows
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn file(s: &State, t: &'static Tokens, m: &CrewMemberView, n: usize, entry: &Entry, phone: bool, layer: &mut Vec<El>) -> El {
    let kind = if s.in_crew() { opens_in_crew } else { opens };
    let opens = kind(&entry.name, entry.dir, folder_actions_offered(s));
    let changed = changed_words(entry.changed, crate::ids::now_ms());
    let why = if let Opens::Not(why) = opens { Some(why.to_owned()) } else { None };
    let under = capital(&changed.into_iter().chain(why).collect::<Vec<_>>().join(" · "));
    let shut = matches!(opens, Opens::Not(_));
    let font = sans(if phone { 15.0 } else { 12.0 }, 500.0, if phone { 20.0 } else { 16.0 });
    let ink = if shut { t.colors.muted_foreground } else { t.colors.foreground };
    // The smallest phone has 143 px for it.
    let last_word = if phone && page::is_small_phone() { 12 } else { crew_viewer::LAST_WORD };
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(file_name(&entry.name, last_word, font, ink))
        .children((!under.is_empty()).then(|| detail(t, &under, phone)));
    let picture = badge(t, &entry.name, entry.dir, phone);
    let out = shell(format!("crew-memory-made-{n}"), phone).child(if shut { picture.opacity(0.5) } else { picture }).child(words);
    let more = more(s, t, m, n, entry, phone, layer);
    if shut {
        return out.child(more);
    }
    let path = entry.path.clone();
    let at = (entry.changed > 0.0).then_some(entry.changed);
    let handed = Handed { places: vec![path.clone()], name: entry.name.clone(), by: Some(m.name.clone()), at, ..Handed::default() };
    let press = move |s: &mut State| match opens {
        Opens::Here => s.view_file(handed.clone()),
        Opens::InCode => super::open_path_in_code(s, &path),
        Opens::Outside => explorer_host::open_external(s, &path),
        Opens::Shown => explorer_host::reveal(s, &path),
        Opens::Not(_) => {}
    };
    leads(t, out, &format!("Open {}", entry.name), false, press).child(more)
}

/// The "⋯" of a file, and its menu while that is open.
fn more(s: &State, t: &'static Tokens, m: &CrewMemberView, n: usize, entry: &Entry, phone: bool, layer: &mut Vec<El>) -> El {
    // A number and not the name, which would leave this page with the key.
    let key = format!("crew-memory-file-menu-{n}");
    let anchor = format!("crew-memory-made-more-{n}");
    if s.overlays.is_open(&key) {
        menu(s, m, entry, &key, phone).overlay(t, layer, &anchor);
    }
    let size = if phone { ButtonSize::IconLg } else { ButtonSize::IconXs };
    Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {}", entry.name), size)
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(anchor)
        .shrink_by(0.0)
        .on_press(move |s: &mut State| s.overlays.open(key.clone()))
}

fn menu(s: &State, m: &CrewMemberView, entry: &Entry, key: &str, phone: bool) -> Menu {
    let locked = s.crew.read_only || member_chat_id(s, m).is_none_or(|chat| s.composer_locked(&Host::Chat(chat)));
    let ask = MenuItem::new(format!("Ask {} about it", m.name)).icon(&i::CHAT).disabled(locked);
    let (close, member, name) = (key.to_owned(), m.id.clone(), entry.name.clone());
    let ask = ask.on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
        s.close(&close);
        ask_about(s, tx, &member, &name);
    });
    let close = key.to_owned();
    let menu = Menu::new(key)
        .name(entry.name.clone())
        .touch(phone)
        .open(true)
        .placement(Placement::BottomEnd)
        .on_close(move |s: &mut State| s.close(&close))
        .item(ask);
    if entry.dir || !folder_actions_offered(s) {
        return menu;
    }
    let (close, path) = (key.to_owned(), entry.path.clone());
    menu.item(MenuItem::new(folder_label()).icon(&i::FOLDER_OPEN).on_select(move |s: &mut State| {
        s.close(&close);
        explorer_host::reveal(s, &path);
    }))
}

/// Their chat with the file's name in the box. The person writes the rest and sends it.
pub(in crate::crew) fn ask_about(s: &mut State, tx: &mut rune::Tx, member: &str, file: &str) {
    let chat = s.crew.members.iter().find(|m| m.id == member).and_then(|m| member_chat_id(s, m));
    let Some(chat) = chat else { return };
    let host = Host::Chat(chat);
    s.open_member_here(member);
    let words = format!("About \u{201c}{file}\u{201d}: ");
    // Asked twice, it is still one question.
    let typed = s.draft(&host).is_some_and(|draft| draft.edit.text.contains(&words));
    let waits = s.session.composer.saved.by_host.get(&host).and_then(|saved| saved.add.as_ref());
    if !typed && !waits.is_some_and(|held| held.contains(&words)) {
        s.composer_words_add(&host, &words);
    }
    tx.focus_when_shown(format!("{}-field", host.key()), false);
}

#[cfg(test)]
#[path = "about_files_tests.rs"]
mod tests;
