//! The Job tab: the ROLE.md editor (saved on blur and on Ctrl+Enter), the folders the
//! member works in, when its events reach the user, the Working switch, and Let go.

use model::crew::{self, CrewMemberView};
use rune::{El, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::FieldMenu;
use ui::settings::{self, card, switch_row_with};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Textarea};

use crate::State;

use crate::crew::about_state::ROLE_KEY;
use super::{folder_actions_offered, member_home_path, section};

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Vec<El> {
    vec![
        section(
            t,
            "crew-about-what",
            &format!("What {} does", m.name),
            &format!("Sent with every message, so {} never forgets the job.", m.name),
            vec![role_editor(s, t, m, phone)],
        ),
        section(
            t,
            "crew-about-where",
            &format!("Where {} works", m.name),
            &format!("{}'s own folder, plus folders you share.", m.name),
            vec![works_card(s, t, m)],
        ),
        section(
            t,
            "crew-about-tell",
            "Tell me when",
            &format!("What {} can reach you about.", m.name),
            vec![tell_card(s, t, m)],
        ),
        let_go_row(s, t, m),
    ]
}

/// ROLE.md as a multiline field. The poll loop saves it on blur; Ctrl+Enter saves at once.
fn role_editor(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    if s.crew_ui.role.member.as_deref() != Some(m.id.as_str()) {
        return text("Loading the job…")
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .key("crew-about-role-loading");
    }
    let role = &s.crew_ui.role;
    let mut out = col().key("crew-about-role-editor").w_full().gap(6.0).items_stretch();
    if role.locked {
        out = out.child(
            text(crate::crew::members::ROLE_TOO_LONG)
                .font(sans(12.0, 400.0, 18.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .key("crew-about-role-locked"),
        );
    }
    out = out.child(
        Textarea::new(&role.edit)
            .label(format!("What {} does", m.name))
            .rows(8)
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
        out = out.child(
            row()
                .key("crew-about-role-conflict")
                .w_full()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(
                    text("Someone else changed this job while you were editing.")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                        .color(t.colors.warning)
                        .wrap()
                        .grow(1.0)
                        .min_w(180.0),
                )
                .child(
                    Button::new("Use saved")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .disabled(locked || role.locked)
                        .build(t)
                        .key("crew-about-role-use-saved")
                        .min_h(if phone { 44.0 } else { 28.0 })
                        .on_press(|s: &mut State| s.use_saved_about_role()),
                )
                .child(
                    Button::new("Keep mine")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Xs)
                        .disabled(locked || role.locked)
                        .build(t)
                        .key("crew-about-role-keep-mine")
                        .min_h(if phone { 44.0 } else { 28.0 })
                        .on_press(|s: &mut State| s.overwrite_about_role()),
                ),
        );
    }
    out.child(
        row().w_full().justify_end().child(
            text(model::crew::role_bytes_counter(&role.edit.text))
                .key("crew-about-role-counter")
                .font(sans(11.0, 400.0, 16.0))
                .color(if role.edit.text.len() >= model::crew::MAX_ROLE_BYTES {
                    t.colors.warning
                } else {
                    t.colors.muted_foreground
                }),
        ),
    )
}

/// One folder row of the works card: its icon, name and path, then the action.
fn folder_row(t: &Tokens, key: String, glyph: &'static rune::Icon, title: String, detail: String, action: Option<El>) -> El {
    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(title)
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate(),
        );
    if !detail.is_empty() {
        words = words.child(
            text(detail)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate(),
        );
    }
    let mut r = row()
        .key(key)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(icon(glyph, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(words);
    if let Some(action) = action {
        r = r.child(action);
    }
    r
}

/// A local file-manager Open for one folder, when the desktop shell offers it.
fn open_button(t: &'static Tokens, key: String, path: &str) -> El {
    let path = path.to_owned();
    Button::new("Open")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key(key)
        .min_h(28.0)
        .on_press(move |s: &mut State| crate::explorer_host::reveal(s, &path))
}

fn works_card(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let offered = folder_actions_offered(s);
    let mut rows = Vec::new();
    let home = member_home_path(s, m);
    rows.push(folder_row(
        t,
        "crew-about-work-home".into(),
        &i::HOME,
        format!("{}'s folder", m.name),
        home.clone().unwrap_or_else(|| format!("Open {}'s chat once to load the folder", m.name)),
        match (&home, offered) {
            (Some(path), true) => Some(open_button(t, "crew-about-open-home".into(), path)),
            _ => None,
        },
    ));
    for project_id in crew::member_string_list(m, "worksIn") {
        if project_id == "__unassigned__" {
            continue;
        }
        let project = s.session.projects.store.projects.iter().find(|p| p.id == project_id);
        let (title, path) = match project {
            Some(p) => (p.name.clone(), p.path.clone()),
            None => (project_id.clone(), None),
        };
        let detail = match (&path, project) {
            (Some(path), _) => model::workspace::canonical_path(path),
            (None, Some(_)) => "This project has no folder here".to_owned(),
            (None, None) => "Not on this computer".to_owned(),
        };
        rows.push(folder_row(
            t,
            format!("crew-about-work-{project_id}"),
            &i::FOLDER,
            title,
            detail,
            match (&path, offered) {
                (Some(path), true) => Some(open_button(t, format!("crew-about-open-{project_id}"), &model::workspace::canonical_path(path))),
                _ => None,
            },
        ));
    }
    card(t, "crew-about-works-card", rows)
}

fn tell_card(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let values = ["all", "needsMe", "quiet"];
    let labels = [
        "Everything".to_owned(),
        format!("Only when {} needs me", m.name),
        "Nothing".to_owned(),
    ];
    let current = m.rest.get("notify").and_then(serde_json::Value::as_str).unwrap_or("all");
    let chosen = values.iter().position(|v| v == &current).unwrap_or(0);
    let options: Vec<(&str, Option<usize>)> = labels.iter().map(|l| (l.as_str(), None)).collect();
    let id = m.id.clone();
    let notify = settings::segmented(t, "crew-about-notify-segmented", "Notifications", &options, chosen, false, move |i, e| {
        let id = id.clone();
        let e = if locked { e.disabled(true).focusable(false) } else { e };
        e.on_press(move |s: &mut State| {
            if i != chosen {
                s.set_member_field(&id, "notify", json!(values[i]));
            }
        })
    });
    let pause_id = m.id.clone();
    let working = switch_row_with(
        t,
        "crew-member-pause",
        "Working",
        &format!("Pause stops {}'s routines and hand-offs until you turn them back on.", m.name),
        !m.paused,
        locked,
        move |e| {
            e.on_press(move |s: &mut State| s.pause_crew_member(&pause_id))
        },
    );
    card(
        t,
        "crew-about-tell-card",
        vec![
            settings::setting(t, "crew-about-notify", "Notifications", "", Some(notify)),
            working,
        ],
    )
}

/// "Let <name> go…" under the right-hand column, in the destructive ink.
fn let_go_row(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let id = m.id.clone();
    let button = Button::new(format!("Let {} go…", m.name))
        .variant(ButtonVariant::Ghost)
        .ink(t.colors.destructive)
        .disabled(locked)
        .build(t)
        .key("crew-member-let-go")
        .min_h(32.0)
        .on_press(move |s: &mut State| s.crew_ui.let_go = Some(id.clone()));
    let mut r = row().key("crew-about-let-go").w_full().pt(8.0).items_center();
    if settings::split() {
        r = r.child(el().key("indent").w(ui::settings::HEADING + ui::settings::SPLIT_GAP).h(1.0).a11y_hidden());
    }
    r.child(button)
}
