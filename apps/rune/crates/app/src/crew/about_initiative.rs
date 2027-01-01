//! The Initiative tab (mockup 74): how much a member does alone. One who looks around has the rest
//! too: what is looked at, when, the limits, the kinds that are never suggested and how the last
//! looks ended.

use model::crew::CrewMemberView;
use model::crew_app_source::{AppSource, plain, readable};
use model::crew_asks::acts_unasked;
use model::crew_initiative::{CrewLook, HoldReason, Level, LookOutcome, LookRun, MemberInitiative, Status};
use model::crew_initiative_settings::{
    DAYS, Field, LOOK_EVERY, MAX_LOOKS, MAX_LOOKS_PER_DAY, MIN_LOOKS_PER_DAY, PERCENTS, Setting,
};
use model::crew_routine_event::every_words;
use rune::{El, TextEdit, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::panel_styles::{panel_field_disabled, panel_field_h, pressed_toggle};
use ui::overlay::{FieldMenu, Menu, MenuItem};
use ui::paint::shadows;
use ui::settings::{Stepper, card, stepper};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

use super::rows::{blank, button, detail, leads, older, part, says, shell, title};
use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::approval_settings::always_asks_words;
use crate::crew::ai_pick::{opens, pick_line};
use crate::crew::form_rows::{FADE, choices, error, line, picker, picker_box, pressed, under, value};
use crate::crew::initiative_settings::{FROM, HoursEdit, Spot, TO, edit_from, edit_to};
use crate::crew::local_time;
use crate::crew::routine_parts::{device_zone, held, time};
use crate::model_picker::PickFor;

const EVERY: &str = "crew-initiative-every";
const STOP: &str = "crew-initiative-stop";
const LOOK_MENU: &str = "crew-look-menu";
const LOOKS_WITH: &str = "Looks with";

/// What always asks, in the few words this page has room for.
const ASKS_FIRST: &str = "Paying, deleting and writing to many people always asks you first.";

/// What a level's card says under its name.
fn level_words(level: Level) -> &'static str {
    match level {
        Level::Quiet => "Only routines and what you ask",
        Level::Suggest => "Looks around, you press Start",
        Level::Act => "Does what's on the list, tells you after",
        Level::Unknown => "",
    }
}

/// The levels to pick from. The host takes no "Act" from this client yet, so it only shows on a
/// member who has it already.
pub(in crate::crew) fn levels(now: Level) -> Vec<Level> {
    let mut out = vec![Level::Quiet, Level::Suggest];
    if !out.contains(&now) {
        out.push(now);
    }
    out
}

/// What every part is drawn with.
struct Draw<'a> {
    s: &'a State,
    t: &'static Tokens,
    m: &'a CrewMemberView,
    /// With what is on its way to the host in it.
    x: &'a MemberInitiative,
    locked: bool,
    phone: bool,
}

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let x = match (&s.crew_ui.initiative.list.status, s.member_initiative(&m.id)) {
        (Status::Ready, Some(x)) => x,
        (status, _) => return vec![alone(s, t, m, phone, vec![not_ready(s, t, status, phone)])],
    };
    let d = Draw { s, t, m, x: &x, locked: s.ideas_locked(), phone };
    let quiet = x.level == Level::Quiet;
    let mut out = vec![alone(s, t, m, phone, d.level())];
    // One who looks at nothing has nothing to set.
    if !quiet {
        out.push(d.looks(layer));
    }
    out.extend(crate::crew::own_rules::section(s, t, m, quiet, phone));
    if !quiet {
        out.extend([d.when(layer), d.limits(layer)]);
        out.extend(d.muted());
        out.extend(d.last_looks());
    }
    out
}

fn alone(s: &State, t: &Tokens, m: &CrewMemberView, phone: bool, content: Vec<El>) -> El {
    let name = &m.name;
    // The short words would be untrue of an AI that is known not to ask.
    let asks = if acts_unasked(s.crew.asks.as_ref(), m) { always_asks_words(s) } else { ASKS_FIRST };
    part(t, phone, "crew-initiative", &format!("How much {name} does alone"), "", asks, content)
}

