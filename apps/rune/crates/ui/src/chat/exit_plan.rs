//! Claude's `ExitPlanMode`: the plan it asks the user to approve, drawn on the plan review card
//! with every answer Claude offers, and the row it leaves in the transcript. The shapes are
//! those of claude-agent-acp (`src/tool-calls/reporters/interaction.ts`,
//! `src/permissions/options/tools.ts`).

use std::borrow::Cow;
use std::rc::Rc;

use model::acp::approvals::PendingPermission;
use model::acp::types::Object;
use rune::{El, Tx, col, row, text};
use serde_json::Value;
use theme::Tokens;

use super::Lenses;
use super::approvals::Whose;
use super::elicitation::plan_review::{plan_box, plan_frame, plan_head};
use super::prompt_card::{INSET, small};
use super::tool_call::Summary;
use crate::ThinBar as _;
use crate::markdown::{self, LinkTarget};
use crate::type_::TEXT_XS;

/// Opens a web link of the plan, after the user confirms it.
pub type OpenUrl<S> = fn(&mut S, &str);

/// The heading claude-agent-acp gives this prompt (`src/permissions/presentation.ts`).
const TITLE: &str = "Ready to code?";
/// The titles its tool call has before and after approval.
const CALL_TITLES: [&str; 2] = ["Approve Plan", "Exited Plan Mode"];
const SUMMARY_CHARS: usize = 120;

fn field<'a>(call: &'a Object, key: &str) -> &'a str {
    call.get(key).and_then(Value::as_str).unwrap_or("")
}

fn meta<'a>(call: &'a Object, key: &str) -> Option<&'a str> {
    call.get("_meta")?.get("claudeCode")?.get(key)?.as_str()
}

fn filled(words: Option<&str>) -> Option<&str> {
    words.map(str::trim).filter(|w| !w.is_empty())
}

fn input_plan(call: &Object) -> Option<&str> {
    filled(call.get("rawInput")?.get("plan")?.as_str())
}

fn content_text(call: &Object) -> Option<Cow<'_, str>> {
    let parts: Vec<&str> = call
        .get("content")?
        .as_array()?
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("content"))
        .filter_map(|item| filled(item.pointer("/content/text")?.as_str()))
        .collect();
    match parts.as_slice() {
        [] => None,
        [one] => Some(Cow::Borrowed(one)),
        many => Some(Cow::Owned(many.join("\n\n"))),
    }
}

/// Whether `call` is Claude's `ExitPlanMode`. Its name decides when the call has one; a
/// restored call has only its kind and title.
pub fn is_exit_plan(call: &Object) -> bool {
    if let Some(name) = meta(call, "toolName").or_else(|| filled(Some(field(call, "name")))) {
        return name == "ExitPlanMode";
    }
    field(call, "kind") == "switch_mode" && (CALL_TITLES.contains(&field(call, "title").trim()) || input_plan(call).is_some())
}

/// The plan a permission request asks about. None for any other request, and for one that
/// carries no plan text.
pub fn requested(p: &PendingPermission) -> Option<Cow<'_, str>> {
    let call = p.tool_call.as_ref()?;
    let offered = p.options.as_array().into_iter().flatten().any(|o| o.get("optionId").and_then(Value::as_str).is_some_and(|id| id.starts_with("exit-plan-")));
    if !offered && !is_exit_plan(call) {
        return None;
    }
    input_plan(call).map(Cow::Borrowed).or_else(|| content_text(call))
}

