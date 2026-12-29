//! The sheet of one skill, at the side of a desktop window and at the bottom of a phone: its words in
//! fields, where it comes from, what a teammate suggests, and its earlier versions. A device that may
//! only look reads the same words without a field. `skill_form` has what is typed, and `skill_calls`
//! what is done with it.

use model::crew::{CrewMemberView, MemoryNote};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewNoteFrom, CrewSkill, CrewSkillLine, CrewSkillLineBy, CrewSkillText};
use ui::ThinBar as _;
use ui::overlay::{FieldMenu, Menu, MenuItem, MobileSheet, Placement, Sheet};
use ui::{Button, ButtonSize, ButtonVariant, Input, Textarea};

use super::apps_view::{button, quiet, words};
use super::form_rows::{error, note, pressed, ringed};
use super::keep_draft::question;
use super::local_time;
use super::rule_sheet::{self, WIDTH};
use super::skill_calls::{FORM, MENU, SkillWork, leave};
use super::skill_form::{Doing, Field, Of, Part, Read, SkillSheet, Was};
use super::skill_words;
use super::talk::Look;
use crate::State;

#[path = "skill_sheet_offer.rs"]
mod offer;

/// What keeps the buttons in sight. A notice stays over it (`toast_corner`).
pub(super) const FOOT: &str = "crew-skill-foot";
/// How much of a changed file shows before it scrolls.
const FILE: f32 = 220.0;

/// What a sheet draws with.
struct Page<'a> {
    s: &'a State,
    t: &'static Tokens,
    m: &'a CrewMemberView,
    sheet: &'a SkillSheet,
    touch: bool,
    /// This device may only look.
    locked: bool,
}

/// Draws the sheet on screen. `phone` is the window on a phone.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    if let Some(giving) = super::skill_give::frame(s, t, phone.is_some()) {
        giving.draw(s, t, phone, layer);
        return;
    }
    let Some(sheet) = s.shown_skill_sheet() else { return };
    let Some(m) = s.crew.members.iter().find(|m| m.id == sheet.member) else { return };
    let touch = phone.is_some();
    let page = Page { s, t, m, sheet, touch, locked: s.skills_locked() };
    // One that has to be read first is as tall before its words are there as with them. Where somebody
    // writes in it already it stays as it is.
    let steady = matches!(sheet.of, Of::Skill(_)) && sheet.was.is_none();
    Frame { title: page.title(), body: page.body(), foot: page.foot(), steady }.draw(s, t, phone, layer);
    page.menu(layer);
    question(s, t, &FORM, touch, layer);
}

/// The field of the sheet with this number. A key press can land after the sheet closed.
fn edit_of(s: &mut State, id: u64, field: Field) -> &mut TextEdit {
    let SkillWork { sheets, scratch, .. } = &mut s.crew_ui.skill_work;
    let sheet = sheets.iter_mut().find(|sheet| sheet.id == id);
    match sheet.and_then(|sheet| sheet.edit(field)) {
        Some(edit) => edit,
        None => scratch,
    }
}

fn save(s: &mut State, tx: &mut Tx) {
    if let Some(field) = s.save_skill_sheet() {
        tx.focus(field, false);
    }
}

/// The sheet itself, around a skill or around who it is given to.
pub(super) struct Frame {
    pub title: String,
    pub body: Vec<El>,
    pub foot: Option<El>,
    /// On a phone it is always as tall.
    pub steady: bool,
}

impl Frame {
    fn draw(self, s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
        match phone {
            Some(window) => self.at_the_bottom(t, window, layer),
            None => self.at_the_side(s, t, layer),
        }
    }

