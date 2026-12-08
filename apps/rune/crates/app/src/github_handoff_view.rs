//! The item tab's Agent actions bar (`GithubHandoffBar.tsx`) with its Resolve comments picker
//! (`ResolveCommentsDialog`), and its Linked chats list (`GithubLinkedChats.tsx`).

use model::github::handoff::{self as ho, Action};
use model::github::{ChecksResult, ItemDetail, ItemRef};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::base::Spinner;
use ui::git::glyph;
use ui::overlay::Dialog;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::github_handoff::LinkedChat;

/// `ICONS`.
fn action_icon(action: Action) -> &'static str {
    match action {
        Action::Start => "Bot",
        Action::Ask => "MessageQuestion",
        Action::Review => "Eye",
        Action::FixCi => "Wrench",
        Action::ResolveComments => "Comment",
    }
}

/// `GithubHandoffBar`: one row of outline buttons, each with its hint; a write hand-off sits
/// behind the write gate, and a blocked one stays visible with its reason under the row.
pub fn handoff_bar(
    s: &State,
    t: &'static Tokens,
    at: &ItemRef,
    data: &ItemDetail,
    checks: Option<&ChecksResult>,
    phone: bool,
) -> El {
    let c = &t.colors;
    let git = s
        .active_project()
        .is_some_and(|p| p.client.is_git_repo == Some(true));
    let actions = ho::actions(data, checks, git);
    let key = model::github::item_key(&at.cwd, at.repo, at.number);
    let running = s.github_handoff_running(&key);
    let busy = s.github_handoff_busy();
    let admits = s.writes_admitted();
    let mut bar = row()
        .key("github-agent-actions")
        .role("toolbar")
        .label("Agent actions")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .items_center();
    let mut reasons: Vec<&'static str> = Vec::new();
    for state in &actions {
        if let Some(reason) = state.blocked_reason
            && !reasons.contains(&reason)
        {
            reasons.push(reason);
        }
        let gated = state.writes && !admits;
        let spinning = running == Some(state.action);
        let label = if spinning {
            format!("{}\u{2026}", state.label)
        } else {
            state.label.to_owned()
        };
        let mut button = Button::new(label)
            .variant(ButtonVariant::Outline)
            .size(if phone {
                ButtonSize::Touch
            } else {
                ButtonSize::Xs
            })
            .disabled(gated || state.blocked_reason.is_some() || busy);
        button = if spinning {
            button.leading(
                Spinner::new()
                    .size(14.0)
                    .decorative()
                    .build(c.foreground, false),
            )
        } else {
            button.icon(glyph(action_icon(state.action)))
        };
        let (at, action) = (at.clone(), state.action);
        let control = button
            .build(t)
            .key(format!("github-handoff-{action:?}"))
            .help(state.blocked_reason.unwrap_or(action.hint()).to_owned())
            .on_press(move |s: &mut State| s.github_handoff(&at, action));
        bar = bar.child(ui::base::write_gate::write_gate(t, gated, control));
    }
    col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(bar)
        .children(reasons.into_iter().map(|r| {
            text(r.to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap()
        }))
}

/// `GithubLinkedChats`: the item's chats as rows that open them, or `empty` without any.
pub fn linked_chats(
    t: &'static Tokens,
    chats: &[LinkedChat],
    phone: bool,
    empty: Option<&str>,
) -> Option<El> {
    let c = &t.colors;
    if chats.is_empty() {
        return empty.map(|line| {
            text(line.to_owned())
                .font(sans(14.0, 400.0, 20.0))
                .color(c.muted_foreground)
                .wrap()
        });
    }
    let mut list = col()
        .w_full()
        .radius(8.0)
        .border(1.0, c.border)
        .fill(c.card)
        .clip_rounded(8.0);
    for (i, chat) in chats.iter().enumerate() {
        if i > 0 {
            list = list.child(el().w_full().h(1.0).fill(c.border));
        }
        list = list.child(linked_row(t, chat, phone));
    }
    Some(
        col()
            .key("github-linked-chats")
            .role("region")
            .label("Linked chats")
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .child(
                text("Linked chats")
                    .font(sans(14.0, 500.0, 20.0))
                    .color(c.foreground)
                    .role("heading"),
            )
            .child(list),
    )
}

/// One linked chat: its action, the reviewed commit for a Review, its title, whether it runs,
/// then Open.
fn linked_row(t: &'static Tokens, chat: &LinkedChat, phone: bool) -> El {
    let c = &t.colors;
    let link = &chat.link;
    let title = if chat.title.is_empty() {
        "Agent chat".to_owned()
    } else {
        chat.title.clone()
    };
    let mut line = row()
        .key(format!("github-linked-{}", link.session_id))
        .role("button")
        .label(format!("{} {title}", link.action.label()))
        .w_full()
        .min_w(0.0)
        .min_h(if phone { 44.0 } else { 40.0 })
        .px(16.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .hover(c.foreground.alpha(0.03))
        .child(icon(glyph("Bot"), 16.0).color(c.muted_foreground))
        .child(
            text(link.action.label())
                .font(sans(14.0, 500.0, 20.0))
                .color(c.foreground)
                .single_line(),
        );
    if let Some(sha) = &link.head_sha {
        let short: String = sha.chars().take(7).collect();
        line = line.child(
            el().px(4.0)
                .radius(4.0)
                .fill(c.muted)
                .help(format!("Reviewed commit {sha}"))
                .child(
                    text(short)
                        .font(mono(11.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .single_line(),
                ),
        );
    }
    line = line.child(
        text(title)
            .font(sans(14.0, 400.0, 20.0))
            .color(c.muted_foreground)
            .single_line()
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if chat.running {
        line = line.child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    Spinner::new()
                        .size(12.0)
                        .decorative()
                        .build(c.primary, false),
                )
                .child(
                    text("Running")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                ),
        );
    }
    let session = link.session_id.clone();
    line.child(
        row()
            .gap(2.0)
            .items_center()
            .child(
                text("Open")
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            )
            .child(icon(glyph("ChevronRight"), 14.0).color(c.muted_foreground)),
    )
    .on_press(move |s: &mut State| s.open_chat(&session))
}

/// `ResolveCommentsDialog`: the unresolved threads, all on at first; only the chosen ones
/// reach the prompt.
pub fn resolve_dialog(
    s: &State,
    t: &'static Tokens,
    at: &ItemRef,
    phone: bool,
    layer: &mut Vec<El>,
) {
    let Some(pick) = s.github.handoff.resolve.as_ref().filter(|p| &p.at == at) else {
        return;
    };
    let c = &t.colors;
    let threads = s.github_unresolved_threads(at);
    let mut list = col().key("github-resolve-threads").w_full().gap(4.0);
    for thread in &threads {
        let on = pick.selected.contains(&thread.id);
        let location = thread.line.map_or(thread.path.clone(), |line| {
            format!("{}:{line}", thread.path)
        });
        let mut head = row().w_full().min_w(0.0).gap(6.0).items_center().child(
            text(location)
                .font(mono(11.0, 400.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_w(0.0)
                .help(thread.path.clone()),
        );
        if thread.is_outdated {
            head = head.child(
                el().px(6.0).radius(999.0).fill(c.muted).child(
                    text("Outdated")
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.muted_foreground),
                ),
            );
        }
        let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(head);
        if let Some(first) = thread.comments.first() {
            let preview = format!(
                "{}: {}",
                first.author,
                crate::github_logic::plain_preview(&first.body)
            );
            words = words.child(
                text(preview)
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .wrap()
                    .max_lines(2),
            );
        }
        let id = thread.id.clone();
        list = list.child(
            row()
                .key(format!("github-resolve-{}", thread.id))
                .role("switch")
                .label(format!("Hand off {}", thread.path))
                .checked(on)
                .w_full()
                .min_h(if phone { 44.0 } else { 0.0 })
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .items_start()
                .radius(8.0)
                .border(1.0, c.border)
                .hover(c.foreground.alpha(0.03))
                .child(words)
                .child(ui::Switch::new(on).build(t).a11y_hidden())
                .on_press(move |s: &mut State| s.github_toggle_resolve(&id)),
        );
    }
    let chosen = threads
        .iter()
        .filter(|t| pick.selected.contains(&t.id))
        .count();
    let size = if phone {
        ButtonSize::Touch
    } else {
        ButtonSize::Sm
    };
    let label = if chosen == 1 {
        "Hand off 1 thread".to_owned()
    } else {
        format!("Hand off {chosen} threads")
    };
    Dialog::new(crate::github_handoff_pr::RESOLVE_DIALOG, "Resolve review comments")
        .description("An agent works on the chosen threads in a new worktree on the PR head and pushes there. You resolve the threads on GitHub.")
        .child(ui::base::scroll_area::scroll_area(t, "github-resolve-scroll", list).w_full().max_h(420.0))
        .footer(
            Button::new("Cancel").variant(ButtonVariant::Outline).size(size).build(t).key("github-resolve-cancel").on_press(|s: &mut State| s.github_close_resolve()),
        )
        .footer(Button::new(label).size(size).disabled(chosen == 0).build(t).key("github-resolve-confirm").on_press(|s: &mut State| s.github_confirm_resolve()))
        .open(true)
        .on_close(|s: &mut State| s.github_close_resolve())
        .build(t, layer);
}
