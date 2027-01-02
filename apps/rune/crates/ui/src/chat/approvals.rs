//! The permission request that waits on the user (`PermissionPrompt`), and what the reader did
//! with the prompts of a chat. The question cards are in `question`.

use std::collections::BTreeSet;

use model::acp::Event;
use model::acp::approvals::PendingPermission;
use model::acp::asking::AskingChild;
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::Lenses;
use super::prompt_card::{INSET, Weight, actions, answer, inset, panel, small};
pub use super::question::{minimize_key, option_key, other_key, question_card, question_is_multi, resume_key};
use crate::type_::{MONO_SM, MONO_TOUCH, MONO_XS, TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM};

/// One option of a permission request (`PermissionOption`).
struct Choice {
    id: String,
    name: String,
    kind: String,
}

impl Choice {
    fn allows(&self) -> bool {
        matches!(self.kind.as_str(), "allow_once" | "allow_always")
    }
    fn rejects(&self) -> bool {
        matches!(self.kind.as_str(), "reject_once" | "reject_always")
    }
}

fn choices(options: &Value) -> Vec<Choice> {
    let text = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    options
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| Choice { id: text(o, "optionId"), name: text(o, "name"), kind: text(o, "kind") })
        .collect()
}

/// `pickPrimaryAllowOption`: the narrowest allow, else the first.
fn primary_allow(choices: &[Choice]) -> Option<&str> {
    let mut allows = choices.iter().filter(|c| c.allows());
    let first = allows.clone().next();
    allows.find(|c| c.kind == "allow_once").or(first).map(|c| c.id.as_str())
}

/// `permissionToolTitle`.
pub fn permission_tool_title(tool_call: Option<&model::acp::types::Object>) -> String {
    let Some(call) = tool_call else { return "this action".into() };
    call.get("title")
        .or_else(|| call.get("toolCallId"))
        .and_then(Value::as_str)
        .unwrap_or("this action")
        .to_owned()
}

/// `APPROVAL_ACTIVATION_GUARD_MS`: on a phone, taps this soon after a request shows are
/// ignored, so a tap aimed at the editor cannot land on Allow as the prompt appears.
pub const APPROVAL_GUARD_MS: f64 = 400.0;

/// The orchestrated child asking (`askingOrchestratedSubagent`) and its glyph.
pub struct Asking<'a> {
    pub child: &'a AskingChild,
    pub glyph: El,
}

/// The teammate whose chat asks. With their `face` the card is theirs, as every other request in Crew
/// is; without it, in Code, only its words say who it is.
pub struct Asker<'a> {
    pub name: &'a str,
    pub face: Option<El>,
}

/// Who the plan on a review card comes from.
pub(super) struct Whose<'a> {
    pub(super) asking: Option<Asking<'a>>,
    pub(super) teammate: Option<&'a str>,
    pub(super) face: Option<El>,
}

/// The command a call would run, for the terminal block: its input's `command`, joined when the
/// agent sends it as words.
fn command(call: Option<&model::acp::types::Object>) -> Option<String> {
    let command = match call?.get("rawInput")?.get("command")? {
        Value::String(line) => line.clone(),
        Value::Array(words) => words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
        _ => return None,
    };
    Some(command).filter(|c| !c.trim().is_empty())
}

/// Longer than this, or on several lines, the detail block shows what the chip cuts.
const CHIP_CHARS: usize = 60;

/// What the block under the head shows, and whether it is a command. A command that is the
/// title already stays in the chip; a chip that can't hold its title hands it to the block.
fn detail(title: &str, command: Option<String>) -> Option<(String, bool)> {
    let long = |s: &str| s.contains('\n') || s.chars().count() > CHIP_CHARS;
    match command {
        Some(c) if c.trim() != title.trim().trim_matches('`') || long(&c) => Some((c, true)),
        None if long(title) => Some((title.to_owned(), false)),
        _ => None,
    }
}

/// The longest explanation a request shows.
const EXPLAINED_CHARS: usize = 2000;

