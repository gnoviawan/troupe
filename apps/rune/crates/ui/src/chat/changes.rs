//! A chat's Changes (`ChatStatusChips`' Changes segment and `chat/ChangesPanel.tsx`): a segment
//! of the status rail with the file-diff glyph, the count and a blue dot for changes not
//! looked at yet (a red one when Git status failed); its panel lists the uncommitted files the
//! chat touched with their `+N −M`, opens one on a press, and offers "Discard all" (confirmed
//! in place) and "Open in Git".

use std::rc::Rc;

use model::acp::changed_files::{self, ChangedFile, ChatChangedFiles, FileStatus, Source};
use rune::{El, Span, col, el, icon, rich, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::overlay::{Placement, Popover};
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

/// Rows shown before "Show N more" (`MAX_ROWS`).
pub const MAX_ROWS: usize = 4;

/// The 10px mark beside the count (`StatusMarkKind` minus the spinner).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Changes the user has not looked at.
    New,
    /// Git status failed for the folder.
    Failed,
}

/// Where "Discard all" stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Confirm,
    Running,
}

/// What the segment and its panel draw.
pub struct Spec<'a> {
    pub key: String,
    pub changes: &'a ChatChangedFiles,
    pub open: bool,
    pub phone: bool,
    pub mark: Option<Mark>,
    /// The first Git read for the folder is still out: no empty state shows.
    pub first_read: bool,
    /// That read has taken `SKELETON_DELAY_MS` (400 ms): the skeleton shows.
    pub skeleton: bool,
    /// The discard's error, else Git status's.
    pub error: Option<&'a str>,
    pub phase: Phase,
    /// The chat's turn runs: "Discard all" waits for it.
    pub turn_active: bool,
    /// A git write runs: "Discard all" waits for it too.
    pub git_busy: bool,
    /// The host takes git writes for the folder.
    pub writable: bool,
}

/// What the panel's presses do.
pub struct Actions<S> {
    /// Opens or closes the panel.
    pub open: Rc<dyn Fn(&mut S, bool)>,
    /// A row: the host closes the panel and opens the file (its full path).
    pub file: Rc<dyn Fn(&mut S, String)>,
    /// "Open in Git" and "Show N more"; None hides both.
    pub open_git: Option<Rc<dyn Fn(&mut S)>>,
    /// "Discard all" asks (`Confirm`), Cancel goes back (`Idle`).
    pub phase: Rc<dyn Fn(&mut S, Phase)>,
    /// The confirm's destructive button.
    pub discard: Rc<dyn Fn(&mut S)>,
    /// The error's "Try again".
    pub retry: Rc<dyn Fn(&mut S)>,
}

/// The segment's accessible name (`Changes: 2 changed files, new changes`).
#[must_use]
pub fn label(count: usize, mark: Option<Mark>) -> String {
    let words = changed_files::plural(count, "changed file");
    match mark {
        Some(Mark::Failed) => format!("Changes: {words}, Git status failed"),
        Some(Mark::New) => format!("Changes: {words}, new changes"),
        None => format!("Changes: {words}"),
    }
}

/// The confirm's question.
#[must_use]
pub fn confirm_text(count: usize) -> String {
    format!(
        "Discard changes in {}? New files are deleted, and your own edits in these files go too. Whole files are reverted, including edits made outside this chat. You can't undo this.",
        changed_files::plural(count, "file")
    )
}

/// Why "Discard all" is held: the chat's turn runs, else a git write does. Holding it off with
/// a reason beats the silent refusal the git driver gives a write it cannot start.
fn held(turn_active: bool, git_busy: bool) -> Option<&'static str> {
    if turn_active {
        Some("Stop the turn to discard")
    } else if git_busy {
        Some("Wait for the Git write to finish")
    } else {
        None
    }
}

/// The panel's body and leading styles: the phone floor on a phone, 12 px rows on desktop.
fn fonts(phone: bool) -> (rune::TextStyle, rune::TextStyle) {
    if phone { (TEXT_TOUCH, TEXT_TOUCH_MEDIUM) } else { (TEXT_XS, TEXT_XS_MEDIUM) }
}

