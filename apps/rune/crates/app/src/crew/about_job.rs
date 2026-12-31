//! The Job tab: the ROLE.md editor (saved on blur and on Ctrl+Enter), the folders the
//! member works in, when its events reach the user, the Working switch, and Let go.

use model::crew::{self, CrewMemberView, MAX_ROLE_BYTES};
use rune::{El, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::FieldMenu;
use ui::settings::{self, card};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, Textarea};

use crate::State;

use super::rows::{button, part, shell, switch_size, title, words};
use super::{folder_actions_offered, member_file_path, member_home_path};
use crate::crew::about_folder;
use crate::crew::about_saved;
use crate::crew::about_state::{AboutTab, ROLE_KEY};
use crate::crew::form_rows::{choices, picker, pressed};

/// Overlay key of the phone's menu of what reaches you.
const NOTIFY: &str = "crew-about-notify-menu";

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let name = &m.name;
    vec![
        part(
            t,
            phone,
            "crew-about-what",
            &format!("What {name} does"),
            "",
            &format!("Sent with every message, so {name} never forgets the job."),
            vec![role_editor(s, t, m, phone)],
        ),
        // Built in this place: the part that is built first is the one without a line over it.
        if s.crew.takes.folders { super::where_::section(s, t, m, phone, layer) } else { older_where(s, t, m, phone) },
        part(
            t,
            phone,
            "crew-about-tell",
            "Tell me when",
            "",
            &format!("What {name} can reach you about."),
            vec![tell_card(s, t, m, phone, layer)],
        ),
        let_go_row(s, t, m, phone),
    ]
}

/// How near the job is to the longest one the computer keeps. Nothing until it matters.
fn room_words(bytes: usize) -> Option<&'static str> {
    // A letter of four bytes that no longer fits ends the text a little earlier.
    if bytes + 3 >= MAX_ROLE_BYTES {
        Some("The job is as long as it can be")
    } else if bytes * 10 >= MAX_ROLE_BYTES * 9 {
        Some("Almost full")
    } else {
        None
    }
}

/// What stands under the field: what became of the text, and how much more fits. "Saved" is there
/// for a moment, so it takes no room of its own: it stands in the middle of the space before the next
/// part, and nothing moves when it comes or goes. A job that is almost full keeps a line.
fn role_foot(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let (size, high) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    let saved = about_saved::under_job(s, t, phone);
    let Some(words) = room_words(s.crew_ui.role.edit.text.len()) else {
        return saved.map(|saved| saved.pin(None, None, Some(0.0), Some(-(super::GAP + high) / 2.0)));
    };
    let room = text(words)
        .key("crew-about-role-room")
        .role("status")
        .font(sans(size, 400.0, high))
        .color(t.colors.warning)
        .wrap()
        .shrink()
        .min_w(0.0);
    Some(
        row()
            .key("crew-about-role-foot")
            .w_full()
            .min_h(high)
            .gap(12.0)
            .items_center()
            .children(saved)
            .child(el().grow(1.0))
            .child(room),
    )
}

/// ROLE.md as a multiline field. The poll loop saves it on blur; Ctrl+Enter saves at once.
fn role_editor(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    if s.crew_ui.role.member.as_deref() != Some(m.id.as_str()) {
        return text("Loading the job…")
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
            .color(t.colors.muted_foreground)
            .key("crew-about-role-loading");
    }
    let role = &s.crew_ui.role;
    let mut out = col().key("crew-about-role-editor").w_full().gap(6.0).items_stretch();
    if role.locked {
        out = out.child(too_long(s, t, m, phone));
    }
    out = out.child(
        Textarea::new(&role.edit)
            .label(format!("What {} does", m.name))
            .rows(if phone { 4 } else { 8 })
            .coarse(phone)
            .disabled(locked || role.locked)
            .build(t)
            .key(ROLE_KEY)
            .w_full()
            .max_len(model::crew::MAX_ROLE_BYTES)
            .on_edit_menu(|s: &mut State| &mut s.crew_ui.role.edit)
            .on_input_change(|s: &mut State, _| {
                let role = &mut s.crew_ui.role;
                let clipped = model::crew::clip_role_bytes(&role.edit.text);
                if clipped.len() != role.edit.text.len() {
                    let clipped = clipped.to_owned();
                    role.edit.amend_text(clipped);
                }
            })
            .on_input_key(|s: &mut State, key, _| {
                if key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd) {
                    s.save_about_role();
                    return true;
                }
                false
            }),
    );
    if s.about_role_conflict() {
        out = out.child(conflict(t, phone, locked || role.locked));
    }
    out.children(role_foot(s, t, phone))
}

