//! The dialog that adds something for a member to look at, or changes it: the app source picker of
//! the routines, and what is said once about it. A centred dialog on a desktop window and a
//! bottom sheet on a phone.

use model::crew::CrewMemberView;
use model::crew_app_source::{AppSource, plain, readable};
use model::crew_initiative::{CrewLook, Level};
use model::crew_initiative_settings::Setting;
use rune::{El, ScrollSpec, col, el, row, text};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsError;
use ui::ThinBar as _;
use ui::overlay::{Dialog, MobileSheet};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::app_source::{Host, Part, Picker, issues};
use super::app_source_view;
use super::form_rows::{FADE, error, more, note};
use super::initiative_settings::{CHANGED, MemberCall, Request, Spot, words};
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

/// What of the window's height is not the form's: the margins, the header, the buttons and the gaps.
const AROUND: f32 = 32.0 + 50.0 + 24.0 + 36.0 + 32.0;

/// The dialog's picker, for the handlers and answers that look for it.
pub(super) const HOST: Host = Host {
    get: |s| s.crew_ui.initiative.settings.dialog.as_mut().map(|dialog| &mut dialog.picker),
    leave: close,
    save: State::save_look_dialog,
};

pub(crate) struct LookDialog {
    pub member: String,
    /// The look that is changed, and the revision it had. None for a new one.
    look: Option<(String, i64)>,
    pub(super) picker: Picker,
    /// The source as the host has it, with whatever this client does not know.
    kept: Map<String, Value>,
    /// They start to suggest once it is saved.
    then_suggest: bool,
    sent: Option<Request>,
    error: Option<String>,
}

impl LookDialog {
    fn saving(&self) -> bool {
        self.sent.as_ref().is_some_and(|request| !request.lost)
    }

    /// A save waits for what the app answers, or is on the wire. Nothing here changes until then.
    fn busy(&self) -> bool {
        self.saving() || self.picker.saves
    }
}

/// A save on the wire still lands.
pub(super) fn close(s: &mut State) {
    s.crew_ui.initiative.settings.dialog = None;
    for menu in app_source_view::MENUS {
        s.close(menu);
    }
}

impl State {
    /// Add a look for `member`, or change one of theirs.
    pub(crate) fn open_look_dialog(&mut self, member: &str, look: Option<&str>, then_suggest: bool) {
        if self.ideas_locked() {
            return;
        }
        let ui = &mut self.crew_ui.initiative;
        let stored = look.and_then(|id| ui.list.look(id));
        if look.is_some() && stored.is_none() {
            return;
        }
        let mut picker = Picker::new(member);
        if let Some(look) = stored
            && let Some(source) = AppSource::parse(&look.source)
        {
            picker.load(source, look.app());
        }
        picker.want();
        let kept = stored.and_then(|look| look.source.as_object().cloned()).unwrap_or_default();
        let look = stored.map(|look| (look.id.clone(), look.revision));
        ui.settings.menu = None;
        ui.settings.dialog =
            Some(LookDialog { member: member.to_owned(), look, picker, kept, then_suggest, sent: None, error: None });
    }

    pub(crate) fn save_look_dialog(&mut self) {
        let locked = self.ideas_locked();
        let Some(dialog) = self.crew_ui.initiative.settings.dialog.as_mut().filter(|d| !locked && !d.busy()) else {
            return;
        };
        if dialog.look.is_some() && dialog.picker.picked() && !dialog.picker.differs() {
            close(self);
            return;
        }
        let source = match dialog.picker.source() {
            Ok(source) => source,
            Err(fault) => {
                if fault.0 == Part::Look && self.look_to_save(HOST) {
                    log::info!("[crew.initiative] looking into the app before the save");
                } else if let Some(dialog) = &mut self.crew_ui.initiative.settings.dialog {
                    dialog.picker.refuse(fault);
                }
                return;
            }
        };
        let mut out = dialog.kept.clone();
        out.insert("kind".to_owned(), json!("app_items"));
        source.write(&mut out);
        let mut payload = json!({"memberId": dialog.member, "source": out});
        if let Some((id, revision)) = &dialog.look {
            payload["lookId"] = json!(id);
            payload["baseRevision"] = json!(revision);
        }
        let request = Request::new(payload.clone(), dialog.sent.take());
        let command = request.command.clone();
        dialog.sent = Some(request);
        dialog.error = None;
        let (member, then_suggest) = (dialog.member.clone(), dialog.then_suggest);
        log::info!("[crew.initiative] save a look of {member}");
        let call = MemberCall::Save { member, command: command.clone(), then_suggest };
        self.raw_call_with_command_id("crew_look_save", payload, command, |_| Pending::Crew(Call::Member(call)));
    }

