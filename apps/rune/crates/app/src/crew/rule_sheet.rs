//! The side sheet of one rule: whose it is, what it covers, how it was used, its switch, and
//! "Delete this rule". Both places that list rules open it (`approval_settings_view::rule_row`).

use rune::{El, col, row, text};
use theme::Tokens;
use ui::ButtonVariant;
use ui::overlay::Sheet;

use super::approval_settings_view::{label, rule_face, rule_meta, rule_switch};
use super::apps_view::{button, quiet, words};
use super::form_rows::error;
use crate::State;

pub(super) const WIDTH: f32 = 420.0;

/// A section of a side sheet.
pub(super) fn part(t: &Tokens, key: &str) -> El {
    col().key(key.to_owned()).w_full().px(20.0).py(16.0).gap(8.0).border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border)
}

/// Draws the open rule, while a list with it is on screen. `phone` is a phone's width.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<f32>, layer: &mut Vec<El>) {
    let ui = &s.crew_ui.approval_settings;
    let Some(id) = ui.sheet.as_deref().filter(|_| s.rule_rows_shown()) else { return };
    let Some((rule, on)) = ui.shown_rules().find(|(rule, _)| rule.id == id) else { return };
    let touch = phone.is_some();
    let member = s.crew.members.iter().find(|m| m.id == rule.member_id);
    let name = member.map_or("this teammate", |m| m.name.as_str());
    let title = rule.title();
    let head = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(rule_face(s, t, rule, 32.0))
        .child(label(t, touch, 500.0, &title, rule.covers().as_deref(), None));
    let facts = Some(rule_meta(s, rule)).filter(|meta| !meta.is_empty());
    let about = part(t, "crew-rule-sheet-about").child(head).children(facts.map(|line| quiet(t, touch, line).wrap()));
    // A teammate set to act without asking does so with this rule or without it.
    let now = match (member.is_some_and(|m| m.just_does_it()), on) {
        (false, true) => "Turn it off, and the next one waits for your yes.".to_owned(),
        (false, false) => "It is off, so each one waits for your yes.".to_owned(),
        (true, _) => format!("{name} is set to \"Without asking\" for everything, so this counts only in groups that ask first."),
    };
    let switch = row()
        .w_full()
        .min_h(44.0)
        .gap(12.0)
        .items_center()
        .child(text(format!("Let {name} do this")).font(words(touch, 400.0)).color(t.colors.foreground).wrap().grow(1.0).min_w(0.0))
        .child(rule_switch(s, t, rule, on, touch, "crew-rule-sheet-switch"));
    let failed = ui.rule_errors.get(&rule.id).map(|failed| error(t, &failed.why, touch).key("crew-rule-sheet-error"));
    let change = part(t, "crew-rule-sheet-change").child(switch).child(quiet(t, touch, now).wrap()).children(failed);
    let rail = if s.layout.record.rail_expanded { s.layout.record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    let mut sheet = Sheet::new("crew-rule-sheet", "Without asking")
        .pane(phone.unwrap_or(WIDTH))
        .touch(touch)
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .child(about)
        .child(change);
    if !s.crew.read_only {
        let id = rule.id.clone();
        let delete = button(t, &format!("crew-rule-delete-{}", rule.id), "Delete this rule", ButtonVariant::Outline, false, touch);
        sheet = sheet.footer(delete.on_press(move |s: &mut State| {
            s.crew_ui.approval_settings.sheet = None;
            s.crew_rule_delete(&id);
        }));
    }
    sheet.open(true).on_close(|s: &mut State| s.crew_ui.approval_settings.sheet = None).build(t, layer);
}
