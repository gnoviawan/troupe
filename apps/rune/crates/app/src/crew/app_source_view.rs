//! The rows that pick what to check in an app: the app, what to check in it, what it has to know
//! for that, and in words what is looked for. The rest is for the form's More: the other details,
//! and how to read the answer when Troupe got that wrong.

use model::automations::tool_arguments::{ArgumentField, ArgumentKind};
use model::crew_app_source::{AppStatus, CheckableApp, Details, ITEM, RESULT, plain, readable, short_path};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::DeviceAccess;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h, panel_icon_button_press};
use ui::base::{Spinner, Switch, SwitchSize};
use ui::overlay::{FieldMenu, Menu, MenuItem};
use ui::type_::sans;
use ui::{Button, ButtonVariant, Textarea};

use super::app_source::{Checks, Host, Look, Part, Picker, Place, Slot, WATCHES, edit};
use super::app_source_words::looks_for;
use super::form_rows::{
    FADE, choices_for, error, note, part, picker as value_picker, pressed, ringed, small_button, under,
};
use super::local_time;
use super::member_view::{older_ways, older_words};
use crate::State;

const APP: &str = "crew-source-app";
const TOOL: &str = "crew-source-tool";
const CHOICE: &str = "crew-source-choice";
const PLACES: [&str; 3] = ["crew-source-list", "crew-source-key", "crew-source-time"];

/// Every menu a picker can open.
pub(super) const MENUS: [&str; 6] = [APP, TOOL, CHOICE, PLACES[0], PLACES[1], PLACES[2]];

/// Said of an app in the menu, where its name stands above.
const ONLY_CHANGES: &str = "Nothing here can be looked at without changing it";
/// The most of an app's own description that is shown.
const DESCRIBED: usize = 140;

/// What every row is drawn with.
struct Draw<'a> {
    s: &'a State,
    t: &'static Tokens,
    host: Host,
    picker: &'a Picker,
    /// The member's name.
    name: &'a str,
    locked: bool,
    touch: bool,
}

/// What a form shows of a picker.
pub(super) struct Rows {
    /// Top to bottom.
    pub first: Vec<El>,
    /// For the form's More, while that is unfolded.
    pub more: Vec<El>,
}

/// `name` is the member's. Menus go in `menus`, over every surface.
#[allow(clippy::too_many_arguments)]
pub(super) fn rows(
    s: &State,
    t: &'static Tokens,
    host: Host,
    picker: &Picker,
    name: &str,
    locked: bool,
    touch: bool,
    menus: &mut Vec<El>,
) -> Rows {
    let d = Draw { s, t, host, picker, name, locked, touch };
    let mut first = vec![d.app(menus)];
    let mut more = Vec::new();
    if picker.app.is_some() {
        first.push(d.tool(menus));
    }
    if picker.tool.is_some() {
        first.extend(d.details(menus));
        first.push(d.look());
        if picker.more {
            more.extend(d.fault(Part::More).map(|fault| fault.pt(10.0)));
            more.extend(d.other_details(menus));
            more.push(d.paths(menus));
        }
    }
    Rows { first, more }
}

/// "Looks for new mail in INBOX.", once it is picked what to check.
pub(super) fn looks_for_words(picker: &Picker) -> Option<String> {
    Some(looks_for(picker.app_name()?, picker.tool.as_deref()?, &picker.arguments()))
}

/// The first line of an app's description, cut at a word.
fn brief(words: &str) -> String {
    let line = plain(words.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or(""));
    if line.chars().count() <= DESCRIBED {
        return line;
    }
    let cut: String = line.chars().take(DESCRIBED).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end_matches([',', '.', ' ']))
}

fn trouble(app: &CheckableApp) -> Option<&'static str> {
    match app.status {
        AppStatus::SignInNeeded => Some("Needs sign-in"),
        AppStatus::Unavailable => Some("Didn't answer"),
        AppStatus::Ready => app.tools.is_empty().then_some(ONLY_CHANGES),
    }
}