/// The computer sends only the start of a job this long, so a change here would lose the rest.
fn too_long(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let words = text("This job is longer than fits here. Open it in Code to change it.")
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
        .color(t.colors.muted_foreground)
        .wrap()
        .grow(1.0)
        .min_w(180.0);
    let file = member_home_path(s, m).map(|home| member_file_path(&home, "ROLE.md"));
    let open = file.map(|file| {
        button(t, "crew-about-role-in-code", "Open in Code", phone, false, move |s| super::open_path_in_code(s, &file))
    });
    row().key("crew-about-role-locked").w_full().gap(8.0).items_center().flex_wrap().child(words).children(open)
}

/// The text changed on the computer too: the person says which one stays.
fn conflict(t: &'static Tokens, phone: bool, locked: bool) -> El {
    row()
        .key("crew-about-role-conflict")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            text("Someone else changed this job while you were editing.")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
                .color(t.colors.warning)
                .wrap()
                .grow(1.0)
                .min_w(180.0),
        )
        .child(button(t, "crew-about-role-use-saved", "Use theirs", phone, locked, State::use_saved_about_role))
        .child(button(t, "crew-about-role-keep-mine", "Keep mine", phone, locked, State::overwrite_about_role))
}

/// One folder of the works card: its name, what is known of it, and the ways to it. The path is
/// for the pointer that rests on it and for whoever copies it, not for the page.
struct Place {
    key: String,
    glyph: &'static rune::Icon,
    name: String,
    detail: String,
    path: Option<String>,
    open: Option<El>,
}

fn place(s: &State, t: &'static Tokens, p: Place, phone: bool) -> El {
    let mut said = words(t, &p.name, &p.detail, phone);
    if let Some(path) = &p.path {
        said = said.help(path.clone());
    }
    // A phone has nowhere to paste a computer's path.
    let copy = p.path.filter(|_| !phone).map(|path| {
        let key = format!("{}-copy", p.key);
        let (help, glyph) = s.copy_words(&key, "Copy path");
        Button::icon_only(glyph, format!("Copy the path of {}", p.name), ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .rest_ink(t.colors.muted_foreground)
            .build(t)
            .key(key.clone())
            .help(help)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                tx.copy(path.clone());
                s.mark_copied(&key, tx);
            })
    });
    shell(p.key, phone)
        .child(icon(p.glyph, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(said)
        .children(copy)
        .children(p.open)
}

/// The projects whose folders were shared with the member.
pub(super) fn shared(m: &CrewMemberView) -> Vec<String> {
    let mut ids = crew::member_string_list(m, "worksIn");
    ids.retain(|id| id != "__unassigned__");
    ids
}

/// The part on a computer that takes no folders for a teammate.
fn older_where(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let own = format!("{}'s own folder", m.name);
    let folders = if shared(m).is_empty() { format!("{own}.") } else { format!("{own}, plus folders you share.") };
    part(t, phone, "crew-about-where", &format!("Where {} works", m.name), "", &folders, vec![works_card(s, t, m, phone)])
}

/// The way to a folder that this window can show.
fn reveals(t: &'static Tokens, key: String, path: String, phone: bool) -> El {
    button(t, key, "Open", phone, false, move |s| crate::explorer_host::reveal(s, &path))
}

/// "Open" of a project that has a folder at `path`.
pub(super) fn project_open(s: &State, t: &'static Tokens, project: &str, path: String, phone: bool) -> El {
    let key = format!("crew-about-open-{project}");
    if folder_actions_offered(s) {
        return reveals(t, key, path, phone);
    }
    let id = project.to_owned();
    button(t, key, "Open", phone, false, move |s| super::open_project_in_code(s, &id))
}

/// The teammate's own folder.
pub(super) fn home_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let home = member_home_path(s, m);
    let inside = home.as_deref().and_then(|home| s.crew_ui.folder.of(home));
    let key = "crew-about-open-home";
    place(
        s,
        t,
        Place {
            key: "crew-about-work-home".into(),
            glyph: &i::HOME,
            name: format!("{}'s folder", m.name),
            detail: inside.map(|entries| about_folder::summary(entries, crate::ids::now_ms())).unwrap_or_default(),
            path: home.clone(),
            open: if folder_actions_offered(s) {
                home.map(|path| reveals(t, key.to_owned(), path, phone))
            } else {
                // Nothing here can show a folder of that computer, but Troupe can list it.
                Some(button(t, key, "Open", phone, false, |s| s.select_about_tab(AboutTab::Memory)))
            },
        },
        phone,
    )
}

