//! The subagent detail on desktop and web (Wonder S11 to S14): a subagent's work in place of the
//! chat column, not docked beside it. A breadcrumb header (back, "{chat} / {subagent}", with the
//! subagent that started a nested one between them, its place
//! among the chat's subagents as text, Stop), the agent's icon with its status and meta line,
//! the workspace, then the work read like a chat (`subagent_panel`'s steps and outcome), and a
//! footer where the composer was: "You can't message it." with Back to chat. The phone keeps
//! `subagent_panel`'s bottom sheet.
//!
//! Motion is M1 (`tray_motion.rs`): the column's presence (the chat leaves, the detail comes in),
//! the header icon as the tray row's avatar flown over, and the body crossfading with a
//! 8 point slide when Previous or Next steps to a sibling.

use rune::{El, Icon, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::subagent_panel::{PanelSpec, format_tokens, missing_task, nav_keys, outcome, prompt_turn, steps};
use super::agents_tray;
use super::agents_tray_parts::{STOP_HOVER, STOP_PRESS};
use super::subagents::{
    Status, can_stop, child_calls, duration_ms, parent_of, record, record_num, record_str, reports_back, status, subagent_id, title, tool_id, type_chip, waiting,
};
use super::tray_motion::{self, Dir};
use super::{Ctx, COLUMN_MAX_W, Lenses};
use crate::markdown::Hooks;
use crate::type_::{TEXT_SM, TEXT_TOUCH, TEXT_XS, sans};

/// The steps' and the result's prose: 15 on a 1.6 line (`Step Text`, `Result Text`).
pub const PROSE_TEXT: rune::TextStyle = TEXT_TOUCH;

/// The widest the chat and the parent subagent draw in a nested run's breadcrumb, so its own
/// title keeps the room.
const CRUMB_MAX_W: f32 = 150.0;

/// What the open detail shows beyond the panel's own spec.
pub struct DetailSpec<'a> {
    pub panel: PanelSpec<'a>,
    /// The chat's title, the breadcrumb's parent.
    pub chat_title: &'a str,
    /// The chat's own agent, named on the agent line of a run that has no child agent.
    pub chat_agent: Option<&'a str>,
    /// Which way the last Previous or Next stepped, for the body's slide.
    pub dir: Dir,
    /// Reduced motion.
    pub still: bool,
    /// The wall clock, in epoch milliseconds (the elapsed time of a running subagent).
    pub now_ms: f64,
}

/// `message-square-off`: the footer's "no messaging" glyph (the app's icon set has none).
static MESSAGE_SQUARE_OFF: Icon = Icon {
    name: "MessageSquareOff",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15V5a2 2 0 0 0-2-2H9"/><path d="m2 2 20 20"/><path d="M3.6 3.6c-.4.3-.6.8-.6 1.4v16l4-4h10"/></g>"##,
};

/// The footer line while the subagent runs (`SubagentFooter`): what happens to its result.
pub const REPORTS_BACK: &str = "It reports back to this chat when it finishes.";

/// The footer's words: it cannot be messaged, and a running subagent that reports to this chat
/// says where its result goes.
pub fn footer_words(tool: &model::acp::types::Object, st: Status) -> String {
    if reports_back(tool, st) { format!("You can't message it. {REPORTS_BACK}") } else { "You can't message it.".to_owned() }
}

/// The meta line after the status (`Meta Text`): "· 6m 12s · Codex · gpt-5.2-codex · 31 tools ·
/// 102.4k tok". Each field shows only when present: the elapsed time, the agent (the child
/// agent, else the chat's), the role (or stated purpose) unless it repeats the agent, the model,
/// the tool count (`subagentToolCount`) and the tokens used.
pub fn meta_line(tool: &model::acp::types::Object, children: usize, elapsed: Option<String>, chat_agent: Option<&str>) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(elapsed);
    let agent = record_str(tool, &["agent", "name"]).or(chat_agent).filter(|a| !a.is_empty());
    parts.extend(agent.map(str::to_owned));
    parts.extend(type_chip(tool).filter(|role| Some(*role) != agent).map(str::to_owned));
    parts.extend(record_str(tool, &["model"]).map(str::to_owned));
    let count = children.max(record_num(tool, "/usage/toolUses").map_or(0, |n| n.max(0.0) as usize));
    if count > 0 {
        parts.push(format!("{count} {}", if count == 1 { "tool" } else { "tools" }));
    }
    parts.extend(record_num(tool, "/usage/totalTokens").map(format_tokens));
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| format!("· {}", parts.join(" · ")))
}