/// The text an agent sent with its request, such as why it asks or the arguments of an MCP
/// tool. Text that repeats the title or the command is left out.
pub fn explanation(call: Option<&model::acp::types::Object>, shown: &[&str]) -> Option<String> {
    let bare = |s: &str| s.trim().trim_matches('`').trim().to_owned();
    let parts: Vec<String> = call?
        .get("content")?
        .as_array()?
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("content"))
        .filter_map(|item| item.pointer("/content/text")?.as_str())
        .map(|words| {
            let words = words.trim();
            // One fenced block reads better without its fences.
            match words.strip_prefix("```").and_then(|w| w.strip_suffix("```")).and_then(|w| w.split_once('\n')) {
                Some((_, inner)) if !inner.contains("```") => inner.trim().to_owned(),
                _ => words.to_owned(),
            }
        })
        .filter(|words| !words.is_empty() && !shown.iter().any(|s| bare(s) == bare(words)))
        .collect();
    let all = parts.join("\n\n");
    if all.is_empty() {
        return None;
    }
    Some(match all.char_indices().nth(EXPLAINED_CHARS) {
        Some((cut, _)) => format!("{}…", &all[..cut]),
        None => all,
    })
}

/// The terminal block: the whole command, wrapped, scrolling when it is taller than a screenful.
fn terminal(t: &Tokens, key: &str, words: String, prompt: bool, phone: bool) -> El {
    let c = &t.colors;
    let font = if phone { MONO_TOUCH } else { MONO_SM };
    let line = row()
        .w_full()
        .gap(8.0)
        .items_start()
        .children(prompt.then(|| text("$").font(font).color(c.success).a11y_hidden()))
        .child(text(words).font(font).color(c.foreground).wrap_anywhere().grow(1.0).min_w(0.0));
    let scroll = col().key(key.to_owned()).w_full().max_h(200.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(line.padding(12.0)).thin_bar(t);
    col().w_full().px(INSET).child(inset(t, 12.0).child(scroll))
}

/// `PermissionPrompt`, the card above the composer: "Approval needed" and what the agent wants
/// to run (or which sub-agent asks), the command in full, and a button per option, allows first
/// and rejects at the right edge; with no reject option, "Cancel request". On a phone a tap in
/// the request's first 400 ms on screen is ignored, and everywhere a press in the first 400 ms of
/// one that took the place of another. `asker` is the teammate whose chat it is: the
/// card then says in a sentence what they want. In Crew the head is theirs too, and the answers stand
/// in the order their AI gave, a no in quiet ink like "Don't send" on the other cards there.
pub fn permission_prompt<S: 'static>(
    t: &'static Tokens,
    p: &PendingPermission,
    asking: Option<Asking<'_>>,
    phone: bool,
    lenses: Lenses<S>,
    asker: Option<Asker<'_>>,
) -> El {
    permission_prompt_with(t, p, asking, phone, lenses, asker, None)
}