    fn at_the_side(self, s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
        let shell = &s.layout.record;
        let rail = if shell.rail_expanded { shell.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
        let mut out = Sheet::new("crew-skill-sheet", self.title).pane(WIDTH).page(rail, ui::shell::TOP_ROW);
        for part in self.body {
            out = out.child(part);
        }
        if let Some(foot) = self.foot {
            out = out.footer(foot);
        }
        out.open(true).on_close(leave).build(t, layer);
    }

    /// As "New routine" is on a phone.
    fn at_the_bottom(self, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
        let steady = self.steady;
        let fills = |part: El| if steady { part.grow(1.0) } else { part };
        let form = fills(col().key("crew-skill-form"))
            .w_full()
            .shrink()
            .min_h(0.0)
            .gap(24.0)
            .px(28.0)
            .pt(4.0)
            .pb(16.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .children(self.body)
            .thin_bar(t);
        // Under the form, not in it: a long one scrolls and these stay in reach.
        let foot = self.foot.map(|foot| {
            let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
            [rule, foot.px(28.0).pt(12.0)]
        });
        let sheet = MobileSheet::new("crew-skill-sheet", self.title).open(true).fill().close_button();
        let sheet = if steady { sheet.height(window.1 * 0.85) } else { sheet };
        sheet
            .child(fills(col()).w_full().shrink().min_h(0.0).child(form).children(foot.into_iter().flatten()))
            .on_close(leave)
            .build(t, window, layer);
    }
}

/// A part of the sheet. A side sheet has a line under each, and a phone more room between them.
pub(super) fn part(t: &Tokens, touch: bool, key: &str) -> El {
    if touch { col().key(key.to_owned()).w_full().gap(8.0) } else { rule_sheet::part(t, key) }
}

impl Page<'_> {
    fn part(&self, key: &str) -> El {
        part(self.t, self.touch, key)
    }

    /// A small button with a picture, as big as a finger on a phone.
    fn icon_button(&self, glyph: &'static rune::Icon, label: String, key: String, press: impl Fn(&mut State) + 'static) -> El {
        let busy = self.sheet.busy();
        let out = Button::icon_only(glyph, label, if self.touch { ButtonSize::IconLg } else { ButtonSize::IconXs })
            .variant(ButtonVariant::Ghost)
            .rest_ink(self.t.colors.muted_foreground)
            .disabled(busy)
            .build(self.t)
            .key(key);
        pressed(if self.touch { out } else { out.min_w(28.0).min_h(28.0) }, busy, press)
    }

    /// The buttons of the foot that stand beside each other. On a phone they fill it.
    fn filled(&self, buttons: Vec<El>) -> Vec<El> {
        if self.touch { buttons.into_iter().map(|button| button.grow(1.0)).collect() } else { buttons }
    }

    fn title(&self) -> String {
        let name = &self.m.name;
        match &self.sheet.of {
            _ if self.sheet.versions => "Earlier versions".to_owned(),
            Of::New => format!("Teach {name} a skill"),
            Of::Skill(_) => format!("{name}'s skill"),
            Of::Offer(id) => {
                let changes = self.s.crew_ui.skills.list.offer(&self.m.id, id).is_some_and(|offer| offer.skill_id.is_some());
                if changes { format!("{name} wants to change a skill") } else { format!("{name} suggests a skill") }
            }
        }
    }

    fn quiet(&self, line: impl Into<String>) -> El {
        quiet(self.t, self.touch, line).wrap_anywhere()
    }

    fn button(&self, key: &str, label: &str, variant: ButtonVariant, press: impl Fn(&mut State) + 'static) -> El {
        let busy = self.sheet.busy();
        pressed(button(self.t, key, label, variant, busy, self.touch), busy, press)
    }

    fn body(&self) -> Vec<El> {
        let sheet = self.sheet;
        if sheet.unread() && sheet.was.is_none() {
            return vec![self.unread()];
        }
        if sheet.versions {
            return self.versions();
        }
        let mut out: Vec<El> = self.off().into_iter().collect();
        if let Of::Offer(id) = &sheet.of
            && let Some(offer) = self.s.crew_ui.skills.list.offer(&self.m.id, id)
        {
            out.push(self.offered(offer));
        }
        out.extend(self.file());
        out.extend(self.only_in());
        if self.locked {
            // It can have become one that may only look while something was being written.
            let there = sheet.of != Of::New || sheet.filled();
            let typed = sheet.filled().then(|| self.quiet("This device can only look, so what you wrote can't be saved here.").role("status"));
            out.extend(there.then(|| self.part("crew-skill-words").gap(12.0).children(typed).child(self.reading(&sheet.typed_words()))));
        } else {
            out.push(self.fields());
        }
        out.extend(self.about());
        out
    }

    /// The skill that the sheet is about, or that a suggestion would change, as the list has it.
    fn skill(&self) -> Option<&CrewSkill> {
        let list = &self.s.crew_ui.skills.list;
        let id = match &self.sheet.of {
            Of::New => return None,
            Of::Skill(id) => id,
            Of::Offer(id) => list.offer(&self.m.id, id)?.skill_id.as_ref()?,
        };
        list.skill(&self.m.id, id)
    }

    /// The switch is only in About, and the sheet opens over a talk too. Where the skill is kept to a
    /// group that is gone, that says it already.
    fn off(&self) -> Option<El> {
        let skill = self.skill().filter(|skill| !skill.on)?;
        if skill.only_in.as_deref().is_some_and(|group| self.s.group_named(group).is_none()) {
            return None;
        }
        let work = &self.s.crew_ui.skill_work;
        let of = (self.m.id.clone(), Some(skill.id.clone()));
        let words = if work.switching(&of) {
            "Switching it on\u{2026}".to_owned()
        } else {
            format!("Switched off, so {} doesn't use it.", self.m.name)
        };
        let fault = work.fault(&of).map(|why| error(self.t, why, self.touch).key("crew-skill-off-fault"));
        Some(self.part("crew-skill-off").child(self.quiet(words).role("status")).children(fault))
    }

    /// The skill is on its way, or did not come.
    fn unread(&self) -> El {
        let out = self.part("crew-skill-unread");
        if self.sheet.read != Read::Failed {
            return out.child(self.quiet("Loading the skill\u{2026}").role("status"));
        }
        out.items_start()
            .child(text("Could not load the skill").font(words(self.touch, 500.0)).color(self.t.colors.foreground))
            .child(self.quiet("Your computer did not answer."))
            .child(self.button("crew-skill-retry", "Try again", ButtonVariant::Secondary, State::retry_skill_read))
    }

    /// The file was changed on the computer: what it says now, and which words count.
    fn file(&self) -> Option<El> {
        let detail = self.sheet.detail.as_ref().filter(|detail| detail.skill.file_changed)?;
        let c = &self.t.colors;
        let name = &self.m.name;
        let title = text("Its file was changed on your computer").font(words(self.touch, 500.0)).color(c.foreground).wrap();
        let mut out = self.part("crew-skill-file").items_start().child(title);
        // One that is off is followed nowhere.
        let follows = self.skill().is_none_or(|skill| skill.on);
        let below = if follows { format!("{name} still follows the words below.") } else { "The skill still has the words below.".to_owned() };
        out = match &detail.file_text {
            Some(now) => out
                .child(self.quiet(format!("{below} The file says this now:")))
                .child(
                    col()
                        .key("crew-skill-file-text")
                        .w_full()
                        .max_h(FILE)
                        .px(12.0)
                        .py(12.0)
                        .radius(8.0)
                        .border(1.0, c.border)
                        .scroll(rune::ScrollSpec { stick_bottom: false })
                        .child(text(now.trim().to_owned()).font(words_of(self.touch)).color(c.foreground).wrap_anywhere())
                        .thin_bar(self.t),
                ),
            None => out.child(self.quiet(format!("{below} The file can't be read."))),
        };
        if self.locked {
            return Some(out);
        }
        let take = detail.file_text.is_some().then(|| {
            self.button("crew-skill-file-take", "Use the file", ButtonVariant::Secondary, |s| s.answer_skill_file(true))
        });
        let keep = self.button("crew-skill-file-keep", "Keep the words below", ButtonVariant::Secondary, |s| s.answer_skill_file(false));
        Some(out.child(row().w_full().gap(8.0).flex_wrap().children(take).child(keep)))
    }

    /// The skill counts only where it was learned.
    fn only_in(&self) -> Option<El> {
        let Of::Skill(id) = &self.sheet.of else { return None };
        let skill = self.s.crew_ui.skills.list.skill(&self.m.id, id)?;
        let group = skill.only_in.as_deref()?;
        let name = &self.m.name;
        let words = match self.s.group_named(group) {
            // Over this stands that nobody uses it now.
            Some(group) if !skill.on => format!("Only for {}.", group.name),
            Some(group) => format!("{name} uses this only for {}.", group.name),
            None => format!("Learned in a group that is gone, so {name} uses it nowhere."),
        };
        let everywhere = (!self.locked)
            .then(|| self.button("crew-skill-everywhere", "Use everywhere", ButtonVariant::Secondary, State::use_skill_everywhere));
        Some(self.part("crew-skill-only-in").items_start().child(self.quiet(words)).children(everywhere))
    }

    fn fields(&self) -> El {
        let name = &self.m.name;
        let sheet = self.sheet;
        let mine = [Part::Steps, Part::LookOut].iter().any(|part| sheet.part(*part).iter().any(|line| sheet.mine(line)));
        let help = mine.then(|| format!("{name} never changes a line marked You without asking."));
        self.part("crew-skill-fields")
            .gap(16.0)
            .child(self.labelled("Name", Field::Name, "Monthly invoices"))
            .child(self.labelled(&format!("When does {name} use it?"), Field::When, "The month ends and the invoices go out"))
            .child(self.list(&format!("How does {name} do it?"), Part::Steps, ["Take the list from the sheet Orders", "Next step"]))
            .child(self.list("What to look out for", Part::LookOut, ["Send nothing on a Sunday", "Something else"]))
            .children(help.map(|help| self.quiet(help).key("crew-skill-mine")))
    }

    fn label(&self, label: &str) -> El {
        text(label.to_owned()).font(words(self.touch, 500.0)).color(self.t.colors.secondary_foreground).wrap()
    }

    /// The warning of [`Page::stranger`] under what is typed in `field`.
    fn warns(&self, field: Field) -> Option<El> {
        self.stranger(field, &self.sheet.shown(field)?.text)
    }

    fn labelled(&self, label: &str, field: Field, hint: &str) -> El {
        let wrong = self.sheet.too_long(field).map(|why| error(self.t, &why, self.touch));
        let under = wrong.into_iter().chain(self.warns(field));
        col().w_full().gap(6.0).child(self.label(label)).child(self.field(field, label, hint)).children(under)
    }

    fn field(&self, field: Field, label: &str, hint: &str) -> El {
        let (t, sheet, touch, id) = (self.t, self.sheet, self.touch, self.sheet.id);
        let busy = sheet.busy();
        let several = |edit: &TextEdit| {
            let out = Textarea::new(edit).rows(1).label(label).placeholder(hint).coarse(touch).disabled(busy).build(t);
            out.min_h(if touch { 44.0 } else { 40.0 })
        };
        let out = match field {
            Field::Name => {
                let out = Input::new(&sheet.name).label(label).placeholder(hint).coarse(touch).disabled(busy).build(t);
                if sheet.of == Of::New && sheet.was.is_none() { out.autofocus() } else { out }
            }
            Field::When => several(&sheet.when),
            Field::Line(part, n) => match sheet.part(part).get(n) {
                Some(edit) => several(edit),
                None => return el(),
            },
        };
        let out = out
            .key(field.key())
            .on_edit_menu(move |s: &mut State| edit_of(s, id, field))
            .on_input_change(move |s: &mut State, tx: &mut Tx| {
                let other = s.crew_ui.skill_work.sheet(id).and_then(|sheet| sheet.typed(field));
                if let Some(other) = other {
                    tx.focus_when_shown(other.key(), false);
                }
            })
            .on_input_key(move |s: &mut State, key, tx: &mut Tx| {
                if key.key != rune::Key::Enter {
                    return false;
                }
                if key.mods.ctrl || key.mods.cmd {
                    save(s, tx);
                } else if let Some(next) = s.crew_ui.skill_work.sheet(id).and_then(|sheet| sheet.next(field)) {
                    tx.focus_when_shown(next.key(), false);
                }
                true
            });
        ringed(t, out)
    }

    /// One row for each line, and an empty one for the next. `hints` are for the first and the others.
    fn list(&self, label: &str, part: Part, hints: [&str; 2]) -> El {
        let rows = self.sheet.part(part).iter().enumerate().map(|(n, edit)| {
            let field = Field::Line(part, n);
            let line = self.line(label, part, n, edit, hints[n.min(1)]);
            let wrong = self.sheet.too_long(field).map(|why| error(self.t, &why, self.touch));
            let under = wrong.into_iter().chain(self.warns(field));
            col()
                .key(format!("crew-skill-row-{}", field.key()))
                .role("listitem")
                .w_full()
                .gap(4.0)
                .child(line)
                .children(under.map(|words| row().w_full().pl(lead_width(self.touch)).child(words.w_full())))
        });
        let rows: Vec<El> = rows.collect();
        let many = self.sheet.too_many(part).map(|why| error(self.t, &why, self.touch));
        col()
            .w_full()
            .gap(6.0)
            .child(self.label(label))
            .child(col().w_full().role("list").label(label.to_owned()).gap(6.0).children(rows))
            .children(many)
    }

    /// The number and the owner of a line, its field, and what takes it out.
    fn line(&self, label: &str, part: Part, n: usize, edit: &TextEdit, hint: &str) -> El {
        let (t, touch, id) = (self.t, self.touch, self.sheet.id);
        let there = !edit.text.trim().is_empty();
        let side = if touch { 44.0 } else { 28.0 };
        let lead = lead(t, touch, (part == Part::Steps).then_some(n), self.sheet.mine(edit)).pt(if touch { 12.0 } else { 11.0 });
        let called = format!("Take out \u{201c}{}\u{201d}", edit.text.trim());
        let out = self.icon_button(&i::X, called, format!("{}-out", Field::Line(part, n).key()), move |s| {
            if let Some(sheet) = s.crew_ui.skill_work.sheet(id) {
                sheet.remove(part, n);
            }
        });
        // An empty row keeps the place, so that the fields are as wide as each other.
        let end = row().shrink_by(0.0).w(side).pt(if touch { 0.0 } else { 6.0 }).children(there.then_some(out));
        let field = self.field(Field::Line(part, n), &format!("{label} {}", n + 1), hint);
        row().w_full().items_start().child(lead).child(col().grow(1.0).min_w(0.0).child(field)).child(end)
    }

    /// Where the skill comes from, how often it was used, and the words that led to it.
    fn about(&self) -> Option<El> {
        let detail = self.sheet.detail.as_ref()?;
        let now = crate::ids::now_ms() as i64;
        let skill = &detail.skill;
        let from = match &skill.given_by {
            Some(giver) => {
                let when = local_time::since(skill.from.at as i64, now);
                Some(self.quiet(format!("From {}, {when}", self.s.skill_giver(giver))))
            }
            None => self.origin(&skill.id, &skill.from),
        };
        let out = self.part("crew-skill-about").children(from).child(self.quiet(skill_words::first_big(&skill_words::used(skill, now))).key("crew-skill-used"));
        Some(out.children(self.because(detail.because.as_deref())))
    }

    /// "From your chat, Tuesday", which leads to that answer while there is one.
    fn origin(&self, id: &str, from: &CrewNoteFrom) -> Option<El> {
        let look = Look { t: self.t, phone: self.touch };
        // Notes and skills are learned in the same places.
        let note = MemoryNote { id: format!("skill-{id}"), from: Some(from.clone()), ..MemoryNote::default() };
        let words = super::remembered::origin_words(self.s, self.m, &note, crate::ids::now_ms() as i64)?;
        Some(super::remembered::origin(self.s, look, &note, words, None))
    }

    fn because(&self, wrote: Option<&str>) -> Option<El> {
        Some(self.quiet(format!("Because you wrote: \u{201c}{}\u{201d}", wrote?)).key("crew-skill-because"))
    }

    /// The words of a skill, to be read and not changed.
    fn reading(&self, words: &CrewSkillText) -> El {
        let c = &self.t.colors;
        let line = |part: Part| {
            move |(n, line): (usize, &CrewSkillLine)| {
                let said = text(line.text.clone()).font(words_of(self.touch)).color(c.foreground).wrap_anywhere();
                row()
                    .w_full()
                    .role("listitem")
                    .items_start()
                    .child(lead(self.t, self.touch, (part == Part::Steps).then_some(n), line.by == CrewSkillLineBy::User))
                    .child(col().grow(1.0).min_w(0.0).child(said).children(self.stranger(Field::Line(part, n), &line.text)))
            }
        };
        let list = |label: &str, rows: Vec<El>| {
            (!rows.is_empty()).then(|| col().w_full().gap(6.0).child(self.label(label)).child(col().w_full().role("list").gap(6.0).children(rows)))
        };
        let steps = list(&format!("How {} does it", self.m.name), words.steps.iter().enumerate().map(line(Part::Steps)).collect());
        let look_out = list("What to look out for", words.look_out.iter().enumerate().map(line(Part::LookOut)).collect());
        let there = |words: &str| !words.is_empty();
        let name = there(&words.name)
            .then(|| text(words.name.clone()).font(super::apps_view::words(self.touch, 500.0)).color(c.foreground).wrap_anywhere());
        let when = there(&words.when).then(|| self.quiet(super::about::when_line(&words.when)));
        let head = col().w_full().gap(2.0).children(name).children(self.stranger(Field::Name, &words.name));
        let head = head.children(when).children(self.stranger(Field::When, &words.when));
        col().w_full().gap(12.0).child(head).children(steps).children(look_out)
    }

    fn versions(&self) -> Vec<El> {
        let earlier = self.sheet.detail.iter().flat_map(|detail| &detail.earlier);
        let now = crate::ids::now_ms() as i64;
        let version = |(n, version): (usize, &troupe_protocol::ws::CrewSkillVersion)| {
            let when = text(format!("Before {}", local_time::since(version.until as i64, now)));
            let when = when.font(words(self.touch, 500.0)).color(self.t.colors.foreground).role("heading");
            let mut out = self.part(&format!("crew-skill-version-{n}")).gap(12.0).items_start().child(when).child(self.reading(&version.text));
            if !self.locked {
                let until = version.until;
                out = out.child(self.button(&format!("crew-skill-use-{n}"), "Use this one", ButtonVariant::Secondary, move |s| s.use_skill_version(until)));
            }
            out
        };
        earlier.enumerate().map(version).collect()
    }

    /// What is wrong, what is asked, and the buttons. None where there is nothing to press.
    fn foot(&self) -> Option<El> {
        let sheet = self.sheet;
        if self.locked || sheet.unread() && sheet.was.is_none() {
            return None;
        }
        let foot = || col().key(FOOT).w_full().gap(8.0);
        if sheet.versions {
            let back = self.button("crew-skill-versions-back", "Back to the skill", ButtonVariant::Ghost, leave);
            return Some(if self.touch { foot().child(back.w_full()) } else { foot().items_start().child(back) });
        }
        let was = sheet.was.map(|was| note(self.t, &self.went(was), self.touch).key("crew-skill-went"));
        let wrong = |key: &str, words: &str, way_on: Option<El>| {
            let why = error(self.t, words, self.touch).key(key.to_owned()).grow(1.0).shrink().min_w(0.0);
            row().w_full().gap(8.0).items_center().child(why).children(way_on)
        };
        // What is typed stays in sight and in reach while the skill under it is read.
        let failed = (sheet.unread() && sheet.read == Read::Failed).then(|| {
            let again = self.button("crew-skill-retry", "Try again", ButtonVariant::Secondary, State::retry_skill_read);
            wrong("crew-skill-unread-fault", "Could not load the skill. Your computer did not answer.", Some(again))
        });
        let fault = sheet.fault.as_ref().map(|fault| {
            let open = fault.open.clone().map(|id| {
                // Over the same page as this one, or it is not on screen.
                let (member, over) = (sheet.member.clone(), sheet.over.clone());
                self.button("crew-skill-open-other", "Open it", ButtonVariant::Secondary, move |s| s.open_skill_over(over.clone(), &member, &id))
            });
            wrong("crew-skill-fault", &fault.words, open)
        });
        let out = foot().children(was).children(failed).children(fault);
        Some(out.children(if sheet.newer.is_some() { Vec::from(self.newer()) } else { self.buttons() }))
    }

    /// What Save does now that the suggestion or the skill went. The host has no way to keep written
    /// words to one group, so it says when they leave theirs.
    fn went(&self, was: Was) -> String {
        let (gone, save) = match (was, &self.sheet.of) {
            (Was::Skill, _) => ("This skill was deleted meanwhile.", "Save adds it again"),
            (Was::Offer, Of::Skill(_)) => ("This suggestion isn't open any more.", "Save changes the skill to these words"),
            (Was::Offer, _) => ("This suggestion isn't open any more.", "Save adds a skill with these words"),
        };
        // A skill that is only for one group stays there.
        let stays = self.skill().is_some_and(|skill| skill.only_in.is_some());
        match self.sheet.kept_to.as_ref().filter(|_| !stays) {
            Some(group) => format!("{gone} The words come from {group}. {save}, for every chat."),
            None => format!("{gone} {save}."),
        }
    }

    /// The skill has other words since the sheet was opened.
    fn newer(&self) -> [El; 2] {
        let lines = |text: &CrewSkillText| -> Vec<CrewSkillLine> { text.steps.iter().chain(&text.look_out).cloned().collect() };
        let old = self.sheet.detail.as_ref().map(|detail| lines(&detail.text)).unwrap_or_default();
        let new = self.sheet.newer.as_ref().map(|detail| lines(&detail.text)).unwrap_or_default();
        let by_them = new.iter().any(|line| line.by == CrewSkillLineBy::Member && old.iter().all(|old| old.text != line.text));
        let words = if by_them { format!("{} changed this skill meanwhile.", self.m.name) } else { "This skill was changed meanwhile.".to_owned() };
        let theirs = self.button("crew-skill-newer", "Show the new one", ButtonVariant::Secondary, |s| s.settle_newer_skill(false));
        // On the narrowest phone half of the foot is too little for these words.
        let theirs = if self.touch { theirs.min_w(158.0) } else { theirs };
        let mine = self.button("crew-skill-mine-stays", "Keep mine", ButtonVariant::Secondary, |s| s.settle_newer_skill(true));
        [note(self.t, &words, self.touch).key("crew-skill-changed").role("alert"), row().w_full().gap(8.0).flex_wrap().children(self.filled(vec![theirs, mine]))]
    }

    /// On a phone the main button fills the row, and "No thanks" has one of its own.
    fn buttons(&self) -> Vec<El> {
        let sheet = self.sheet;
        let line = row().w_full().gap(8.0).items_center();
        let save_label = if sheet.doing == Some(Doing::Save) { "Saving\u{2026}" } else { "Save" };
        let primary = |key: &str, label: &str| {
            let busy = sheet.busy() || sheet.unread() || self.full();
            let out = button(self.t, key, label, ButtonVariant::Default, busy, self.touch);
            let out = if self.touch { out.grow(1.0) } else { out };
            if busy { out } else { out.on_press(|s: &mut State, tx: &mut Tx| save(s, tx)) }
        };
        match &sheet.of {
            Of::Offer(id) => self.answers(id, |label| primary("crew-skill-keep", label)),
            Of::New => vec![line.child(primary("crew-skill-save", save_label))],
            Of::Skill(_) if sheet.unread() => vec![line.child(primary("crew-skill-save", save_label))],
            Of::Skill(_) => {
                let more = self.icon_button(&i::MORE_HORIZONTAL, "More for this skill".to_owned(), "crew-skill-more".to_owned(), |s| s.overlays.open(MENU));
                let save = primary("crew-skill-save", save_label);
                vec![if self.touch { line.child(more).child(save) } else { line.child(save).child(el().grow(1.0)).child(more) }]
            }
        }
    }

    fn menu(&self, layer: &mut Vec<El>) {
        let Some(detail) = &self.sheet.detail else { return };
        if self.locked || self.sheet.versions || !self.s.overlays.is_open(MENU) {
            return;
        }
        let id = self.sheet.id;
        let mut menu = Menu::new(MENU)
            .name("Skill")
            .touch(self.touch)
            .open(true)
            .placement(if self.touch { Placement::TopStart } else { Placement::TopEnd })
            .on_close(|s: &mut State| s.close(MENU));
        if !detail.earlier.is_empty() {
            let mut item = MenuItem::new("Earlier versions");
            if self.sheet.filled() {
                item = item.disabled(true).description("Save your changes first");
            }
            menu = menu.item(item.on_select(move |s: &mut State| {
                s.close(MENU);
                if let Some(sheet) = s.crew_ui.skill_work.sheet(id) {
                    sheet.versions = true;
                }
            }));
        }
        let mut delete = MenuItem::new("Delete").destructive();
        if self.sheet.filled() {
            delete = delete.disabled(true).description("Save your changes first");
        }
        let delete = delete.on_select(|s: &mut State| {
            s.close(MENU);
            s.delete_skill();
        });
        menu.item(super::skill_give::item(self.s, self.sheet)).item(delete).overlay(self.t, layer, "crew-skill-more");
    }
}

/// The place left of a line, for its number and "You", with room before the field.
fn lead_width(touch: bool) -> f32 {
    if touch { 36.0 } else { 32.0 }
}

fn words_of(touch: bool) -> rune::TextStyle {
    words(touch, 400.0)
}

/// What stands left of a line: its number, and "You" where the words are the person's.
fn lead(t: &'static Tokens, touch: bool, number: Option<usize>, mine: bool) -> El {
    let number = number.map(|n| quiet(t, touch, (n + 1).to_string()).a11y_hidden());
    let mine = mine.then(|| quiet(t, touch, "You").key("you"));
    let width = lead_width(touch);
    col().shrink_by(0.0).w(width).min_w(width).items_start().children(number).children(mine)
}