/// The workspace line (`workspaceLine`): "Worktree rune-fold from dev · ~/troupe/.worktrees/rune-fold"
/// with the branch glyph for a worktree run, its path with the folder glyph for another, and
/// "Runs in the chat's own folder." for a record that names none.
pub fn workspace_line(ws: Option<&serde_json::Value>) -> (&'static Icon, String) {
    let field = |k: &str| ws.and_then(|w| w.get(k)).and_then(serde_json::Value::as_str).filter(|s| !s.is_empty());
    let (mode, branch, base, path) = (field("mode"), field("branch"), field("base"), field("path"));
    if path.is_none() && branch.is_none() && base.is_none() {
        return (&i::FOLDER, "Runs in the chat's own folder.".to_owned());
    }
    let worktree = mode == Some("worktree");
    let lead: Vec<&str> = [worktree.then_some("Worktree"), branch].into_iter().flatten().collect();
    let lead = lead.join(" ");
    let head = match base {
        Some(base) => [lead.as_str(), &format!("from {base}")].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "),
        None => lead,
    };
    let line = [head.as_str(), path.unwrap_or_default()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
    (if worktree { &i::GIT_BRANCH } else { &i::FOLDER }, line)
}

/// `DetailStatusMark`: Working turns the comet spinner in `primary`; Done and Failed are a filled
/// disc with their glyph, Stopped a muted disc with a square, and a run that needs input a
/// warning dot.
fn status_mark(t: &Tokens, st: Status, wait: bool) -> El {
    let c = &t.colors;
    let disc = |fill| row().size(14.0, 14.0).center().radius(7.0).fill(fill);
    if st == Status::Running && !wait {
        return super::agents_tray_parts::spinner(14.0, c.primary);
    }
    if wait {
        return row().size(14.0, 14.0).center().child(el().size(8.0, 8.0).radius(4.0).fill(c.warning));
    }
    match st {
        Status::Done => disc(c.success).child(icon(&i::CHECK, 10.0).color(c.background)),
        Status::Failed => disc(c.destructive).child(icon(&i::X, 10.0).color(c.primary_foreground)),
        _ => disc(c.muted_foreground).child(el().size(6.0, 6.0).radius(1.0).fill(c.background)),
    }
}

fn status_word(st: Status, wait: bool) -> &'static str {
    if wait { "Needs input" } else { st.word() }
}

/// The status word's ink: warning while it waits, destructive when failed, muted when stopped.
fn status_ink(t: &Tokens, st: Status, wait: bool) -> rune::Color {
    let c = &t.colors;
    match (wait, st) {
        (true, _) => c.warning,
        (_, Status::Failed) => c.destructive,
        (_, Status::Stopped) => c.muted_foreground,
        _ => c.foreground,
    }
}

/// The Stop button (`Stop Button`): 32 high, a filled square and "Stop", in a hairline ring;
/// "Stopping" and held while the stop is on its way.
fn stop_button<S: 'static>(t: &Tokens, session: &str, subagent: String, stopping: bool, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let label = if stopping { "Stopping" } else { "Stop" };
    let mut button = row()
        .key(format!("subagent-stop-{session}"))
        .role("button")
        .label(label)
        .h(32.0)
        .pl(10.0)
        .pr(12.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .box_shadow(super::agents_tray_parts::ring(0.5, c.popover_edge))
        .child(row().size(12.0, 12.0).center().child(el().size(10.0, 10.0).radius(2.0).fill(c.foreground)).a11y_hidden())
        .child(text(label).font(sans(13.0, 500.0, 19.5)).color(c.foreground).single_line());
    if stopping {
        return button.opacity(0.6).disabled(true);
    }
    let session = session.to_owned();
    button = button.hover(c.foreground.alpha(STOP_HOVER)).press(c.foreground.alpha(STOP_PRESS)).focusable(true);
    button.on_press(move |s: &mut S| (lenses.stop_subagent)(s, session.clone(), subagent.clone()))
}

/// `Back Button`: 32 points, 8 left of the column's edge so its glyph lines up with the text.
fn back_button<S: 'static>(t: &Tokens, session: &str, on_back: impl Fn(&mut S, &mut rune::Tx) + 'static) -> El {
    let c = &t.colors;
    row()
        .key(format!("subagent-back-{session}"))
        .role("button")
        .label("Back")
        .size(32.0, 32.0)
        .ml(-8.0)
        .center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.foreground.alpha(STOP_HOVER))
        .press(c.foreground.alpha(STOP_PRESS))
        .child(icon(&i::ARROW_LEFT, 16.0).color(c.muted_foreground).group_color(c.foreground).a11y_hidden())
        .on_press(on_back)
}