fn works_card(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let mut rows = vec![home_row(s, t, m, phone)];
    for project_id in shared(m) {
        let project = s.session.projects.store.projects.iter().find(|p| p.id == project_id);
        let path = project.and_then(|p| p.path.as_deref()).map(model::workspace::canonical_path);
        let detail = match (&path, project) {
            (Some(path), _) if s.crew.detailed => path.clone(),
            (Some(_), _) => String::new(),
            (None, Some(_)) => "This project has no folder here".to_owned(),
            (None, None) => "Not on your computer".to_owned(),
        };
        let open = path.clone().map(|path| project_open(s, t, &project_id, path, phone));
        rows.push(place(
            s,
            t,
            Place {
                key: format!("crew-about-work-{project_id}"),
                glyph: &i::FOLDER,
                name: project.map_or_else(|| "A folder you shared".to_owned(), |p| p.name.clone()),
                detail,
                path,
                open,
            },
            phone,
        ));
    }
    card(t, "crew-about-works-card", rows)
}

fn tell_card(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> El {
    let name = &m.name;
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let values = ["all", "needsMe", "quiet"];
    let only = format!("Only when {name} needs me");
    let labels = ["Everything", only.as_str(), "Nothing"];
    let current = m.rest.get("notify").and_then(serde_json::Value::as_str).unwrap_or("all");
    let chosen = values.iter().position(|v| v == &current).unwrap_or(0);
    let id = m.id.clone();
    let pick = move |s: &mut State, n: usize| {
        if n != chosen {
            s.set_member_field(&id, "notify", json!(values[n]));
        }
    };
    let notify = if phone {
        // Three choices do not fit beside each other at a size to read.
        let anchor = "crew-about-notify-pick";
        choices(s, t, NOTIFY, anchor, "Notifications", &labels, Some(chosen), layer, pick);
        let open = s.overlays.is_open(NOTIFY);
        let control = picker(t, anchor, "Notifications", labels[chosen], open, locked, true, |s| s.overlays.open(NOTIFY));
        // "Only when Mia needs me" goes under the word when both have no room on one line.
        // The word keeps its width and takes no more, or the row sees that they fit when they don't.
        let word = title(t, "Notifications", true).shrink_by(0.0);
        shell("crew-about-notify", true).flex_wrap().justify_between().child(word).child(control)
    } else {
        let options: Vec<(&str, Option<usize>)> = labels.iter().map(|l| (*l, None)).collect();
        let control = settings::segmented(t, "crew-about-notify-segmented", "Notifications", &options, chosen, false, move |n, e| {
            let pick = pick.clone();
            let e = if locked { e.disabled(true).focusable(false) } else { e };
            pressed(e, locked, move |s| pick(s, n))
        });
        settings::setting(t, "crew-about-notify", "Notifications", "", Some(control))
    };
    let works = format!("{name} is working");
    let id = m.id.clone();
    let toggle =
        Switch::new(!m.paused).label(works.clone()).size(switch_size(phone)).disabled(locked).build(t).key("crew-member-pause-switch");
    let working = shell("crew-member-pause", phone)
        .role("group")
        .label(works.clone())
        .child(words(t, &works, &format!("Turn off to pause {name}'s routines and tasks from others. {name} still answers what you write."), phone))
        .child(pressed(toggle, locked, move |s| s.pause_crew_member(&id)));
    card(t, "crew-about-tell-card", vec![notify, working])
}

/// "Let <name> go…" under the right-hand column, in the destructive ink.
fn let_go_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let id = m.id.clone();
    let button = Button::new(format!("Let {} go…", m.name))
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Default })
        .ink(t.colors.destructive)
        .disabled(locked)
        .build(t)
        .key("crew-member-let-go")
        // A ghost button's words line up with the cards above it, not its unseen edge.
        .ml(-16.0);
    let button = pressed(button, locked, move |s| s.crew_ui.let_go = Some(id.clone()));
    let mut r = row().key("crew-about-let-go").w_full().pt(8.0).items_center();
    if settings::split() {
        r = r.child(el().key("indent").w(settings::HEADING + settings::split_gap()).h(1.0).a11y_hidden());
    }
    r.child(button)
}

#[cfg(test)]
#[path = "about_job_tests.rs"]
mod tests;