impl Draw<'_> {
    fn button(&self, key: &str, label: &str, press: impl Fn(&mut State) + Clone + 'static) -> El {
        let out = Button::new(label).variant(ButtonVariant::Secondary).disabled(self.locked);
        pressed(small_button(self.t, out, self.touch).key(key.to_owned()), self.locked, press)
    }

    /// What is off about a choice, with the button that helps.
    fn helped(&self, words: &str, button: Option<El>) -> El {
        let words = note(self.t, words, self.touch).role("status").grow(1.0).shrink().min_w(0.0);
        under(row().w_full().gap(12.0).items_center().child(words).children(button))
    }

    fn fault(&self, part: Part) -> Option<El> {
        let (_, why) = self.picker.error.as_ref().filter(|(at, _)| *at == part)?;
        Some(under(error(self.t, why, self.touch).key("crew-source-error")))
    }

    /// The host can be asked now.
    fn live(&self) -> bool {
        self.s.session.status == client::link::Status::Live
    }

    /// The host is on its way to say what the apps offer.
    fn reading(&self) -> bool {
        matches!(self.picker.checks, Checks::Wanted | Checks::Asking(_)) && self.s.crew_apps_view_only().is_none()
    }

    fn app(&self, menus: &mut Vec<El>) -> El {
        let (t, host, picker) = (self.t, self.host, self.picker);
        let asking = self.reading();
        let value = picker.app_name().unwrap_or("Pick an app");
        let still = self.locked || picker.apps.is_empty();
        let mut head = part(t, "App", self.touch);
        if asking && self.live() {
            head = head.child(Spinner::new().size(14.0).label("Looking at the apps").build(t.colors.muted_foreground, false));
        }
        let open = self.s.overlays.is_open(APP);
        head = head.child(
            value_picker(t, "crew-source-app-pick", "App", value, open, still, self.touch, |s| s.overlays.open(APP)),
        );
        if open && !still {
            let mut menu = Menu::new(APP).name("App").touch(self.touch).width(280.0).max_height(320.0).open(true).on_close(|s: &mut State| s.close(APP));
            for app in &picker.apps {
                let id = app.server_id.clone();
                let mut item = MenuItem::new(app.name.clone())
                    .picked(picker.app.as_ref() == Some(&id))
                    .disabled(trouble(app) == Some(ONLY_CHANGES))
                    .on_select(move |s: &mut State| {
                        s.close(APP);
                        if let Some(picker) = (host.get)(s) {
                            picker.pick_app(&id);
                        }
                    });
                if let Some(trouble) = trouble(app) {
                    item = item.description(trouble);
                }
                menu = menu.item(item);
            }
            menu.overlay(t, menus, "crew-source-app-pick");
        }
        let out = col().key("crew-source-app-row").w_full().child(head).children(self.app_note());
        out.children(self.fault(Part::App))
    }

    /// Why the app can't be used, or why there is none to pick.
    fn app_note(&self) -> Option<El> {
        let (host, picker, name) = (self.host, self.picker, self.name);
        let again = |label: &str| {
            self.button("crew-source-again", label, move |s: &mut State| {
                if let Some(picker) = (host.get)(s) {
                    picker.ask_again();
                }
            })
        };
        let add = || {
            let member = picker.member.clone();
            self.button("crew-source-add", &self.s.app_words("Add an app"), move |s: &mut State| {
                (host.leave)(s);
                s.open_crew_apps(Some(&member));
            })
        };
        if let Some(why) = self.s.crew_apps_view_only() {
            let watches = self.s.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly);
            return Some(self.helped(if watches { WATCHES } else { why }, None));
        }
        match &picker.checks {
            // Two buttons have no room beside the words.
            Checks::Unsupported => {
                let words = note(self.t, &older_words(self.s, "use apps here"), self.touch).role("status");
                return Some(under(col().w_full().gap(8.0).child(words).child(older_ways(self.t, again("Check again"), self.touch))));
            }
            Checks::Failed(why) => return Some(self.helped(why, Some(again("Try again")))),
            Checks::Ready => {}
            Checks::Unread | Checks::Wanted | Checks::Asking(_) if self.live() => return None,
            Checks::Unread | Checks::Wanted | Checks::Asking(_) => {
                return Some(self.helped("Not connected. The apps show once the connection is back.", None));
            }
        }
        let Some(id) = &picker.app else {
            let words = if picker.apps.is_empty() {
                format!("{name} has no apps yet.")
            } else if picker.apps.iter().all(|app| trouble(app) == Some(ONLY_CHANGES)) {
                format!("None of {name}'s apps has something to look at without changing it.")
            } else {
                return None;
            };
            return Some(self.helped(&words, Some(add())));
        };
        let called = picker.app_name().unwrap_or(id);
        let Some(app) = picker.app_now() else {
            return Some(self.helped(&format!("{name} doesn't have {called}."), Some(add())));
        };
        match app.status {
            AppStatus::SignInNeeded => {
                let (member, app, server) = (picker.member.clone(), app.name.clone(), id.clone());
                let sign_in = self.button("crew-source-sign-in", &self.s.app_words("Sign in"), move |s: &mut State| {
                    (host.leave)(s);
                    s.open_member_app(&member, Some(&app), Some(&server));
                });
                Some(self.helped(&format!("{called} needs you to sign in."), Some(sign_in)))
            }
            AppStatus::Unavailable => Some(self.helped(&format!("{called} didn't answer."), Some(again("Try again")))),
            AppStatus::Ready if app.tools.is_empty() => {
                Some(self.helped(&format!("This app has nothing that {name} can look at without changing it."), None))
            }
            AppStatus::Ready => None,
        }
    }

    fn tool(&self, menus: &mut Vec<El>) -> El {
        let (t, host, picker) = (self.t, self.host, self.picker);
        let app = picker.app_now();
        let tools = app.map(|app| app.tools.as_slice()).unwrap_or_default();
        let picked = picker.tool.as_deref().map(|tool| picker.label_of(tool));
        let still = self.locked || tools.is_empty();
        let open = self.s.overlays.is_open(TOOL);
        let head = part(t, "What to check", self.touch).child(
            value_picker(
                t,
                "crew-source-tool-pick",
                "What to check",
                picked.as_deref().unwrap_or("Pick what to check"),
                open,
                still,
                self.touch,
                |s| s.overlays.open(TOOL),
            ),
        );
        if open && !still {
            let mut menu =
                Menu::new(TOOL).name("What to check").touch(self.touch).width(320.0).max_height(320.0).open(true).on_close(|s: &mut State| s.close(TOOL));
            for tool in tools {
                let name = tool.name.clone();
                let mut item = MenuItem::new(picker.label_of(&name)).picked(picker.tool.as_ref() == Some(&name)).on_select(
                    move |s: &mut State| {
                        s.close(TOOL);
                        if let Some(picker) = (host.get)(s) {
                            picker.pick_tool(&name);
                        }
                    },
                );
                if let Some(words) = tool.description.as_deref().map(brief).filter(|words| !words.is_empty()) {
                    item = item.description(words);
                }
                menu = menu.item(item);
            }
            menu.overlay(t, menus, "crew-source-tool-pick");
        }
        let words = match picker.tool_now() {
            Some(tool) => tool.description.as_deref().map(brief).filter(|words| !words.is_empty()),
            None => app
                .filter(|app| app.status == AppStatus::Ready && !app.tools.is_empty() && picked.is_some())
                .map(|app| format!("{} doesn't offer this any more. Pick something else.", app.name)),
        };
        col()
            .key("crew-source-tool-row")
            .w_full()
            .child(head)
            .children(words.map(|words| under(note(t, &words, self.touch).key("crew-source-tool-words"))))
            .children(self.fault(Part::Tool))
    }

    /// Where a field of the tool's is in what was filled in.
    fn at(&self, field: &ArgumentField) -> Option<usize> {
        self.picker.details.iter().position(|detail| detail.name.text == field.name)
    }

    /// What the app has to know, under names that say what it is.
    fn details(&self, menus: &mut Vec<El>) -> Option<El> {
        let fields = self.picker.first_fields();
        let fault = self.fault(Part::Details);
        if fields.is_empty() && fault.is_none() {
            return None;
        }
        let mut body = col().w_full().px(14.0).pt(4.0).pb(10.0).gap(12.0);
        for field in &fields {
            body = body.children(self.at(field).map(|n| self.field(n, field, menus)));
        }
        Some(col().key("crew-source-details-row").w_full().child(body).children(fault))
    }

    /// The details the app can do without, and those under names of its own.
    fn other_details(&self, menus: &mut Vec<El>) -> Option<El> {
        let (t, host, picker, touch) = (self.t, self.host, self.picker, self.touch);
        let shape = picker.tool_now().map(|tool| tool.details());
        if shape.is_none() && self.reading() {
            return None;
        }
        let (fields, first) = (picker.fields(), picker.first_fields());
        let named = |n: usize| fields.iter().any(|field| self.at(field) == Some(n));
        // What is stored and the tool does not name, or anything while the tool is not known.
        let loose: Vec<usize> = (0..picker.details.len()).filter(|n| !named(*n)).collect();
        let by_name = shape == Some(Details::Unknown);
        let rest: Vec<&ArgumentField> = fields.iter().filter(|field| !first.contains(field)).collect();
        if rest.is_empty() && loose.is_empty() && !by_name {
            return None;
        }
        let mut body = col().key("crew-source-other-details").w_full().px(14.0).py(10.0).gap(12.0).child(
            text("Other details").font(sans(if touch { 15.0 } else { 12.0 }, 500.0, 16.0)).color(t.colors.foreground),
        );
        for field in rest {
            body = body.children(self.at(field).map(|n| self.field(n, field, menus)));
        }
        body = body.children(loose.iter().map(|n| self.loose(*n)));
        if by_name {
            let add = self.button("crew-source-detail-add", "Add a detail", move |s: &mut State| {
                if let Some(picker) = (host.get)(s) {
                    picker.details.push(Default::default());
                }
            });
            body = body.child(note(t, "The app doesn't say what it needs. Most checks need nothing here.", touch)).child(add.self_start());
        }
        Some(body)
    }

    fn label(&self, words: &str) -> El {
        text(words.to_owned())
            .font(sans(if self.touch { 15.0 } else { 12.0 }, 400.0, 16.0))
            .color(self.t.colors.foreground)
            .wrap()
            .shrink()
            .min_w(0.0)
    }

    fn input(&self, slot: Slot, label: &str, hint: &str) -> El {
        let (host, touch) = (self.host, self.touch);
        let Some(value) = self.text_of(slot) else { return col() };
        let field = panel_field_h(self.t, value, hint, touch, if touch { 44.0 } else { 28.0 }).label(label.to_owned());
        if self.locked {
            return panel_field_disabled(self.t, field);
        }
        ringed(self.t, field).on_edit_menu(move |s: &mut State| edit(s, host, slot)).on_input_change(move |s: &mut State, _| {
            if let Some(picker) = (host.get)(s) {
                match slot {
                    Slot::Path(_) => picker.path_typed(),
                    Slot::Name(_) | Slot::Value(_) => picker.changed(),
                }
            }
        })
    }

    fn text_of(&self, slot: Slot) -> Option<&rune::TextEdit> {
        match slot {
            Slot::Name(at) => self.picker.details.get(at).map(|detail| &detail.name),
            Slot::Value(at) => self.picker.details.get(at).map(|detail| &detail.value),
            Slot::Path(place) => Some(self.picker.path(place)),
        }
    }

    fn field(&self, at: usize, field: &ArgumentField, menus: &mut Vec<El>) -> El {
        let (t, host, touch) = (self.t, self.host, self.touch);
        let label = readable(&field.name);
        let key = format!("crew-source-detail-{}", field.name);
        let value = &self.picker.details[at].value;
        let words = field.description.as_deref().map(brief).filter(|words| !words.is_empty());
        let words = words.map(|words| note(t, &words, touch));
        let set = move |s: &mut State, value: &str| {
            if let Some(picker) = (host.get)(s) {
                picker.set_detail(at, value);
            }
        };
        let beside = |control: El| {
            row().w_full().gap(12.0).items_center().child(row().grow(1.0).shrink().child(self.label(&label))).child(control)
        };
        let control = match field.kind {
            // A switch that nobody has set reads as off, which only one the tool requires is.
            ArgumentKind::Boolean if field.required && !value.text.is_empty() => {
                let on = value.text.trim() == "true";
                let switch = Switch::new(on)
                    .size(if touch { SwitchSize::Default } else { SwitchSize::Sm })
                    .label(label.clone())
                    .disabled(self.locked)
                    .build(t)
                    .key(key);
                beside(pressed(switch, self.locked, move |s| set(s, if on { "false" } else { "true" })))
            }
            ArgumentKind::Boolean | ArgumentKind::Enum => {
                let mut options: Vec<(String, String)> = match field.kind {
                    ArgumentKind::Boolean => vec![("true".to_owned(), "On".to_owned()), ("false".to_owned(), "Off".to_owned())],
                    _ => field.options.iter().flatten().map(|option| (option.clone(), plain(option))).collect(),
                };
                // An optional choice can be taken back.
                if !field.required {
                    options.insert(0, (String::new(), "Not set".to_owned()));
                }
                let picked = options.iter().position(|(option, _)| *option == value.text);
                let words = match picked {
                    Some(at) => options[at].1.as_str(),
                    None if value.text.is_empty() => "Pick one",
                    None => value.text.as_str(),
                };
                let open = self.s.overlays.is_open(CHOICE) && self.picker.choosing == at;
                if open {
                    let shown: Vec<&str> = options.iter().map(|(_, words)| words.as_str()).collect();
                    let values: Vec<String> = options.iter().map(|(option, _)| option.clone()).collect();
                    choices_for(self.s, t, CHOICE, &key, &label, &shown, picked, touch, menus, move |s, n| set(s, &values[n]));
                }
                beside(value_picker(t, &key, &label, words, open, self.locked, touch, move |s: &mut State| {
                    if let Some(picker) = (host.get)(s) {
                        picker.choosing = at;
                    }
                    s.overlays.open(CHOICE);
                }))
            }
            ArgumentKind::Json => {
                let area = Textarea::new(value).label(label.clone()).placeholder("JSON").rows(3).coarse(touch).disabled(self.locked).build(t);
                let area = if self.locked { area } else { ringed(t, area) };
                col().w_full().gap(6.0).child(self.label(&label)).child(
                    area.key(key).w_full().on_edit_menu(move |s: &mut State| edit(s, host, Slot::Value(at))).on_input_change(
                        move |s: &mut State, _| {
                            if let Some(picker) = (host.get)(s) {
                                picker.changed();
                            }
                        },
                    ),
                )
            }
            ArgumentKind::String | ArgumentKind::Number | ArgumentKind::Integer => col()
                .w_full()
                .gap(6.0)
                .child(self.label(&label))
                .child(self.input(Slot::Value(at), &label, "").key(key).w_full()),
        };
        col().w_full().gap(4.0).child(control).children(words)
    }

    /// A detail by name and value, for a tool that does not say what it takes.
    fn loose(&self, at: usize) -> El {
        let host = self.host;
        let remove = panel_icon_button_press(self.t, &i::X, "Remove this detail", move |s: &mut State, _| {
            if let Some(picker) = (host.get)(s)
                && at < picker.details.len()
            {
                picker.details.remove(at);
                picker.changed();
            }
        });
        let name = self.input(Slot::Name(at), "Name", "Name").key(format!("crew-source-loose-name-{at}"));
        let value = self.input(Slot::Value(at), "Value", "Value").key(format!("crew-source-loose-value-{at}"));
        let remove = (!self.locked).then_some(remove);
        let line = || row().w_full().gap(8.0).items_center();
        if self.touch {
            // Side by side they are too narrow to read on a phone.
            let head = line().child(name.grow(1.0).min_w(0.0)).children(remove);
            return col().key(format!("crew-source-loose-{at}")).w_full().gap(8.0).child(head).child(value.w_full());
        }
        line()
            .key(format!("crew-source-loose-{at}"))
            .child(name.w(160.0))
            .child(value.grow(1.0).min_w(0.0))
            .children(remove)
    }

    /// What is looked for, in words, and what is there now.
    fn look(&self) -> El {
        let (t, host, picker, touch) = (self.t, self.host, self.picker, self.touch);
        let c = &t.colors;
        let asking = matches!(picker.look, Look::Asking(_));
        let label = match picker.look {
            Look::Asking(_) => "Looking…",
            Look::Found(_) => "Look again",
            Look::Not => "See what's there",
        };
        let off = self.locked || asking || !self.live();
        let press = Button::new(label).variant(ButtonVariant::Secondary).disabled(off);
        let press = pressed(small_button(t, press, touch).key("crew-source-look"), off, move |s| s.look_into_app(host));
        let words = looks_for_words(picker).unwrap_or_default();
        let words = note(t, &words, touch).key("crew-source-looks-for").grow(1.0).shrink().min_w(0.0);
        let mut head = row().w_full().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().child(words);
        if asking {
            head = head.child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false));
        }
        let mut out = col().key("crew-source-look-row").w_full().child(head.child(press));
        if !self.live() && self.s.crew_apps_view_only().is_none() {
            let words = "Not connected. You can look once the connection is back.";
            out = out.child(under(note(t, words, touch).key("crew-source-offline").role("status")));
        }
        if let Some(words) = picker.found_words(self.name) {
            out = out.child(under(note(t, &words, touch).key("crew-source-found").role("status")));
        }
        let shown = picker.found().filter(|list| !list.preview.is_empty());
        if let Some(list) = shown {
            let now = crate::ids::now_ms() as i64;
            let items = list.preview.iter().enumerate().map(|(n, item)| {
                let title = plain(&item.title);
                let title = if title.trim().is_empty() { "No title".to_owned() } else { title };
                row()
                    .key(format!("crew-source-item-{n}"))
                    .w_full()
                    .gap(12.0)
                    .child(
                        text(title)
                            .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 18.0))
                            .color(c.foreground)
                            .single_line()
                            .truncate_fade_width(FADE)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .children(item.at.map(|at| {
                        text(local_time::ended(at, now))
                            .font(sans(if touch { 13.0 } else { 12.0 }, 400.0, 18.0))
                            .color(c.muted_foreground)
                            .single_line()
                    }))
            });
            out = out.child(under(col().key("crew-source-items").w_full().gap(4.0).children(items)));
        }
        out.children(self.fault(Part::Look))
    }

    /// Which list, what tells its items apart and when they arrived. Troupe fills these in.
    fn paths(&self, menus: &mut Vec<El>) -> El {
        let (t, host, picker, touch) = (self.t, self.host, self.picker, self.touch);
        let (keys, times): (&[String], &[String]) = picker.found().map_or((&[], &[]), |list| (list.keys.as_slice(), list.times.as_slice()));
        let lists: Vec<(String, String)> = match &picker.look {
            Look::Found(lists) => lists
                .iter()
                .map(|list| (list.items.clone(), format!("{} ({})", short_path(RESULT, &list.items), list.count)))
                .collect(),
            _ => Vec::new(),
        };
        let fields = |paths: &[String]| -> Vec<(String, String)> {
            paths.iter().map(|path| (path.clone(), short_path(ITEM, path))).collect()
        };
        let mut arrived = fields(times);
        if !arrived.is_empty() {
            arrived.push((String::new(), "Not used".to_owned()));
        }
        let words = note(t, "Troupe fills this in from what it finds. Change it only when that is wrong.", touch);
        let mut out = col()
            .key("crew-source-paths")
            .w_full()
            .child(under(words).pt(10.0))
            .child(self.place(Place::List, "Which list", "messages", lists, menus))
            .child(self.place(Place::Key, "What tells items apart", "id", fields(keys), menus))
            .child(self.place(Place::Time, "When it arrived", "received_at", arrived, menus));
        if picker.paths_chosen() && !self.locked {
            out = out.child(under(self.button("crew-source-other-lists", "Look for other lists", move |s: &mut State| {
                if let Some(picker) = (host.get)(s) {
                    picker.drop_paths();
                }
                s.look_into_app(host);
            })));
        }
        out
    }

    /// A path: one of the `options` (path and words) the answer has, or written by hand.
    fn place(&self, place: Place, title: &str, hint: &str, options: Vec<(String, String)>, menus: &mut Vec<El>) -> El {
        let (t, host, picker, touch) = (self.t, self.host, self.picker, self.touch);
        let overlay = PLACES[place as usize];
        let key = format!("{overlay}-pick");
        let by_hand = picker.by_hand(place) || options.is_empty();
        let mut head = part(t, title, touch);
        if !options.is_empty() {
            let typed = picker.path(place).text.as_str();
            let at = options.iter().position(|(path, _)| *path == picker.full_path(place)).filter(|_| !by_hand);
            let value = match at {
                Some(at) => options[at].1.as_str(),
                None if by_hand => "By hand",
                None if typed.is_empty() => "Pick one",
                None => typed,
            };
            let mut labels: Vec<&str> = options.iter().map(|(_, words)| words.as_str()).collect();
            labels.push("Write it by hand");
            let paths: Vec<String> = options.iter().map(|(path, _)| path.clone()).collect();
            let picked = if by_hand { Some(paths.len()) } else { at };
            choices_for(self.s, t, overlay, &key, title, &labels, picked, touch, menus, move |s, n| {
                if let Some(picker) = (host.get)(s) {
                    match paths.get(n) {
                        Some(path) => picker.pick_path(place, path),
                        None => picker.write_by_hand(place),
                    }
                }
            });
            head = head.child(
                value_picker(
                    t,
                    &key,
                    title,
                    value,
                    self.s.overlays.is_open(overlay),
                    self.locked,
                    touch,
                    move |s| s.overlays.open(overlay),
                ),
            );
        }
        let out = col().key(format!("{overlay}-row")).w_full();
        if !by_hand {
            return out.child(head);
        }
        let field = self.input(Slot::Path(place), title, hint).key(format!("{overlay}-hand"));
        if options.is_empty() && !touch {
            return out.child(head.child(field.w(200.0)));
        }
        out.child(head).child(under(field.w_full()))
    }
}