/// `Subagent Footer`: where the composer was. It cannot be messaged; Back to chat returns.
fn footer<S: 'static>(t: &Tokens, session: &str, words: String, on_close: impl Fn(&mut S, &mut rune::Tx) + 'static) -> El {
    let c = &t.colors;
    let card = row()
        .w_full()
        .min_h(48.0)
        .gap(10.0)
        .pl(16.0)
        .pr(8.0)
        .items_center()
        .radius(16.0)
        .fill(c.popover)
        .child(icon(&MESSAGE_SQUARE_OFF, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(text(words).font(TEXT_SM).color(c.muted_foreground).wrap().grow(1.0).min_w(0.0))
        .child(
            row()
                .key(format!("subagent-back-to-chat-{session}"))
                .role("button")
                .label("Back to chat")
                .h(32.0)
                .px(12.0)
                .center()
                .radius(8.0)
                .fill(c.muted)
                .box_shadow(super::agents_tray_parts::ring(0.5, c.popover_edge))
                .hover(c.foreground.alpha(STOP_HOVER))
                .press(c.foreground.alpha(STOP_PRESS))
                .focusable(true)
                .child(text("Back to chat").font(sans(13.0, 500.0, 19.5)).color(c.foreground).single_line())
                .on_press(on_close),
        );
    let card = crate::paint::shadows(card, &t.shadows.shadow_control);
    row().key(format!("subagent-footer-{session}")).w_full().max_w(COLUMN_MAX_W).self_center().pt(12.0).pb(24.0).px(20.0).child(card)
}

/// Where focus goes when the detail closes: the chat row that opened it, else the tray row of the
/// subagent it ended on, or the tray's header when that row is gone (or the tray is shut).
pub fn return_focus<S: 'static>(state: &S, session: &str, open: &str, lenses: Lenses<S>) -> String {
    if let Some(opener) = (lenses.reader)(state).subagent_opener(session) {
        return opener.to_owned();
    }
    let in_tray = agents_tray::tray((lenses.acp)(state), session).rows.iter().any(|r| tool_id(r.tool) == open);
    if in_tray && (lenses.reader)(state).is_tray_open(session) {
        format!("subagent-row-{open}")
    } else {
        format!("agents-tray-{session}-toggle")
    }
}

/// The open subagent's detail in place of the chat (Wonder S11 to S14).
pub fn detail<S: 'static>(t: &'static Tokens, state: &S, d: DetailSpec, hooks: Hooks<S>, lenses: Lenses<S>) -> El {
    let DetailSpec { panel: p, chat_title, chat_agent, dir, still, now_ms } = d;
    let c = &t.colors;
    let st = status(p.tool, p.parent, p.agent_live);
    let wait = waiting(p.tool, st);
    let id = tool_id(p.tool);
    // S11's prose is 15 on 24 (the chat's is 14).
    let hooks = Hooks { body_font: Some(PROSE_TEXT), ..hooks };
    let ctx = Ctx { t, session: p.session.to_owned(), rows: std::rc::Rc::default(), lenses, hooks, phone: false, marks: Default::default() };
    let children = child_calls(ctx.tools(state), &id).len();
    let focus_to = return_focus(state, p.session, &id, lenses);
    let close = {
        let (session, focus_to) = (p.session.to_owned(), focus_to.clone());
        move |s: &mut S, tx: &mut rune::Tx| {
            (lenses.reader_mut)(s).close_subagent(&session);
            tx.focus_when_shown(focus_to.clone(), tx.focus_visible());
        }
    };
    let back = {
        let (session, focus_to) = (p.session.to_owned(), focus_to.clone());
        // The dispatches the chat holds now: Back skips a parent the tool-call window dropped.
        let held: std::collections::BTreeSet<String> = ctx.tools(state).iter().map(tool_id).collect();
        move |s: &mut S, tx: &mut rune::Tx| {
            (lenses.reader_mut)(s).back_subagent(&session, |id| held.contains(id));
            if (lenses.reader)(s).subagent_panel(&session).is_none() {
                tx.focus_when_shown(focus_to.clone(), tx.focus_visible());
            }
        }
    };
    let swap = tray_motion::sibling_switch(dir, still).transition();

    let title_el = text(title(p.tool))
        .key(format!("subagent-crumb-title-{id}"))
        .font(sans(15.0, 500.0, 22.5))
        .color(c.foreground)
        .single_line()
        .truncate()
        .min_w(0.0)
        .transition(swap);
    let crumb = |key: &'static str, words: String| text(words).key(key).font(sans(15.0, 400.0, 22.5)).color(c.muted_foreground).single_line().truncate().min_w(0.0);
    let slash = || text("/").font(sans(15.0, 400.0, 22.5)).color(c.muted_foreground).single_line().a11y_hidden();
    let chat = crumb("subagent-crumb-chat", chat_title.to_owned());
    let mut crumbs = row().grow(1.0).min_w(0.0).gap(6.0).items_center();
    // A nested run names the subagent that started it between the chat and itself.
    crumbs = match parent_of(ctx.tools(state), p.tool) {
        Some(parent) => crumbs
            .child(chat.max_w(CRUMB_MAX_W))
            .child(slash())
            .child(crumb("subagent-crumb-parent", title(parent)).max_w(CRUMB_MAX_W)),
        None => crumbs.child(chat.max_w_frac(0.45)),
    };
    let mut top = row().w_full().gap(8.0).items_center().child(back_button(t, p.session, back)).child(crumbs.child(slash()).child(title_el));
    if p.total > 1 {
        top = top.child(text(format!("{} of {} · \u{2191}\u{2193}", p.index + 1, p.total)).key("subagent-position").font(TEXT_XS).color(c.muted_foreground).single_line());
    }
    if can_stop(p.tool, st)
        && let Some(sub) = subagent_id(p.tool).filter(|id| !id.is_empty())
    {
        top = top.child(stop_button(t, p.session, sub, p.stopping, lenses));
    }

    let mut icon_box = row().key(format!("subagent-detail-icon-{id}")).size(20.0, 20.0).center().radius(6.0).fill(c.muted).child(p.glyph).a11y_hidden();
    if (lenses.reader)(state).subagent_avatar_flies(p.session) {
        icon_box = icon_box.matched(tray_motion::avatar_id(p.session, &id)).matched_motion(tray_motion::avatar_morph(still));
    }
    let mut meta = row().w_full().gap(8.0).items_center().child(icon_box).child(
        row()
            .gap(6.0)
            .items_center()
            .child(status_mark(t, st, wait))
            .child(text(status_word(st, wait)).font(sans(13.0, 500.0, 19.5)).color(status_ink(t, st, wait)).single_line()),
    );
    let elapsed = duration_ms(p.tool, st, now_ms).map(super::background::elapsed);
    if let Some(line) = meta_line(p.tool, children, elapsed, chat_agent) {
        meta = meta.child(text(line).key(format!("subagent-meta-{id}")).font(sans(13.0, 400.0, 19.5)).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    }
    let (glyph, line) = workspace_line(record(p.tool).and_then(|r| r.get("workspace")));
    let workspace = row()
        .key(format!("subagent-workspace-{id}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(row().size(20.0, 20.0).center().child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden()))
        .child(text(line).font(sans(13.0, 400.0, 19.5)).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    // The agent and workspace lines swap with the sibling; the header's frame stays.
    let lines = col().key(format!("subagent-lines-{id}")).w_full().gap(8.0).child(meta).child(workspace).transition(swap);
    let header = col().w_full().max_w(COLUMN_MAX_W).pt(16.0).pb(13.5).px(20.0).gap(8.0).child(top).child(lines);
    // `0 .5px 0 border`: the hairline under the header; its half point comes out of the padding.
    let rule = el().key(format!("subagent-header-rule-{}", p.session)).w_full().h(0.5).fill(c.border).a11y_hidden();
    let header = col().key(format!("subagent-header-{}", p.session)).w_full().items_center().child(header).child(rule);

    // The work: the task as the opening turn, then its steps and the outcome.
    let prompt = record_str(p.tool, &["prompt"]).filter(|s| !s.trim().is_empty());
    let task_key = format!("subagent-prompt-{id}");
    let task = match prompt {
        Some(prompt) => {
            let reader = (lenses.reader)(state);
            prompt_turn(t, p.session, task_key.clone(), prompt, None, reader.is_subagent_prompt_open(p.session, &task_key), reader.subagent_prompt_width(), lenses)
        }
        None => missing_task(t, p.agent_name),
    };
    let work = col()
        .w_full()
        .max_w(COLUMN_MAX_W)
        .self_center()
        .px(20.0)
        .py(24.0)
        .pb(24.0)
        .gap(16.0)
        .child(task)
        .children(steps(&ctx, state, p.tool, p.parent, p.agent_live, p.agent_name))
        .children(outcome(&ctx, p.tool, st, p.agent_name))
        // The prompts' room is the column less its padding: the clamp counts lines in it.
        .on_layout(move |s: &mut S, [_, _, w, _]: [f32; 4]| {
            (lenses.reader_mut)(s).set_subagent_prompt_width(w - 40.0);
        });
    let body = col()
        .key(format!("subagent-panel-{id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(work)
        .transition(swap);

    let foot = footer(t, p.session, footer_words(p.tool, st), close);
    let (session, prev, next, total) = (p.session.to_owned(), p.prev, p.next, p.total);
    // The surface, its header and its footer keep their keys across siblings, so focus a step
    // takes away (a control of the old subagent's) is handed to one of theirs, and the keys
    // still come here.
    col()
        .key(format!("subagent-surface-{}", p.session))
        .role("complementary")
        .label("Subagent")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .on_key(nav_keys(session, prev, next, total, Some(focus_to), lenses))
        .child(header)
        .child(body)
        .child(foot)
}