/// [`permission_prompt`], with `open_url` for the web links of a plan it shows.
pub fn permission_prompt_with<S: 'static>(
    t: &'static Tokens,
    p: &PendingPermission,
    asking: Option<Asking<'_>>,
    phone: bool,
    lenses: Lenses<S>,
    asker: Option<Asker<'_>>,
    open_url: Option<super::exit_plan::OpenUrl<S>>,
) -> El {
    let c = &t.colors;
    let (asker, face) = asker.map_or((None, None), |asker| (Some(asker.name), asker.face));
    let in_crew = face.is_some();
    let refuse = if in_crew { Weight::Quiet } else { Weight::Refuse };
    let plan = super::exit_plan::requested(p);
    let reviews = plan.is_some();
    // No other card in Crew has a shield, and a plan's answers are ways to go on.
    let shields = !in_crew && !reviews;
    let choices = choices(&p.options);
    let primary = primary_allow(&choices).map(str::to_owned);
    let respond = |option: Option<String>| {
        let (chat, request) = (p.session_id.clone(), p.request_id.clone());
        move |s: &mut S| {
            // `respond(requestId, optionId)` never runs for an option without an id.
            if option.as_deref() == Some("") {
                return;
            }
            let (picks, now) = (&(lenses.reader)(s).picks, super::subagents::now_ms());
            if (phone && picks.too_early(&request, now)) || picks.took_a_place(&chat, &request, now) {
                log::info!("[chat] ignored an early press on a permission request");
                return;
            }
            if reviews {
                log::info!("[chat] plan review answered: {}", option.as_deref().unwrap_or("cancel"));
            }
            (lenses.step)(s, Event::RespondPermission(request.clone(), option.clone()));
        }
    };
    let button = |choice: &Choice| {
        let weight = if primary.as_deref() == Some(choice.id.as_str()) {
            Weight::Primary
        } else if choice.rejects() {
            refuse
        } else {
            Weight::Secondary
        };
        let mut b = answer(t, choice.name.clone(), weight, phone).wrap();
        if choice.allows() && shields {
            b = b.icon(&i::SHIELD_CHECK);
        } else if choice.rejects() && shields {
            b = b.icon(&i::SHIELD_ALERT);
        }
        b.build(t).key(format!("permission-option-{}", choice.id)).on_press(respond(Some(choice.id.clone())))
    };
    let has_reject = choices.iter().any(Choice::rejects);
    let cancel = (!has_reject).then(|| {
        let cancel = answer(t, "Cancel request", refuse, phone);
        let cancel = if in_crew { cancel } else { cancel.icon(&i::SHIELD_ALERT) };
        cancel.build(t).key("permission-cancel").on_press(respond(None))
    });
    let (start, end): (Vec<El>, Vec<El>) = if in_crew {
        (choices.iter().map(button).chain(cancel).collect(), Vec::new())
    } else {
        let allows = choices.iter().filter(|c| c.allows());
        let others = choices.iter().filter(|c| !c.allows() && !c.rejects());
        let rejects = choices.iter().filter(|c| c.rejects());
        (allows.chain(others).map(button).collect(), rejects.map(button).chain(cancel).collect())
    };

    if let Some(plan) = plan {
        let whose = Whose { asking, teammate: asker, face };
        return super::exit_plan::card(t, p, &plan, whose, phone, lenses, open_url, start, end);
    }

    let title = permission_tool_title(p.tool_call.as_ref());
    let run = command(p.tool_call.as_ref());
    let why = explanation(p.tool_call.as_ref(), &[&title, run.as_deref().unwrap_or_default()]);
    // In Crew a request is words. What the AI itself says of it stays, as its command does.
    let args = if !in_crew && run.is_none() && why.is_none() { super::approval_args::arguments(p.tool_call.as_ref(), &title) } else { None };
    let block = detail(&title, run);
    // A command is no sentence, and a long title is in the block.
    let does = asker.filter(|_| asking.is_none() && block.is_none()).zip(model::crew_activity::act(&title));
    let lead = match (&asking, asker) {
        (Some(a), _) => format!("{} sub-agent wants to run", a.child.name),
        (None, Some(name)) => format!("{name} wants to run"),
        (None, None) => "The agent is waiting for permission to run".to_owned(),
    };
    let body = if phone { TEXT_TOUCH } else { TEXT_SM };
    let said = |words: String| text(words).font(body).color(c.muted_foreground).wrap().min_w(0.0).shrink();
    let name = text(title).font(if phone { MONO_TOUCH } else { MONO_XS }).color(c.foreground).min_w(0.0).shrink();
    // The block below says it in full; without one the chip wraps instead of cutting.
    let name = if block.is_some() { name.single_line().truncate() } else { name.wrap_anywhere() };
    let chip = row().min_w(0.0).shrink().px(6.0).py(2.0).radius(4.0).fill(c.muted).child(name);
    let line = match does {
        Some((name, does)) => said(format!("{name} wants to {}.", does.trim_end_matches('.'))).color(c.foreground),
        None => row()
            .w_full()
            .gap(4.0)
            .items_center()
            .flex_wrap()
            .child(said(lead))
            .child(row().min_w(0.0).max_w_full().items_center().child(chip))
            .children(in_worktree(&asking).then(|| said("in its worktree.".to_owned()))),
    };
    let head_words = match asker {
        Some(name) if in_crew => format!("{name} asks"),
        _ => "Approval needed".to_owned(),
    };
    let mut heading = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .flex_wrap()
        .child(text(head_words.clone()).font(if phone { TEXT_TOUCH_MEDIUM } else { TEXT_SM_MEDIUM }).color(c.foreground));
    if let Some(a) = asking {
        // "Approval needed · <glyph> <dispatch title>" (`AskingChild`).
        heading = heading.child(text("·").font(small(phone)).color(c.muted_foreground).a11y_hidden()).child(
            row()
                .key("permission-asking")
                .min_w(0.0)
                .shrink()
                .gap(6.0)
                .items_center()
                .child(a.glyph)
                .child(text(a.child.title.clone()).font(small(phone)).color(c.muted_foreground).single_line().truncate().min_w(0.0).shrink()),
        );
    }
    let shield = || row().size(36.0, 36.0).center().radius(10.0).fill(c.warning.alpha(0.1)).child(icon(&i::SHIELD_ALERT, 18.0).color(c.warning));
    let head = row()
        .w_full()
        .gap(12.0)
        .items_start()
        .px(INSET)
        .pt(16.0)
        .child(face.unwrap_or_else(shield).shrink_by(0.0).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(heading).child(line));
    let mut card = col().key(format!("permission-{}", p.request_id)).role("region").label(head_words).w_full().shrink().min_h(0.0);
    // In a window too short for the card what is asked scrolls, and the answers stay, a gap under it.
    let answers_gap = if block.is_some() || why.is_some() || args.is_some() { 16.0 } else { 12.0 };
    let mut asked = col().key("permission-asked").w_full().gap(12.0).shrink().min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(head);
    if let Some((words, prompt)) = block {
        asked = asked.child(terminal(t, "permission-command", words, prompt, phone));
    }
    if let Some(why) = why {
        asked = asked.child(terminal(t, "permission-detail", why, false, phone));
    }
    if let Some(args) = args {
        asked = asked.child(terminal(t, "permission-arguments", args, false, phone));
    }
    let note = |words: &str| text(words.to_owned()).color(c.muted_foreground).wrap();
    if choices.is_empty() {
        let words = match asker {
            Some(name) => format!("There is no answer to pick. Cancel the request, and {name} does not do it."),
            None => "The agent provided no choices. Cancel the request to keep this action blocked.".to_owned(),
        };
        asked = asked.child(note(&words).font(body).pl(64.0).pr(INSET));
    }
    card = card.child(asked.thin_bar(t)).child(col().w_full().px(INSET).pt(answers_gap).pb(if has_reject && asker.is_none() { 8.0 } else { 16.0 }).child(actions(phone, start, end)));
    if has_reject && asker.is_none() {
        card = card.child(note("Choose an option to resume the agent. This request stays here until you respond.").font(small(phone)).px(INSET).pb(12.0));
    }
    panel(t, card)
}