    /// The look is saved: the dialog has nothing left to do. A level another device picked while
    /// it was open stays.
    fn look_landed(&mut self, member: &str, then_suggest: bool) {
        let quiet = self.member_initiative(member).is_some_and(|shown| shown.level == Level::Quiet);
        if then_suggest && quiet {
            self.set_initiative(member, Setting::Level(Level::Suggest));
        }
    }

    pub(super) fn look_dialog_reply(
        &mut self,
        member: &str,
        command: &str,
        then_suggest: bool,
        result: Result<Option<Value>, WsError>,
    ) {
        let ui = &mut self.crew_ui.initiative;
        let mine = |dialog: &LookDialog| dialog.sent.as_ref().is_some_and(|request| request.command == command);
        let shown = ui.settings.dialog.as_ref().is_some_and(mine);
        let error = match result {
            Ok(value) => {
                let look = value.as_ref().and_then(|value| value.get("look")).map(CrewLook::deserialize);
                if let Some(Ok(look)) = look {
                    ui.list.set_look(look);
                }
                if shown {
                    close(self);
                }
                self.look_landed(member, then_suggest);
                return;
            }
            Err(error) => error,
        };
        let why = words(&error, &self.crew_name(member));
        if !shown {
            self.toast_error("Could not save what they look at", &why);
            return;
        }
        let ui = &mut self.crew_ui.initiative.settings;
        let Some(dialog) = &mut ui.dialog else { return };
        match error.code.as_str() {
            CLOSED => {
                if let Some(request) = &mut dialog.sent {
                    request.lost = true;
                }
                dialog.error = Some(why);
            }
            // The row shows what it is now, and the dialog was about what it was.
            "REVISION_CONFLICT" | "not_found" => {
                if let Some((id, _)) = dialog.look.take() {
                    ui.fail(member, Spot::Look(id), CHANGED);
                }
                close(self);
                self.read_initiative();
            }
            _ => {
                dialog.sent = None;
                match issues(&error).iter().find_map(|issue| dialog.picker.fault(issue)) {
                    Some(fault) => dialog.picker.refuse(fault),
                    None => dialog.error = Some(why),
                }
            }
        }
    }

    /// The host's view arrived: a save the link lost may be in it.
    pub(super) fn look_dialog_watched(&mut self) {
        let ui = &mut self.crew_ui.initiative;
        let Some(dialog) = &ui.settings.dialog else { return };
        let Some(sent) = dialog.sent.as_ref().filter(|request| request.lost) else { return };
        let asked = AppSource::parse(&sent.payload["source"]);
        let looks = ui.list.member(&dialog.member).map(|m| m.looks.as_slice()).unwrap_or_default();
        let same = |look: &CrewLook| dialog.look.as_ref().is_none_or(|(id, _)| *id == look.id);
        if looks.iter().any(|look| same(look) && AppSource::parse(&look.source) == asked) {
            let (member, then_suggest) = (dialog.member.clone(), dialog.then_suggest);
            close(self);
            self.look_landed(&member, then_suggest);
        }
    }
}