/// `+N −M` in the added and destructive inks.
fn line_counts(t: &Tokens, added: u64, removed: u64, font: rune::TextStyle) -> El {
    let plus = format!("+{added}");
    let words = format!("{plus} \u{2212}{removed}");
    let spans = vec![
        Span::new(0, plus.len()).color(t.colors.diff_added_foreground),
        Span::new(plus.len() + 1, words.len()).color(t.colors.destructive),
    ];
    rich(words, spans).font(font)
}

/// `CountLane`: a deleted file's `−N`, else `+N −M`, else a rename's "Renamed".
fn count_lane(t: &Tokens, file: &ChangedFile, font: rune::TextStyle) -> El {
    let c = &t.colors;
    let deleted = file.status == Some(FileStatus::Deleted);
    let content = if deleted && file.removed > 0 {
        Some(text(format!("\u{2212}{}", file.removed)).font(font).color(c.destructive))
    } else if file.added > 0 || file.removed > 0 {
        Some(line_counts(t, file.added, file.removed, font))
    } else if file.status == Some(FileStatus::Renamed) {
        Some(text("Renamed").font(font).color(c.connection))
    } else {
        None
    };
    row().w(64.0).justify_end().children(content)
}

/// `ChangeRow`: the file glyph, its name, its folder and the counts. A deleted file has
/// nothing to open, so its row is static.
fn change_row<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, file: &ChangedFile, on_file: Rc<dyn Fn(&mut S, String)>) -> El {
    let c = &t.colors;
    let (font, _) = fonts(spec.phone);
    let name = changed_files::base_name(&file.path);
    let name = if name.is_empty() { file.path.clone() } else { name.to_owned() };
    let dir = changed_files::dir_name(&file.path, &spec.changes.row_base);
    let deleted = file.status == Some(FileStatus::Deleted);
    let label = file.status.map_or_else(|| file.path.clone(), |s| format!("{}, {}", file.path, s.label()));
    let mut r = row()
        .key(format!("{}-row-{}", spec.key, file.path))
        .label(label)
        .help(file.path.clone())
        .w_full()
        .h(if spec.phone { 44.0 } else { 32.0 })
        .gap(8.0)
        .px(10.0)
        .items_center()
        .radius(6.0)
        .child(icon(&i::FILE, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(
            text(name)
                .font(font)
                .color(if deleted { c.muted_foreground } else { c.secondary_foreground })
                .single_line()
                .truncate()
                .min_w(0.0),
        )
        .child(text(dir).font(font).color(c.muted_foreground).single_line().truncate().grow(1.0).min_w(0.0))
        .child(count_lane(t, file, font));
    if deleted {
        r = r.role("group");
    } else {
        let path = file.path.clone();
        r = r
            .role("button")
            .focusable(true)
            .hover(c.row_hover_solid)
            .on_press(move |s: &mut S| on_file(s, path.clone()));
    }
    r
}

fn skeleton(t: &Tokens) -> El {
    let c = &t.colors;
    let bars = [96.0, 128.0, 80.0, 112.0].map(|w| {
        row()
            .h(32.0)
            .gap(8.0)
            .px(10.0)
            .items_center()
            .child(el().size(14.0, 14.0).radius(2.0).fill(c.muted))
            .child(el().size(w, 10.0).radius(2.0).fill(c.muted))
            .child(el().grow(1.0))
            .child(el().size(40.0, 10.0).radius(2.0).fill(c.muted))
            .a11y_hidden()
    });
    col().role("status").label("Loading changes").children(bars)
}

fn footer(t: &Tokens, child: El) -> El {
    col().w_full().mt(4.0).px(4.0).pt(6.0).pb(2.0).border_sides([0.5, 0.0, 0.0, 0.0], t.colors.border).child(child)
}

fn open_git_button<S: 'static>(t: &'static Tokens, key: &str, open_git: Option<&Rc<dyn Fn(&mut S)>>) -> Option<El> {
    let go = open_git?.clone();
    Some(
        Button::new("Open in Git")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key(format!("{key}-open-git"))
            .on_press(move |s: &mut S| go(s)),
    )
}

/// The panel's body (`ChangesPanel`).
pub fn panel<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, actions: &Actions<S>) -> El {
    let c = &t.colors;
    let changes = spec.changes;
    let (font, medium) = fonts(spec.phone);
    let count = changes.files.len();
    let is_git = changes.source == Source::Git;
    let show_rows = count > 0 && spec.error.is_none();
    let show_empty = count == 0 && spec.error.is_none() && !spec.first_read;

    let mut title = row()
        .min_h(32.0)
        .gap(8.0)
        .px(10.0)
        .items_center()
        .child(text("Changes").font(medium).color(c.foreground));
    if show_rows {
        let mut words = row()
            .grow(1.0)
            .justify_end()
            .gap(6.0)
            .min_w(0.0)
            .items_center()
            .child(text(changed_files::summary(changes)).font(font).color(c.muted_foreground).single_line().truncate().min_w(0.0));
        if is_git && (changes.total_added > 0 || changes.total_removed > 0) {
            words = words.child(line_counts(t, changes.total_added, changes.total_removed, font));
        }
        title = title.child(words);
    }
    let mut body = col().key(format!("{}-panel", spec.key)).w_full().child(title);

    if spec.first_read && spec.skeleton && is_git && count == 0 && spec.error.is_none() {
        body = body.child(skeleton(t));
    }

    if show_rows {
        let capped = actions.open_git.is_some() && count > MAX_ROWS;
        let shown = if capped { &changes.files[..MAX_ROWS] } else { &changes.files[..] };
        let rows: Vec<El> = shown.iter().map(|f| change_row(t, spec, f, actions.file.clone())).collect();
        if capped {
            body = body.children(rows);
            if let Some(go) = actions.open_git.clone() {
                body = body.child(
                    row()
                        .key(format!("{}-more", spec.key))
                        .role("button")
                        .focusable(true)
                        .w_full()
                        .h(if spec.phone { 44.0 } else { 32.0 })
                        .pl(32.0)
                        .pr(10.0)
                        .items_center()
                        .radius(6.0)
                        .hover(c.row_hover_solid)
                        .child(text(format!("Show {} more", count - MAX_ROWS)).font(font).color(c.muted_foreground))
                        .on_press(move |s: &mut S| go(s)),
                );
            }
        } else {
            body = body.child(
                col().key(format!("{}-list", spec.key)).w_full().max_h(288.0).scroll(rune::ScrollSpec { stick_bottom: false }).children(rows),
            );
        }
    }

    if show_empty {
        body = body.child(text("No uncommitted changes from this chat").font(font).color(c.secondary_foreground).wrap().px(10.0).py(8.0));
    }

    if let Some(error) = spec.error {
        let retry = actions.retry.clone();
        body = body.child(
            col()
                .role("alert")
                .gap(4.0)
                .px(10.0)
                .py(8.0)
                .child(text("Could not read Git status.").font(font).color(c.destructive))
                .child(text(error.to_owned()).font(font).color(c.muted_foreground).wrap())
                .child(
                    Button::new("Try again")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key(format!("{}-retry", spec.key))
                        .mt(4.0)
                        .on_press(move |s: &mut S| retry(s)),
                ),
        );
    }

    let can_discard = is_git && spec.writable;
    let open_git = open_git_button(t, &spec.key, actions.open_git.as_ref());
    if show_rows && spec.phase == Phase::Idle && (can_discard || open_git.is_some()) {
        let mut bar = row().w_full().gap(8.0).items_center();
        if can_discard {
            let ask = actions.phase.clone();
            let hold = held(spec.turn_active, spec.git_busy);
            let mut discard = Button::new("Discard all")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .ink(c.destructive)
                .disabled(hold.is_some())
                .build(t)
                .key(format!("{}-discard-all", spec.key));
            if let Some(why) = hold {
                discard = discard.help(why);
            } else {
                discard = discard.on_press(move |s: &mut S| ask(s, Phase::Confirm));
            }
            bar = bar.child(discard);
        }
        if let Some(button) = open_git {
            bar = bar.child(el().grow(1.0)).child(button);
        }
        body = body.child(footer(t, bar));
    } else if show_rows && spec.phase != Phase::Idle {
        let running = spec.phase == Phase::Running;
        let cancel = actions.phase.clone();
        let discard = actions.discard.clone();
        let confirm_label = if running { "Discarding…".to_owned() } else { format!("Discard {}", changed_files::plural(count, "file")) };
        // A confirm left open while a write starts keeps its button off until the write
        // settles: the git driver refuses a discard it cannot start. React disables it with no
        // tooltip here (`ChangesPanel.tsx`), so a turn starting under the confirm says nothing
        // (issue #2751).
        let hold = if running { None } else { held(spec.turn_active, spec.git_busy) };
        let mut go = Button::new(confirm_label)
            .variant(ButtonVariant::Destructive)
            .size(ButtonSize::Xs)
            .disabled(running || hold.is_some())
            .build(t)
            .key(format!("{}-discard-confirm", spec.key));
        if hold.is_none() && !running {
            go = go.on_press(move |s: &mut S| discard(s));
        }
        let mut back = Button::new("Cancel").variant(ButtonVariant::Secondary).size(ButtonSize::Xs).disabled(running).build(t).key(format!("{}-discard-cancel", spec.key));
        if !running {
            back = back.on_press(move |s: &mut S| cancel(s, Phase::Idle));
        }
        body = body.child(footer(
            t,
            col()
                .w_full()
                .gap(8.0)
                .px(6.0)
                .pb(4.0)
                .child(text(confirm_text(count)).font(if spec.phone { TEXT_TOUCH } else { TEXT_XS }).color(c.foreground).wrap())
                .child(row().w_full().items_center().child(back).child(el().grow(1.0)).child(go)),
        ));
    } else if show_empty && let Some(button) = open_git {
        body = body.child(footer(t, row().w_full().child(button)));
    }
    body
}