fn in_worktree(asking: &Option<Asking<'_>>) -> bool {
    asking.as_ref().is_some_and(|a| a.child.worktree)
}

/// What the reader did with the open prompts: picks and typed answers by question id, the
/// questions minimised, and when each permission request came on screen (the tap guard).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    picked: std::collections::BTreeMap<String, Vec<String>>,
    /// The typed answer of a question that allows one (`allowFreeText`).
    other: std::collections::BTreeMap<String, rune::TextEdit>,
    /// Questions folded to their one-line bar (`minimized`).
    minimized: BTreeSet<String>,
    /// Permission requests on screen, with the wall-clock ms they came on screen at.
    shown: std::collections::BTreeMap<String, f64>,
    /// Per chat the permission request it asks now, and when that one took the place of another.
    asked: std::collections::BTreeMap<String, (String, Option<f64>)>,
}

/// Whether `now` is in the first 400 ms after `at`. A clock that stepped back never keeps a guard
/// closed.
fn just_came(at: f64, now: f64) -> bool {
    (0.0..APPROVAL_GUARD_MS).contains(&(now - at))
}

impl Picks {
    pub fn of(&self, question_id: &str) -> &[String] {
        self.picked.get(question_id).map_or(&[], Vec::as_slice)
    }

    /// Toggle `value`: several picks for a multi-select question, else the one.
    pub fn toggle(&mut self, question_id: &str, value: &str, multi: bool) {
        let picked = self.picked.entry(question_id.to_owned()).or_default();
        if !multi {
            *picked = vec![value.to_owned()];
        } else if let Some(at) = picked.iter().position(|v| v == value) {
            picked.remove(at);
        } else {
            picked.push(value.to_owned());
        }
    }