/// Over the Initiative tab. Menus go in a layer of their own, over the dialog.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(dialog) = &s.crew_ui.initiative.settings.dialog else { return };
    let Some(m) = s.crew.members.iter().find(|m| m.id == dialog.member) else { return };
    if s.initiative_tab_member().as_deref() != Some(m.id.as_str()) {
        return;
    }
    let touch = phone.is_some();
    let title = if dialog.look.is_some() { "What to look at" } else { "Something to look at" };
    let mut menus = Vec::new();
    let body = body(s, t, dialog, m, touch, &mut menus);
    let [cancel, save] = buttons(s, t, dialog, touch);
    match phone {
        Some(window) => {
            let form = col()
                .key("crew-look-form")
                .w_full()
                .shrink()
                .min_h(0.0)
                .gap(16.0)
                .px(28.0)
                .pt(4.0)
                .pb(16.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .children(body)
                .thin_bar(t);
            // Under the form, not in it: a long one scrolls and these stay in reach.
            // The sheet's own ✕ is the way out.
            let foot = row().key("crew-look-foot").w_full().px(28.0).pt(12.0).child(save.grow(1.0));
            let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
            MobileSheet::new("crew-look", title)
                .open(true)
                .fill()
                .close_button()
                .child(col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot))
                .on_close(close)
                .build(t, window, layer);
        }
        None => {
            let window = rune::memo::layout_size("overlay-root").map_or(900.0, |[_, h]| h);
            let form = col().key("crew-look-form").w_full().max_h((window - AROUND).max(240.0)).gap(16.0);
            Dialog::new("crew-look", title)
                .width(560.0)
                .header(header(s, t, m, title))
                .child(form.scroll(ScrollSpec { stick_bottom: false }).children(body).thin_bar(t))
                .footer(cancel)
                .footer(save)
                .open(true)
                .on_close(close)
                .build(t, layer);
        }
    }
    layer.extend(menus);
}

fn header(s: &State, t: &Tokens, m: &CrewMemberView, title: &str) -> El {
    let c = &t.colors;
    let part = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(12.0, weight, 16.0)).color(ink).single_line().truncate_fade_width(FADE).shrink().min_w(0.0)
    };
    let words = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(part(title.to_owned(), 500.0, c.foreground))
        .child(part(format!("for {}", m.name), 400.0, c.muted_foreground));
    row()
        .key("crew-look-head")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(super::member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still))
        .child(words)
}

fn body(
    s: &State,
    t: &'static Tokens,
    dialog: &LookDialog,
    m: &CrewMemberView,
    touch: bool,
    menus: &mut Vec<El>,
) -> Vec<El> {
    let picker = &dialog.picker;
    let locked = s.ideas_locked() || dialog.busy();
    let shown = app_source_view::rows(s, t, HOST, picker, &m.name, locked, touch, menus);
    let mut rows = vec![col().key("crew-look-what").w_full().children(shown.first)];
    if picker.tool.is_some() {
        let given: Vec<String> =
            picker.other_details().iter().map(|given| format!("{}: {}", readable(&given.name), plain(&given.value))).collect();
        let summary = (!given.is_empty()).then(|| given.join(" · "));
        rows.push(more(t, "crew-look-more", picker.more, summary, touch, |s| {
            if let Some(dialog) = &mut s.crew_ui.initiative.settings.dialog {
                dialog.picker.more = !dialog.picker.more;
            }
        }));
        rows.extend(shown.more);
    }
    let mut out = vec![card(t, "crew-look-card", rows)];
    let app = picker.app_name();
    let first = s.crew_ui.initiative.list.member(&m.id).is_none_or(|x| x.looks.is_empty());
    if first && let Some(app) = app {
        let words = format!("{} reads the new items from {app}, and that uses your plan.", m.name);
        out.push(note(t, &words, touch).key("crew-look-plan"));
    }
    if dialog.busy() {
        let words = format!("Checking with {}. This can take a few seconds.", app.unwrap_or("the app"));
        out.push(note(t, &words, touch).key("crew-look-saving").role("status"));
    }
    out.extend(dialog.error.as_ref().map(|why| error(t, why, touch).key("crew-look-error")));
    out
}

fn buttons(s: &State, t: &'static Tokens, dialog: &LookDialog, touch: bool) -> [El; 2] {
    let size = if touch { ButtonSize::Touch } else { ButtonSize::Sm };
    let save = match (dialog.saving(), dialog.picker.saves, dialog.look.is_some()) {
        (true, ..) => "Saving…",
        (_, true, _) => "Checking…",
        (.., true) => "Save",
        _ => "Add",
    };
    [
        // What is on its way to the host is not taken back.
        Button::new(if dialog.saving() { "Close" } else { "Cancel" })
            .variant(ButtonVariant::Secondary)
            .size(size)
            .build(t)
            .key("crew-look-cancel")
            .on_press(close),
        Button::new(save)
            .size(size)
            .disabled(dialog.busy() || s.ideas_locked())
            .build(t)
            .key("crew-look-save")
            .on_press(|s: &mut State| s.save_look_dialog()),
    ]
}