/// The segment and its popover; the popover's layer elements go into `layer`.
pub fn segment<S: 'static>(t: &'static Tokens, spec: &Spec<'_>, actions: &Actions<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let count = spec.changes.files.len();
    let open = spec.open;
    let toggle = actions.open.clone();
    let mut chip = row()
        .key(format!("{}-segment", spec.key))
        .role("button")
        .label(label(count, spec.mark))
        .help(format!("{} · Open list", changed_files::plural(count, "changed file")))
        .w_full()
        .h(if spec.phone { 44.0 } else { 28.0 })
        .gap(4.0)
        .px(4.0)
        .center()
        .radius(14.0)
        .hover(c.rail_segment_hover)
        .focusable(true)
        .child(icon(&i::FILE_DIFF, 14.0).color(if open { c.foreground } else { c.muted_foreground }))
        .child(text(format!("{count}")).font(TEXT_XS_MEDIUM).color(c.foreground))
        .on_press(move |s: &mut S| toggle(s, !open));
    if let Some(mark) = spec.mark {
        let ink = if mark == Mark::New { c.primary_fill } else { c.destructive };
        chip = chip.child(el().size(6.0, 6.0).radius(3.0).fill(ink).a11y_hidden());
    }
    if open {
        chip = chip.fill(c.rail_segment_active);
    }
    // Esc or a press outside cancels the confirm first and closes the panel next.
    let (close, back, phase) = (actions.open.clone(), actions.phase.clone(), spec.phase);
    Popover::new(format!("{}-popover", spec.key), chip)
        .label("Changed files")
        .child(panel(t, spec, actions))
        .open(open)
        .placement(if spec.phone { Placement::BottomEnd } else { Placement::LeftStart })
        .width(if spec.phone { 340.0 } else { 360.0 })
        .padding(4.0)
        .on_close(move |s: &mut S| match phase {
            Phase::Confirm => back(s, Phase::Idle),
            Phase::Running => {}
            Phase::Idle => close(s, false),
        })
        .build(t, layer)
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