/// The review card for `plan`, with the request's own answers: `allows` in Claude's order, then
/// `refuses`. They share one wrapping row, because the two groups of `prompt_card::actions`
/// squeeze each other's labels when Claude's four answers are wider than the card.
#[allow(clippy::too_many_arguments)]
pub(super) fn card<S: 'static>(t: &'static Tokens, p: &PendingPermission, plan: &str, whose: Whose<'_>, phone: bool, lenses: Lenses<S>, open_url: Option<OpenUrl<S>>, allows: Vec<El>, refuses: Vec<El>) -> El {
    let session = p.session_id.clone();
    let links = markdown::Hooks::<S> {
        on_link: Rc::new(move |s: &mut S, target: LinkTarget, _: &mut Tx| match target {
            LinkTarget::Url(url) => match open_url {
                Some(open) => open(s, &url),
                None => log::info!("[chat] a plan link has nowhere to open"),
            },
            LinkTarget::File(path) => (lenses.open_file)(s, &session, None, path),
            LinkTarget::Fragment(_) => {}
        }),
        ..markdown::Hooks::default()
    };
    let title = whose.teammate.map_or_else(|| TITLE.to_owned(), |name| format!("{name} has a plan"));
    let mut head = plan_head(t, &title, phone);
    if let Some(a) = whose.asking {
        let place = if a.child.worktree { " in its worktree" } else { "" };
        let words = format!("{} sub-agent asks{place} · {}", a.child.name, a.child.title);
        head = head.child(
            row().key("permission-asking").w_full().gap(6.0).items_center().child(a.glyph).child(text(words).font(small(phone)).color(t.colors.muted_foreground).wrap().min_w(0.0).shrink()),
        );
    }
    if let Some(face) = whose.face {
        let face = col().pl(INSET).pt(14.0).shrink_by(0.0).a11y_hidden().child(face);
        head = row().w_full().items_start().child(face).child(col().grow(1.0).min_w(0.0).child(head));
    }
    let shell = col().key(format!("permission-{}", p.request_id)).role("region").label(title).w_full().shrink().min_h(0.0);
    let answers = row().w_full().gap(if phone { 12.0 } else { 8.0 }).items_center().flex_wrap().children(allows).children(refuses);
    let foot = col().w_full().px(INSET).py(12.0).border_sides([0.5, 0.0, 0.0, 0.0], t.colors.border).child(answers);
    plan_frame(t, shell, head, vec![plan_box(t, &p.request_id, plan, &links, phone)], foot)
}

fn failed(call: &Object) -> bool {
    matches!(field(call, "status"), "failed" | "cancelled")
}

/// The plan of a transcript call. A failed call's content is the reason it failed.
fn shown_plan(call: &Object) -> Option<Cow<'_, str>> {
    input_plan(call).map(Cow::Borrowed).or_else(|| if failed(call) { None } else { content_text(call) })
}

/// The first line of the plan as plain words.
fn headline(plan: &str) -> String {
    let line = plan.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("```") && !l.chars().all(|c| matches!(c, '-' | '*' | '_' | '='))).unwrap_or("");
    let cut: String = line.chars().take(SUMMARY_CHARS * 2).collect();
    let plain = markdown::rendered_text(&cut).text;
    let plain = plain.trim();
    match plain.char_indices().nth(SUMMARY_CHARS) {
        Some((at, _)) => format!("{}…", &plain[..at]),
        None => plain.to_owned(),
    }
}

/// The row's words for an `ExitPlanMode` call.
pub(super) fn summary(call: &Object) -> Option<Summary> {
    if !is_exit_plan(call) {
        return None;
    }
    let verb = match field(call, "status") {
        "pending" | "in_progress" => "Proposing plan",
        "completed" => "Approved plan",
        "failed" if matches!(meta(call, "nonExecutionKind"), None | Some("user-rejected")) => "Kept planning",
        _ => "Plan not approved",
    };
    let primary = shown_plan(call).map(|plan| headline(&plan)).unwrap_or_default();
    Some(Summary { verb: verb.to_owned(), primary, detail: None, diff_stat: None })
}

pub(super) fn has_detail(call: &Object) -> bool {
    is_exit_plan(call) && shown_plan(call).is_some()
}

fn unfenced(words: &str) -> &str {
    let words = words.trim();
    match words.strip_prefix("```").and_then(|w| w.strip_suffix("```")).and_then(|w| w.split_once('\n')) {
        Some((_, inner)) if !inner.contains("```") => inner.trim(),
        _ => words,
    }
}

/// What an opened `ExitPlanMode` row shows: why it failed, then the plan as Markdown.
pub(super) fn detail<S: 'static>(t: &'static Tokens, key: &str, call: &Object, links: Option<&markdown::Hooks<S>>) -> Option<Vec<El>> {
    if !is_exit_plan(call) {
        return None;
    }
    let plan = shown_plan(call)?;
    let c = &t.colors;
    let md = format!("md-{key}-plan");
    let prose = match links {
        Some(links) => markdown::prose(t, &md, &plan, false, links),
        None => markdown::card_prose(t, &md, &plan, &markdown::Hooks::<S>::default()),
    };
    let mut out = Vec::new();
    if failed(call) {
        let why = content_text(call).or_else(|| filled(call.get("rawOutput").and_then(Value::as_str)).map(Cow::Borrowed));
        if let Some(why) = why.filter(|why| why.trim() != plan) {
            out.push(text(unfenced(&why).to_owned()).font(TEXT_XS).color(c.muted_foreground).wrap());
        }
    }
    out.push(
        col()
            .key(format!("{key}-plan"))
            .w_full()
            .max_h(360.0)
            .radius(6.0)
            .border(1.0, c.border.alpha(0.5))
            .fill(c.background.alpha(0.5))
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(12.0).py(10.0).child(prose))
            .thin_bar(t),
    );
    Some(out)
}