    pub fn forget(&mut self, question_id: &str) {
        self.picked.remove(question_id);
        self.other.remove(question_id);
        self.minimized.remove(question_id);
    }

    pub fn is_minimized(&self, question_id: &str) -> bool {
        self.minimized.contains(question_id)
    }

    /// Minimise or restore the question.
    pub fn set_minimized(&mut self, question_id: &str, minimized: bool) {
        if minimized {
            self.minimized.insert(question_id.to_owned());
        } else {
            self.minimized.remove(question_id);
        }
    }

    /// The permission requests on screen now: a newcomer is stamped `now`, one gone from the
    /// screen forgets its stamp so it is stamped again when it shows (`isVisible`).
    pub fn stamp_shown(&mut self, visible: &[String], now: f64) {
        self.shown.retain(|id, _| visible.contains(id));
        for id in visible {
            self.shown.entry(id.clone()).or_insert(now);
        }
    }

    /// Whether a tap on request `request_id` at `now` falls in its first 400 ms on screen.
    pub fn too_early(&self, request_id: &str, now: f64) -> bool {
        self.shown.get(request_id).is_some_and(|at| just_came(*at, now))
    }

    /// The request that each chat asks at `now`, by chat.
    pub fn note_asked(&mut self, asked: std::collections::BTreeMap<String, String>, now: f64) {
        let was = std::mem::take(&mut self.asked);
        let since = |chat: &str, request: &str| match was.get(chat) {
            Some((before, at)) if before == request => *at,
            before => before.map(|_| now),
        };
        self.asked = asked
            .into_iter()
            .map(|(chat, request)| {
                let at = since(&chat, &request);
                (chat, (request, at))
            })
            .collect();
    }

    /// Whether a press on `request_id` in `chat` at `now` may be meant for another request, whose
    /// place it took less than 400 ms ago. One not noted yet took it this moment.
    pub fn took_a_place(&self, chat: &str, request_id: &str, now: f64) -> bool {
        self.asked.get(chat).is_some_and(|(asked, at)| asked != request_id || at.is_some_and(|at| just_came(at, now)))
    }

    pub fn other_of(&self, question_id: &str) -> Option<&rune::TextEdit> {
        self.other.get(question_id)
    }

    /// The question's typed answer.
    pub fn other(&mut self, question_id: &str) -> &mut rune::TextEdit {
        self.other.entry(question_id.to_owned()).or_default()
    }

    /// `sendAnswer`: the picks, then the typed answer; on a single-choice question typing
    /// replaces the pick.
    pub fn answer(&self, question_id: &str, multi: bool) -> Vec<String> {
        let typed = self.other.get(question_id).map_or("", |e| e.text.trim());
        let picked = self.of(question_id).to_vec();
        match (typed.is_empty(), multi) {
            (true, _) => picked,
            (false, true) => picked.into_iter().chain([typed.to_owned()]).collect(),
            (false, false) => vec![typed.to_owned()],
        }
    }
}

#[cfg(test)]
#[path = "claude_cards_tests.rs"]
mod claude_cards_tests;