/// What stands in for the settings until the host has sent them.
pub(in crate::crew) fn not_ready(s: &State, t: &'static Tokens, status: &Status, phone: bool) -> El {
    let again = |label| button(t, "crew-initiative-retry", label, phone, false, State::retry_initiative);
    match status {
        Status::Unsupported => {
            let it = "let teammates look around for you";
            older(s, t, "crew-initiative-unsupported", &i::COMPASS, it, phone, again("Check again"))
        }
        Status::Error(_) => {
            let title = "Could not read who looks around";
            let why = "Your computer did not answer.";
            blank(t, "crew-initiative-error", &i::ALERT_TRIANGLE, title, why, phone, Some(again("Try again")))
        }
        Status::Loading | Status::Ready => {
            card(t, "crew-initiative-loading", vec![says(t, "loading", "Loading…", phone)])
        }
    }
}

impl Draw<'_> {
    fn fault(&self, spot: &Spot) -> Option<El> {
        let why = self.s.crew_ui.initiative.settings.error(&self.m.id, spot)?;
        Some(under(error(self.t, why, self.phone).key("crew-initiative-fault")))
    }

    fn field_fault(&self, field: Field) -> Option<El> {
        self.fault(&Spot::Field(field))
    }

    /// 46 px as the design draws this tab's rows, with room for a finger on a phone.
    fn line(&self, title: &str) -> El {
        line(self.t, title, self.phone).min_h(if self.phone { 52.0 } else { 46.0 })
    }

    fn quiet_words(&self, words: &str) -> El {
        value(self.t, words, self.phone).shrink_by(0.0)
    }

    fn button(&self, key: String, label: &str, press: impl Fn(&mut State) + 'static) -> El {
        button(self.t, key, label, self.phone, self.locked, press)
    }

    fn part(&self, key: &str, title: &str, meta: &str, note: &str, content: Vec<El>) -> El {
        part(self.t, self.phone, key, title, meta, note, content)
    }

    /// The way to give the member an app, where nothing can be looked at without one.
    fn to_abilities(&self) -> El {
        self.button("crew-look-abilities".to_owned(), "Open Abilities", |s| s.select_about_tab(AboutTab::Abilities))
    }

    fn level(&self) -> Vec<El> {
        let cards = levels(self.x.level).into_iter().map(|level| self.level_card(level));
        let group = if self.phone { col().items_stretch() } else { row().items_stretch() };
        let group = group
            .key("crew-initiative-levels")
            .role("radiogroup")
            .label(format!("How much {} does alone", self.m.name))
            .w_full()
            .gap(8.0)
            .children(cards);
        let mut out: Vec<El> = self.paused().into_iter().collect();
        out.push(group);
        let says = self.holding().or_else(|| self.in_a_sentence());
        if let Some(why) = self.s.crew_ui.initiative.settings.error(&self.m.id, &Spot::Field(Field::Level)) {
            let why = error(self.t, why, self.phone).key("crew-initiative-level-error").shrink().min_w(0.0);
            let no_app = self.x.level == Level::Quiet && !self.s.member_has_apps(&self.m.id);
            let line = row().w_full().gap(12.0).items_center().child(why).children(no_app.then(|| self.to_abilities()));
            out.push(line);
        }
        out.extend(says);
        out
    }

    /// What Quiet comes to. For one who looks around the page says when, further down.
    fn in_a_sentence(&self) -> Option<El> {
        let name = &self.m.name;
        let words = format!("{name} does only what you ask and {name}'s routines.");
        (self.x.level == Level::Quiet).then(|| detail(self.t, &words, self.phone).key("crew-initiative-sentence"))
    }

    fn level_card(&self, level: Level) -> El {
        let c = &self.t.colors;
        let on = self.x.level == level;
        let (name, says) = (level.label(), level_words(level));
        let out = col()
            .key(format!("crew-initiative-level-{}", name.to_lowercase().replace(' ', "-")))
            .role("radio")
            .label(if says.is_empty() { name.to_owned() } else { format!("{name}. {says}") })
            .checked(on)
            .min_h(64.0)
            .px(14.0)
            .py(10.0)
            .gap(2.0)
            .justify_center()
            .radius(10.0)
            .fill(c.card)
            .focus_ring(2.0, 2.0, c.focus_ring)
            .child(text(name).font(sans(if self.phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground))
            .child(detail(self.t, says, self.phone));
        let out = if self.phone { out.w_full() } else { out.w(0.0).grow(1.0).min_w(0.0) };
        // The ring is drawn inside the card, so picking one moves nothing.
        let out = shadows(out, &self.t.shadows.shadow_control);
        let out = if on { out.border(1.5, c.foreground) } else { out };
        if self.locked || level == Level::Unknown {
            return out.disabled(true).opacity(0.6);
        }
        let id = self.m.id.clone();
        let out = if on { out } else { out.hover(c.row_hover) };
        out.focusable(true).on_press(move |s: &mut State| s.choose_level(&id, level))
    }

    fn is_paused(&self) -> bool {
        self.m.paused || held(self.s, &self.m.id, crate::ids::now_ms() as i64)
    }

    /// Why nothing is looked at while the member or the crew is paused. The settings still work.
    fn paused(&self) -> Option<El> {
        let name = &self.m.name;
        if self.x.level == Level::Quiet || !self.is_paused() {
            return None;
        }
        let words = if self.m.paused {
            format!("{name} is paused, and looks at nothing until {name} is working again.")
        } else {
            "Your crew is paused. Nobody looks around until you resume it.".to_owned()
        };
        let out = text(words).font(sans(if self.phone { 15.0 } else { 12.0 }, 400.0, 18.0)).color(self.t.colors.warning);
        Some(out.key("crew-initiative-paused").role("status").wrap())
    }

    /// Why nothing is looked at now, for another reason than a pause.
    fn holding(&self) -> Option<El> {
        let now = crate::ids::now_ms() as i64;
        let held = self.x.held(now).filter(|held| self.x.level != Level::Quiet && held.reason != HoldReason::Paused)?;
        let waiting = self.s.crew_ui.initiative.list.waiting(&self.m.id);
        let words = self.x.held_words(held, waiting, |at| local_time::soon(at, now));
        let why = detail(self.t, &words, self.phone).key("crew-initiative-holding").role("status");
        if held.reason != HoldReason::AgentNotSupported {
            return Some(why);
        }
        // Time does not end this one, another AI does.
        let brain = self.button("crew-initiative-brain".to_owned(), "Pick another AI", |s| s.select_about_tab(AboutTab::Brain));
        Some(row().w_full().gap(12.0).items_center().child(why.shrink().min_w(0.0)).child(brain))
    }

    fn looks(&self, layer: &mut Vec<El>) -> El {
        let name = &self.m.name;
        let looks = &self.x.looks;
        let mut rows: Vec<El> = looks.iter().map(|look| self.look(look)).collect();
        if !self.s.member_has_apps(&self.m.id) && looks.is_empty() {
            rows.push(self.line(&format!("Give {name} an app first")).key("crew-look-no-apps").child(self.to_abilities()));
        } else if looks.len() < MAX_LOOKS {
            rows.push(self.add());
        } else {
            rows.push(says(self.t, "crew-look-full", &format!("{MAX_LOOKS} is the most. Remove one to add another."), self.phone));
        }
        self.look_menu(layer);
        let count = if looks.is_empty() { String::new() } else { looks.len().to_string() };
        self.part(
            "crew-initiative-looks",
            &format!("What {name} looks at"),
            &count,
            &format!("When something new is there, {name} reads it and may leave you an idea on Today."),
            vec![card(self.t, "crew-initiative-looks-card", rows)],
        )
    }

    fn look(&self, look: &CrewLook) -> El {
        let c = &self.t.colors;
        let id = &look.id;
        let settings = &self.s.crew_ui.initiative.settings;
        let still = self.locked || settings.look_busy(id);
        let app = look.app().unwrap_or("An app").to_owned();
        let source = AppSource::parse(&look.source);
        let mut parts: Vec<String> = source.iter().map(|source| readable(&source.tool)).collect();
        for argument in source.iter().flat_map(|source| &source.arguments) {
            parts.push(format!("{}: {}", readable(&argument.name), plain(&argument.value)));
        }
        if source.is_none() {
            parts.extend(look.label.rsplit_once(" · ").map(|(_, tool)| readable(tool)));
        }
        let failing = look.enabled && look.failing;
        if failing {
            parts.push("couldn't be checked last time".to_owned());
        } else if let Some(at) = look.last_checked_at.filter(|_| look.enabled) {
            parts.push(format!("checked {}", local_time::ended(at, crate::ids::now_ms() as i64)));
        }
        let size = if self.phone { 15.0 } else { 12.0 };
        let words = col()
            .key("words")
            .grow(1.0)
            .min_w(0.0)
            .child(text(app.clone()).font(sans(size, 500.0, if self.phone { 20.0 } else { 16.0 })).color(c.foreground).single_line().truncate_fade_width(FADE))
            .child(
                text(parts.join(" · "))
                    .key(format!("crew-look-line-{id}"))
                    .font(sans(size, 400.0, if self.phone { 20.0 } else { 16.0 }))
                    .color(if failing { c.destructive } else { c.muted_foreground })
                    .wrap()
                    .max_lines(2),
            );
        let side = if self.phone { 44.0 } else { 24.0 };
        let menu_id = id.clone();
        let more = Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {app}"), ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .rest_ink(c.muted_foreground)
            .disabled(still)
            .build(self.t)
            .key(format!("crew-look-more-{id}"))
            .min_w(side)
            .min_h(side);
        let more = pressed(more, still, move |s| s.crew_ui.initiative.settings.menu = Some(menu_id.clone()));
        let on = look.enabled;
        let toggle = Switch::new(on)
            .size(if self.phone { SwitchSize::Default } else { SwitchSize::Sm })
            .label(format!("Look at {app}"))
            .disabled(still)
            .build(self.t)
            .key(format!("crew-look-switch-{id}"));
        let switch_id = id.clone();
        let toggle = pressed(toggle, still, move |s| s.switch_look(&switch_id, !on));
        let line = row().w_full().min_h(56.0).px(14.0).py(8.0).gap(12.0).items_center().child(words).child(more).child(toggle);
        col().key(format!("crew-look-{id}")).w_full().child(line).children(self.fault(&Spot::Look(id.clone())))
    }

    fn add(&self) -> El {
        let words = "Add something to look at";
        let out = shell("crew-look-add", self.phone)
            .child(icon(&i::PLUS, 16.0).color(self.t.colors.muted_foreground).a11y_hidden())
            .child(title(self.t, words, self.phone).grow(1.0).min_w(0.0));
        let id = self.m.id.clone();
        leads(self.t, out, words, self.locked, move |s| s.open_look_dialog(&id, None, false))
    }

    fn look_menu(&self, layer: &mut Vec<El>) {
        let Some(id) = self.s.crew_ui.initiative.settings.menu.as_ref() else { return };
        if !self.x.looks.iter().any(|look| look.id == *id) {
            return;
        }
        let (member, edit, remove) = (self.m.id.clone(), id.clone(), id.clone());
        Menu::new(LOOK_MENU)
            .name("Look")
            .open(true)
            .touch(self.phone)
            .on_close(|s: &mut State| s.crew_ui.initiative.settings.menu = None)
            .item(MenuItem::new("Edit").on_select(move |s: &mut State| s.open_look_dialog(&member, Some(&edit), false)))
            .item(MenuItem::new("Remove").destructive().on_select(move |s: &mut State| s.delete_look(&remove)))
            .overlay(self.t, layer, &format!("crew-look-more-{id}"));
    }

    fn when(&self, layer: &mut Vec<El>) -> El {
        let every = self.every(layer);
        let edit = self.s.crew_ui.initiative.settings.hours.as_ref().filter(|edit| edit.member == self.m.id);
        let id = self.m.id.clone();
        // The days and hours can be looked at from a device that can't change them.
        let hours = picker(
            self.t,
            "crew-initiative-hours",
            "Days and hours",
            &self.x.hours.words(),
            edit.is_some(),
            false,
            self.phone,
            move |s| s.toggle_hours(&id),
        );
        let mut first = if self.phone {
            // Beside a longer title the days and hours would be cut.
            let hours = self.line("On").child(hours);
            col().w_full().child(self.line("Looks every").child(every)).children(self.field_fault(Field::Every)).child(hours)
        } else {
            let both = self.line("Looks every").child(every).child(self.quiet_words("on")).child(hours);
            col().w_full().child(both).children(self.field_fault(Field::Every))
        };
        first = first.key("crew-initiative-when-row").children(edit.map(|edit| self.hours(edit)));
        let settings = &self.s.crew_ui.initiative.settings;
        let says = |spot| settings.error(&self.m.id, &spot);
        let times = self.fault(&Spot::Times).filter(|_| says(Spot::Times) != says(Spot::Field(Field::Hours)));
        first = first.children(times).children(self.field_fault(Field::Hours));
        self.part(
            "crew-initiative-when",
            &format!("When {} looks around", self.m.name),
            "",
            "Only when something changed. When nothing did, it uses none of your AI plan.",
            vec![card(self.t, "crew-initiative-when-card", vec![first])],
        )
    }

    /// A value of `offered`, or the one the member has now: something else may have set it.
    #[allow(clippy::too_many_arguments)]
    fn pick<T: Clone + PartialEq + 'static>(
        &self,
        overlay: &'static str,
        anchor: &'static str,
        name: &str,
        offered: Vec<(T, String)>,
        now: &T,
        setting: impl Fn(T) -> Setting + Clone + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let at = offered.iter().position(|(value, _)| value == now);
        let words: Vec<&str> = offered.iter().map(|(_, words)| words.as_str()).collect();
        let shown = at.map_or("", |at| words[at]);
        let id = self.m.id.clone();
        let values: Vec<T> = offered.iter().map(|(value, _)| value.clone()).collect();
        if !self.locked {
            choices(self.s, self.t, overlay, anchor, name, &words, at, layer, move |s, n| {
                s.set_initiative(&id, setting(values[n].clone()));
            });
        }
        let open = self.s.overlays.is_open(overlay);
        picker(self.t, anchor, name, shown, open, self.locked, self.phone, move |s| s.overlays.open(overlay))
    }

    fn every(&self, layer: &mut Vec<El>) -> El {
        let now = self.x.every_ms;
        let mut offered = LOOK_EVERY.to_vec();
        if !offered.contains(&now) {
            offered.push(now);
            offered.sort_unstable();
        }
        let words = |ms: i64| every_words(u64::try_from(ms).unwrap_or_default());
        let offered = offered.into_iter().map(|ms| (ms, words(ms))).collect();
        self.pick(EVERY, "crew-initiative-every-pick", "Every", offered, &now, Setting::Every, layer)
    }

    /// The days and the two times, under the row that names them.
    fn hours(&self, edit: &HoursEdit) -> El {
        let t = self.t;
        let hours = &self.x.hours;
        let days = DAYS.iter().map(|(day, name)| {
            let chip = pressed_toggle(t, *name, hours.has(day)).key(format!("crew-initiative-day-{day}"));
            if self.locked {
                return chip.disabled(true).opacity(0.6);
            }
            let (id, day) = (self.m.id.clone(), *day);
            chip.on_press(move |s: &mut State| s.toggle_look_day(&id, day))
        });
        let field = |key: &'static str, label: &'static str, value: &TextEdit, get: fn(&mut State) -> &mut TextEdit| {
            let field = panel_field_h(t, value, "08:00", self.phone, if self.phone { 44.0 } else { 28.0 }).label(label);
            let field = if self.locked {
                panel_field_disabled(t, field)
            } else {
                field.on_edit_menu(get).on_input_key(|s: &mut State, key: &rune::KeyEvent, _tx: &mut rune::Tx| {
                    let done = key.key == rune::Key::Enter;
                    if done {
                        s.save_hours();
                    }
                    done
                })
            };
            field.key(key).w(72.0)
        };
        let device = device_zone();
        let away = (!hours.timezone.is_empty() && hours.timezone != device).then_some(&hours.timezone);
        let times = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .child(field(FROM, "From", &edit.from, edit_from))
            .child(self.quiet_words("to"))
            .child(field(TO, "To", &edit.to, edit_to))
            .children(away.map(|zone| detail(t, &format!("in {zone}"), self.phone).key("crew-initiative-zone")));
        let mut out = col()
            .key("crew-initiative-hours-open")
            .w_full()
            .px(14.0)
            .pb(12.0)
            .gap(10.0)
            .child(row().key("crew-initiative-days").role("group").label("Days").w_full().gap(6.0).flex_wrap().children(days))
            .child(times);
        if away.is_some() && !device.is_empty() {
            let id = self.m.id.clone();
            let button = self.button("crew-initiative-zone-here".to_owned(), "Use this device's time zone", move |s| {
                s.move_look_hours(&id, device.clone());
            });
            out = out.child(button.self_start());
        }
        out
    }

    /// Where looking around stops. Folded into one row that says it, since few change it.
    fn limits(&self, layer: &mut Vec<El>) -> El {
        let settings = &self.s.crew_ui.initiative.settings;
        // A change that did not hold is said at its field, so that has to be in view.
        let wrong = [Field::StopAt, Field::LooksPerDay, Field::Model]
            .into_iter()
            .any(|field| settings.error(&self.m.id, &Spot::Field(field)).is_some());
        let open = settings.limits || wrong;
        let mut rows = vec![self.limits_fold(open)];
        if open {
            rows.extend(self.limit_rows(layer));
        }
        self.part(
            "crew-initiative-limits",
            "Limits",
            "",
            "Looking around stops here, so the rest of the crew keeps going.",
            vec![card(self.t, "crew-initiative-limits-card", rows)],
        )
    }

    fn limits_fold(&self, open: bool) -> El {
        let c = &self.t.colors;
        let looks = match self.x.max_looks_per_day {
            1 => "1 look a day".to_owned(),
            n => format!("{n} looks a day"),
        };
        let words = if self.x.plan_unknown {
            format!("At most {looks}")
        } else {
            format!("At most {looks}, and none once your AI plan is past {}%", self.x.stop_at_percent)
        };
        let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
        shell("crew-initiative-limits-fold", self.phone)
            // As `line` has it, whose rows it stands over.
            .px(14.0)
            .role("button")
            .label(format!("Limits: {words}"))
            .expanded(open)
            .focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .press(c.row_hover)
            .child(detail(self.t, &words, self.phone).grow(1.0).min_w(0.0))
            .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
            .on_press(move |s: &mut State| s.crew_ui.initiative.settings.limits = !open)
    }

    fn limit_rows(&self, layer: &mut Vec<El>) -> Vec<El> {
        let now = self.x.stop_at_percent;
        let mut offered = PERCENTS.to_vec();
        if !offered.contains(&now) {
            offered.push(now);
            offered.sort_unstable();
        }
        let offered = offered.into_iter().map(|percent| (percent, format!("{percent}%"))).collect();
        let title = "Stop looking around when a plan is above";
        let stop = self.pick(STOP, "crew-initiative-stop-pick", title, offered, &now, Setting::StopAt, layer);
        let unknown = self.x.plan_unknown.then(|| {
            let words = "Troupe can't see how much of this plan is used, so only the daily limit counts.";
            under(detail(self.t, words, self.phone).key("crew-initiative-plan-unknown"))
        });
        let plan = col().w_full().child(self.line(title).child(stop)).children(unknown).children(self.field_fault(Field::StopAt));
        let looks = self.line("At most").child(self.looks_a_day()).child(self.quiet_words("looks a day"));
        let looks = col().w_full().child(looks).children(self.field_fault(Field::LooksPerDay));
        let model = col().w_full().child(self.line(LOOKS_WITH).children(self.looks_with())).children(self.field_fault(Field::Model));
        vec![plan, looks, model]
    }

    /// The model of the looks, picked as the one of the talk is: from the same AI.
    fn looks_with(&self) -> Option<El> {
        let of = PickFor::Looks(self.m.id.clone());
        let spec = self.s.teammate_spec(&of, self.phone)?;
        let words = pick_line(&spec);
        let line = picker_box(self.t, "crew-initiative-model-pick", LOOKS_WITH, &words, spec.open, spec.disabled, self.phone);
        Some(opens(self.t, &of, &spec, line, format!("{LOOKS_WITH}: {words}"), self.phone))
    }

    fn looks_a_day(&self) -> El {
        let now = self.x.max_looks_per_day;
        let parts = Stepper {
            key: "crew-initiative-per-day",
            label: "Looks a day",
            value: now.to_string(),
            decrement: "One look a day less",
            increment: "One look a day more",
            at_min: self.locked || now <= MIN_LOOKS_PER_DAY,
            at_max: self.locked || now >= MAX_LOOKS_PER_DAY,
            at_reset: false,
            reset: None,
        };
        let id = self.m.id.clone();
        stepper(self.t, parts, move |key, step| {
            let id = id.clone();
            let next = if key.ends_with("-inc") { now + 1 } else { now.saturating_sub(1) };
            step.on_press(move |s: &mut State| s.set_initiative(&id, Setting::LooksPerDay(next)))
        })
    }

    fn muted(&self) -> Option<El> {
        let topics = &self.x.muted_topics;
        if topics.is_empty() {
            return None;
        }
        let settings = &self.s.crew_ui.initiative.settings;
        let rows = topics.iter().enumerate().map(|(n, topic)| {
            let (id, kind) = (self.m.id.clone(), topic.clone());
            let busy = settings.topic_busy(&self.m.id, topic);
            let allow = self.button(format!("crew-initiative-allow-{n}"), "Allow again", move |s| s.allow_topic(&id, &kind));
            let allow = if busy { allow.disabled(true).opacity(0.6) } else { allow };
            let line = self.line(topic).child(allow);
            col().key(format!("crew-initiative-muted-{n}")).w_full().child(line).children(self.fault(&Spot::Topic(topic.clone())))
        });
        Some(self.part(
            "crew-initiative-muted",
            &format!("Kinds {} won't suggest", self.m.name),
            "",
            "",
            vec![card(self.t, "crew-initiative-muted-card", rows.collect())],
        ))
    }

    fn last_looks(&self) -> Option<El> {
        let looks = &self.x.last_looks;
        if looks.is_empty() {
            return None;
        }
        let rows = looks.iter().map(|run| self.last_look(run));
        let list = card(self.t, "crew-initiative-last-list", rows.collect());
        Some(self.part("crew-initiative-last", "Last looks", "", "", vec![list]))
    }

    fn last_look(&self, run: &LookRun) -> El {
        let c = &self.t.colors;
        let (glyph, ink) = match run.outcome {
            LookOutcome::Ideas | LookOutcome::NoIdeas => (&i::CIRCLE_CHECK, c.success),
            LookOutcome::Failed => (&i::XCIRCLE, c.destructive),
            LookOutcome::Skipped | LookOutcome::Unknown => (&i::CIRCLE_MINUS, c.muted_foreground),
        };
        let app = self.x.looks.iter().find(|look| look.id == run.look_id).and_then(CrewLook::app);
        let said = run.words(&self.m.name);
        let words = app.map_or_else(|| said.clone(), |app| format!("{app} · {said}"));
        row()
            .key(format!("crew-initiative-last-{}", run.run_id))
            .w_full()
            .min_h(if self.phone { 52.0 } else { 44.0 })
            .px(14.0)
            .py(4.0)
            .gap(10.0)
            .items_center()
            .child(icon(glyph, 14.0).color(ink).a11y_hidden())
            .child(
                text(words)
                    .font(sans(if self.phone { 15.0 } else { 12.0 }, 400.0, if self.phone { 20.0 } else { 16.0 }))
                    .color(c.secondary_foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(time(self.t, local_time::ended(run.at, crate::ids::now_ms() as i64), self.phone))
    }
}
