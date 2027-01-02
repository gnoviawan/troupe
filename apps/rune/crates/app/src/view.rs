//! The shell frame. Desktop: rail | main area | side panel | tool strip (`ShellFrame`). Below
//! the phone breakpoint the phone shell (`phone`) replaces it. Every open overlay mounts in one
//! layer above the frame.
//!
//! Where the window has no native titlebar (Windows), the top row is the titlebar, as in the
//! Tauri app: Rune draws the caption buttons at the top-right over the tool strip, which starts
//! below them, and the top row left of the strip ends with drag space for their remainder. A
//! screen without the shell, the phone shell included, sits under a drag band instead.

use client::link::Status;
use model::shell_layout::{self, Event as LayoutEvent, Tab};
use rune::{Cursor, Cx, Drag, El, Phase, Tx, col, el, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use ui::shell::{self, COLLAPSED_RAIL, PHONE_MAX_WIDTH, TOP_ROW};
use ui::type_::{MONO_SM, TEXT_SM, mono, sans};

use crate::explorer_host;
use crate::window_caption::Caption;
use crate::{Edge, Route, State};

const ROOT: &str = "troupe-root";
const RAIL_TOGGLE: &str = "Expand or collapse projects";
/// The rail's divider width, in points.
const DIVIDER: f32 = 1.0;

/// macOS: the traffic lights hide while the rail is collapsed, as React's `ShellRail` hides
/// them (`setTrafficLightsHidden`), so the collapsed mark and the main area's expand toggle
/// need no room for them. Any frame that doesn't set this shows them again.
fn hide_traffic_lights(cx: &mut Cx<State>) {
    if cfg!(target_os = "macos") {
        cx.set_titlebar(shell::mac_titlebar().controls(false));
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = s.tokens();
    ui::window::enter(cx.window_key());
    // Each build records afresh the chats it draws (`chat_view::tab_body`).
    s.session.chat.drawn.borrow_mut().clear();
    // The https video is a page element. Hide it while a dialog is open.
    s.session.chat.clips.set_covered(s.overlays.depth() > 0);
    // And the consent cards it draws; the modal surfaces it builds are counted afresh.
    s.consent_view_start();
    ui::overlay::take_modal_built();
    let caption = Caption::read(s, cx);
    if caption.titlebar {
        // Rune takes the height in window points and the top row lays out in zoomed ones.
        cx.titlebar_height(TOP_ROW * s.zoom.factor());
        cx.caption_color(t.colors.foreground);
    }
    let mut layer = Vec::new();
    let root = screen(s, t, cx, caption, &mut layer);
    crate::quit::dialog(s, t, &mut layer);
    if s.draws_caption {
        layer.push(crate::window_caption::drawn(t));
    }
    let root = crate::screen_swap::land(s, ui::overlay::root(root, layer));
    let root = crate::crew::unseen::watched(s, root);
    // Only while the command editor has focus: a window paste handler otherwise turns an
    // unclaimed Ctrl+V into a clipboard read (the browser's permission prompt).
    if s.session.terms.editor.has_focus.is_some() { root.on_paste(window_paste) } else { root }
}

/// A paste no text field took. On the web the command editor's drawn caret turns the page's
/// input method on, so its Ctrl+V comes as the browser's paste event, not as a key.
fn window_paste(s: &mut State, text: &str, tx: &mut rune::Tx) {
    if let Some(id) = tx.focused().and_then(crate::command_editor::field_terminal).map(str::to_owned)
        && s.session.terms.editor.sessions.read(&id).phase != model::terminal::session::Phase::Submitting
    {
        s.command_paste(&id, text);
    }
}

/// A drag band the height of the shell's top row, for a screen without that row where the view
/// is the window's titlebar.
pub(crate) fn titlebar_band() -> El {
    el().key("titlebar-band").w_full().h(TOP_ROW).window_drag()
}

/// `screen` under [`titlebar_band`] where the view is the window's titlebar.
fn banded(screen: El, caption: Caption) -> El {
    if !caption.titlebar {
        return screen;
    }
    col().w_full().h_full().child(titlebar_band()).child(screen.grow(1.0).min_h(0.0))
}

/// The desktop frame's `parts` in `root`. Beside a rail without room for the window's buttons
/// ([`Caption::above`]) the frame goes under the drag band, and nothing in it steps aside. The
/// parts keep their place in the tree when the rail folds, so what is open in them stays.
fn framed(s: &State, root: El, caption: Caption, parts: impl FnOnce(Caption) -> Vec<El>) -> El {
    if !caption.titlebar || caption.lights <= 0.0 {
        return root.children(parts(caption));
    }
    // While the rail is dragged the frame stays where it is: only the width it ends with counts.
    let rail = if s.layout.record.rail_expanded { s.layout.record.rail_width as f32 } else { COLLAPSED_RAIL };
    let above = caption.above(rail);
    let lights = if above { 0.0 } else { caption.lights };
    let frame = row().key("window-frame").w_full().grow(1.0).min_h(0.0).children(parts(Caption { lights, ..caption }));
    root.child(col().w_full().h_full().children(above.then(titlebar_band)).child(frame))
}

thread_local! {
    /// How many of this frame's layer entries are floating non-modal panels (a rail hover
    /// panel, the chat selection button): they don't cover the workspace.
    static FLOATING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Pushes a floating, non-modal panel onto `layer`. React doesn't count these surfaces as an
/// interface overlay, so they leave the chat's consent card where it is.
pub(crate) fn push_floating(layer: &mut Vec<El>, el: El) {
    FLOATING.with(|f| f.set(f.get() + 1));
    layer.push(el);
}

/// Whether an overlay covers the workspace (`useInterfaceOverlayOpen`): a layer entry that is
/// not a floating panel, or a modal the frame built (the phone drawer).
fn overlay_open(layer: &[El]) -> bool {
    layer.len() > FLOATING.with(std::cell::Cell::get) || ui::overlay::take_modal_built()
}

/// The app-wide pointer and focus look, set on every run: every pressable shows the pointing
/// hand and a disabled control the default arrow, and keyboard focus draws the theme's ring
/// inside the border box (an outset ring clips in scroll areas) instead of Rune's system blue.
pub(crate) fn pointer_look<S>(t: &'static Tokens, cx: &mut Cx<S>) {
    cx.press_cursor(Cursor::Pointer);
    cx.disabled_cursor(Cursor::Default);
    cx.focus_ring(2.0, 0.0, t.colors.focus_ring);
    cx.help_look(ui::overlay::help_look(t));
}

/// The screen, keyed `ROOT`; its overlays go onto `layer`.
fn screen(s: &State, t: &'static Tokens, cx: &mut Cx<State>, caption: Caption, layer: &mut Vec<El>) -> El {
    s.session.privacy.notice.drawn.set(false);
    // The composers this frame draws record themselves: a page drop lands only in one of them.
    // The web hit-test uses the rects from the frame that just finished, before this clear.
    #[cfg(target_arch = "wasm32")]
    s.publish_composer_drop_zones(cx);
    s.session.composer.attach.shown.borrow_mut().clear();
    // The HTML preview panes this frame draws record themselves; one not drawn closes.
    s.session.html_previews.shown_now.borrow_mut().clear();
    s.browser.embedded_now.borrow_mut().clear();
    s.zoom.apply(cx);
    pointer_look(t, cx);
    FLOATING.with(|f| f.set(0));
    ui::overlay::history::sync(s.overlays.depth());
    let size = cx.layout_size(ROOT);
    // A native thread window is narrower than a phone's limit by default, but has a mouse and a
    // keyboard: it takes the narrow pane's layout, where Enter sends. The page keeps React's rule.
    let native_thread = cfg!(not(target_arch = "wasm32")) && matches!(s.route, Route::ThreadWindow(_));
    let phone = !native_thread && size.is_some_and(|[w, _]| w <= PHONE_MAX_WIDTH);
    s.session.terms.phone.set(phone);
    let window = size.map_or((1280.0, 800.0), |[w, h]| (w, h));
    // The collapsed rail's hover panels and diff stat watches exist only on the desktop.
    s.rail.collapsed_drawn.set(!phone && !s.layout.record.rail_expanded);
    s.rail.window_height.set(window.1);
    // A rail chat drag tests the panes the last frame laid out.
    s.rail.drag.geometry.replace(std::rc::Rc::new(ui::workspace::drop_geometry(&s.session.workspace, cx)));
    s.rail.drag.still.set(cx.is_reduced_motion());
    ui::base::shimmer_text::sync_reduced_motion(cx.is_reduced_motion());
    // `pointer: coarse` from the pointer itself, not the width: a narrow window can still have a
    // mouse, and a wide tablet a finger (`Cx::touch_controls` reads the web's `(pointer: coarse)`
    // and the native primary pointer).
    ui::pointer::sync_coarse(cx.touch_controls());
    ui::overlay::mobile_sheet::sync_safe_area_bottom(cx.safe_area()[2]);
    // Whoever reads it answers for the keyboard: a browser then no longer moves the page so that the
    // field in use is seen. Only a sheet that stands on the keyboard does. Elsewhere it goes on.
    let writes = phone && WRITING_SHEETS.into_iter().any(|key| rune::memo::window_layout(key).is_some());
    cx.keyboard_shift(if writes { rune::KeyboardShift::Auto } else { rune::KeyboardShift::Enabled });
    ui::overlay::mobile_sheet::sync_keyboard(if writes { cx.keyboard_inset() } else { 0.0 });
    crate::crew::unseen::notes_sight(s, cx);
    s.session.chat.motion.observe(cx.is_reduced_motion());
    s.rail.drag.desktop.set(!phone);
    s.glass_sync(cx, phone);
    let t = ui::glass::tokens(t);
    // A switch of a Crew page, of first run's step, or between Crew and Code shows the new page
    // whole in this frame. Rune would cross-fade every element that joins or leaves.
    // A chat's own window never changes pages, and the slot belongs to the main window.
    let whole = !matches!(s.route, Route::ThreadWindow(_)) && ui::workspace::swapped("crew-place", crate::crew::page_swap::place(s));
    let at_once = |root: El| if whole { root.instant_changes() } else { root };
    let frame = || at_once(row().key(ROOT).w_full().h_full());
    let mut root = frame().fill(t.colors.background);
    if let Some(screen) = crate::first_run_view::screen(s, t, phone, layer) {
        // Onboarding's project step opens the new project modal over its screen.
        crate::rail_forms::build(s, t, phone, window.1, layer);
        crate::new_project_view::build_picker(s, t, phone, window.1, layer);
        // A sign-in from the agents step can ask for a browser or device-code step; like
        // React's `BrowserAuthDialogHost`, it draws above the accounts dialogs.
        crate::agent_auth::dialog(s, t, layer);
        // The setup fields (token, port, folders) have the text field menu too.
        ui::overlay::text_menu::build::<State>(t, layer);
        // `ComuConsentCardHost` mounts outside the router, so a consent stays answerable here.
        // No chat draws on this screen: every pending card goes to the corner.
        crate::consent_host::corner(s, t, phone, window, true, layer);
        // The update toast draws here too, so its Install has its confirm here as well.
        crate::updater_toast::confirm(s, t, layer);
        s.sync_card_pages(cx, true);
        toaster(s, t, phone, layer);
        return root.child(banded(screen, caption));
    }
    if let Route::ThreadWindow(id) = &s.route {
        let id = id.clone();
        let screen = crate::thread_window::screen(s, t, &id, phone, caption);
        // The chat's own overlays, as in the workspace: phone sheets (model, Add,
        // message actions), the selection's Add to context, and the staged-image viewer.
        // No rail sheet can open here, so `sheets` draws only the chat's.
        crate::phone::sheets(s, t, window, layer);
        crate::chat_view::layer(s, t, phone, layer);
        crate::chat_select::selection_layer(s, t, cx, phone, layer);
        crate::composer_attach::layer(s, t, window, layer);
        crate::composer_accounts::sign_in::dialog(s, t, layer);
        crate::agent_auth::dialog(s, t, layer);
        crate::link_open::menu(s, t, layer);
        // The thread's composer and other fields have the text field menu too.
        ui::overlay::text_menu::build::<State>(t, layer);
        s.sync_card_pages(cx, overlay_open(layer));
        toaster(s, t, phone, layer);
        // Its breadcrumb row is the window's titlebar, so no band goes above it.
        return if ui::glass::on() { glass_root(t).child(screen) } else { root.child(screen) };
    }
    if let Some(screen) = crate::offline_host_view::offline_screen(s, t, phone, layer) {
        crate::settings_view::build(s, t, phone, window, caption.titlebar, layer);
        // Settings opens here, and About's Install asks first.
        crate::updater_toast::confirm(s, t, layer);
        s.sync_card_pages(cx, true);
        toaster(s, t, phone, layer);
        return root.child(banded(screen, caption));
    }
    if let Route::NotFound(path) = &s.route {
        crate::consent_host::corner(s, t, phone, window, true, layer);
        s.sync_card_pages(cx, true);
        return root.child(banded(not_found(t, path), caption));
    }
    let glass_rail = !phone && glass_rail(s);
    if ui::glass::on() && !s.in_crew() {
        root = at_once(glass_root(t));
    } else if glass_rail {
        // The root fill would hide the desktop behind the sidebar. The shell row paints it.
        root = frame();
    }
    let root = if s.in_crew() {
        if phone {
            root.child(banded(crate::crew::phone_frame(s, t, window, layer), caption))
        } else {
            if !s.layout.record.rail_expanded {
                hide_traffic_lights(cx);
            }
            framed(s, root, caption, |caption| crate::crew::desktop_frame(s, t, window.0, caption, layer))
        }
    } else if phone {
        let main = if s.route == Route::Snapshots { crate::snapshots_view::page(s, t, true, 0.0) } else { crate::screen_swap::land_phone(s, workspace_main(s, t, layer)) };
        root.child(banded(crate::phone_header::frame(s, t, main, window.0), caption))
    } else {
        if !s.layout.record.rail_expanded {
            hide_traffic_lights(cx);
        }
        framed(s, root, caption, |caption| desktop_frame(s, t, cx, caption, glass_rail, layer))
    };
    if !s.in_crew() {
        crate::crew::code_layer(s, t, phone.then_some(window), layer);
    }
    crate::rail_menus::build(s, t, layer);
    crate::import_chats_view::build(s, t, phone, layer);
    crate::rail_forms::build(s, t, phone, window.1, layer);
    crate::worktrees_view::build(s, t, phone, layer);
    crate::phone::sheets(s, t, window, layer);
    crate::theme_picker::build(s, t, phone, layer);
    crate::host_switcher_view::build(s, t, phone, layer);
    crate::palette::build(s, t, phone, window, layer);
    // Under the full-window table and the link confirm, which a Markdown file asks for.
    crate::crew::viewer_layer(s, t, phone, window, layer);
    crate::chat_view::layer(s, t, phone, layer);
    crate::chat_select::selection_layer(s, t, cx, phone, layer);
    crate::composer_attach::layer(s, t, window, layer);
    crate::keys::build(s, t, window.1, layer);
    crate::term_menu::build(s, t, layer);
    ui::editor::layer(s, editors, editors_mut, t, layer);
    crate::tool_strip::menu(s, t, layer);
    crate::remote_access_popover_view::overlay(s, t, phone, window.1, layer);
    crate::remote_access_popover_open_view::add_computer_sheet(s, t, phone, layer);
    crate::term_close::build(s, t, phone, layer);
    crate::command_history::build(s, t, phone, window.1, layer);
    crate::git_view::dialogs(s, t, layer);
    crate::automations_view::dialogs(s, t, layer);
    crate::automation_editor_view::dialogs(s, t, layer);
    // Crew's app sheet, and the MCP dialogs while Settings is not the one drawing them.
    crate::crew::apps_layer(s, t, phone, window, layer);
    crate::settings_view::build(s, t, phone, window, caption.titlebar, layer);
    // "Set up remote access" draws over Settings, where its status card opens it.
    crate::remote_access_setup_view::dialog(s, t, phone, layer);
    // Settings About's Install asks first, so the confirm draws over Settings.
    crate::updater_toast::confirm(s, t, layer);
    // Above Project settings: a folder change saved there can come back busy.
    crate::project_busy::layer(s, t, layer);
    crate::saved_chat_view::layer(s, t, layer);
    crate::new_project_view::build_picker(s, t, phone, window.1, layer);
    crate::composer_accounts::sign_in::dialog(s, t, layer);
    crate::agent_auth::dialog(s, t, layer);
    crate::snapshots_view::dialogs(s, t, phone, layer);
    crate::ssh_view::dialogs(s, t, layer);
    crate::bug_report::build(s, t, phone, layer);
    crate::whats_new::build(s, t, layer);
    // After the What's New scrim, so a right-click on a release-note link is selectable.
    crate::link_open::menu(s, t, layer);
    s.browser_layer(t, layer);
    ui::canvas::view::unmount_confirms(s, |s: &State| &s.session.canvases, |s: &mut State| &mut s.session.canvases, t, layer);
    // After every dialog (the browser's file chooser included), so a right-clicked field's
    // menu draws above the dialog it sits in.
    ui::overlay::text_menu::build::<State>(t, layer);
    // An overlay on the layer covers the workspace (`useInterfaceOverlayOpen`), and so does a
    // modal the frame built (the phone drawer). Floating panels don't.
    let overlay = overlay_open(layer);
    s.sync_canvas_slots(cx, phone, overlay);
    s.sync_card_pages(cx, overlay);
    s.sync_browser_panes(cx, phone);
    // Above every overlay, under the toasts (`ComuConsentCardHost`, z-60).
    crate::consent_host::corner(s, t, phone, window, overlay, layer);
    crate::privacy_notice::build(s, t, phone, window.0, overlay, toast_corner(s, !phone), layer);
    // The open phone drawer is a modal in the frame, and a modal leaves what is outside it
    // inert: the toasts draw inside it while it is on top (`phone::drawer`).
    if !(phone && crate::phone::toasts_in_drawer(s)) {
        toaster(s, t, phone, layer);
    }
    root
}

/// The toasts, above every overlay. Like React's `<Toaster />`, which `App.tsx` mounts outside
/// the setup gate and the router, they draw over the first-run screens too.
fn toaster(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    // THIS device's "View only for now" line sits under the toasts.
    if let Some(banner) = crate::device_trust_changes_view::this_device_changes_banner(s, t) {
        layer.push(banner);
    }
    // The desktop collapses a stack into sonner's hover pile; the phone shell keeps it spread
    // (`expand={isMobileWebShell}`).
    layer.push(toaster_el(s, t, !phone));
}

fn toast_inset(s: &State, desktop: bool) -> [f32; 2] {
    let [right, bottom] = toast_corner(s, desktop);
    let notice = if s.session.privacy.notice.drawn.get() { rune::memo::layout_size(crate::privacy_notice::KEY) } else { None };
    [right, bottom + notice.map_or(0.0, |[_, h]| h + ui::overlay::toast::GAP)]
}

/// What a page keeps at the window's bottom edge: its own buttons, the tabs of a phone, or what
/// stands where a chat has its message box.
const PAGE_FEET: [&str; 6] = ["crew-hire-foot", "crew-edit-foot", "onboarding-foot", "crew-phone-tabs", "crew-apart-foot", "crew-skill-foot"];

/// What else a phone has at that edge, where the toasts are as wide as the window: the message boxes
/// that are not a composer's, and the buttons under an open sheet.
const PHONE_FEET: [&str; 10] = [
    "crew-group-composer",
    "crew-chat-waiting-box",
    "crew-look-foot",
    "crew-routine-foot",
    "crew-group-form-foot",
    "crew-idea-edit-foot",
    "crew-routine-panel-dialog/footer",
    "crew-rule-sheet-dialog/footer",
    "crew-app-sheet-dialog/footer",
    "git-commit-box",
];

/// The sheets one writes in whose button stays under the form, so also over a phone's keyboard.
const WRITING_SHEETS: [&str; 6] = [
    "crew-group-form-sheet",
    "crew-idea-edit-sheet",
    "crew-hire-sheet",
    "crew-look-sheet",
    "crew-routine-sheet",
    "crew-skill-sheet-sheet",
];

/// The corner toasts sit in, `[right, bottom]`: the desktop clears the tool strip. Both shells rise
/// above a composer docked under the stack ([`ui::overlay::toast::inset_clear_of`]) or the card that
/// stands in its place, and above the foot of a page ([`PAGE_FEET`]), a phone above its
/// [`PHONE_FEET`] and its terminal key bar (`--mobile-dock-height`) too, from last frame's layout.
/// The phone's drawer covers all of that, so the toasts in it keep the plain inset.
fn toast_corner(s: &State, desktop: bool) -> [f32; 2] {
    use ui::overlay::toast::{INSET, inset_clear_of};
    let Some(window) = rune::memo::layout_size("overlay-root") else { return [INSET, INSET] };
    let mut under: Vec<[f32; 4]> = PAGE_FEET.into_iter().filter_map(rune::memo::window_layout).collect();
    if !desktop {
        under.extend(PHONE_FEET.into_iter().filter_map(rune::memo::window_layout));
    }
    if desktop || s.session.privacy.notice.open || !crate::phone::toasts_in_drawer(s) {
        under.extend(s.session.composer.attach.shown.borrow().iter().filter_map(|host| rune::memo::window_layout(&format!("{}-tray", host.key()))));
        under.extend(crate::chat_docks::in_a_boxs_place(s).iter().filter_map(|key| rune::memo::window_layout(key)));
        if !desktop {
            under.extend(rune::memo::window_layout(crate::term_keys::BAR));
        }
    }
    let right = if desktop { INSET + ui::shell::TOOL_STRIP } else { INSET };
    inset_clear_of(window, right, &under)
}

/// The toasts' region, pinned to the bottom-right of what holds it ([`toast_inset`]). The
/// region is the one positioned element: nothing wraps it with an offset of its own. `collapse`
/// is the desktop's (the phone shell keeps its stack spread), so it also picks the desktop's
/// inset.
pub(crate) fn toaster_el(s: &State, t: &'static Tokens, collapse: bool) -> El {
    s.toasts
            .build_stacked_at(
                t,
                collapse,
                toast_inset(s, collapse),
                |id| {
                    Box::new(move |s: &mut State| {
                        s.forget_fs_reload(id);
                        s.dismiss_device_enrolled(id);
                        s.toasts.dismiss(id);
                    })
                },
                |id| {
                    Some(Box::new(move |s: &mut State| {
                        s.run_undo(id);
                        s.run_note_undo(id);
                        s.run_group_undo(id);
                        s.run_memory_undo(id);
                        s.run_known_undo(id);
                        s.run_skill_undo(id);
                        s.run_folder_undo(id);
                        s.run_projects_undo(id);
                        s.run_replaced_undo(id);
                        s.run_brain_undo(id);
                        s.run_group_not_sent(id);
                        s.run_refusal_toast(id);
                        s.run_bug_issue_toast(id);
                        s.fs_watch_action(id);
                        s.popout_toast_action(id);
                        s.run_copy_prompt_toast(id);
                        s.run_device_enrolled_revoke(id);
                        s.updater_toast_action(id);
                    }) as Box<dyn Fn(&mut State)>)
                },
                |id| {
                    Some(Box::new(move |s: &mut State| {
                        s.fs_watch_cancel(id);
                        s.dismiss_device_enrolled(id);
                        s.updater_toast_cancel(id);
                    }) as Box<dyn Fn(&mut State)>)
                },
            )
            .paint_order(1)
}

fn workspace(s: &mut State) -> &mut ui::workspace::Workspace {
    &mut s.session.workspace
}

fn editors(s: &State) -> &ui::editor::Editors {
    &s.session.editors
}

fn editors_mut(s: &mut State) -> &mut ui::editor::Editors {
    &mut s.session.editors
}

/// An editor tab's body: the code editor for its file, with an HTML file's preview.
fn editor_body(s: &State, t: &'static Tokens, tab: &model::workspace::Tab, phone: bool) -> Option<El> {
    let model::workspace::Tab::Editor { file_path, .. } = tab else {
        return None;
    };
    let html = move |s: &State, path: &str| s.html_preview_pane(t, path, phone);
    // Show in File Manager on the unsupported-file view: the explorer's reveal, offered only
    // while the active host is this machine.
    let reveal = crate::explorer_host::hooks(s).reveal;
    let host = ui::editor::PreviewHost {
        phone,
        diagrams: Some(crate::editor_diagrams::hooks(s)),
        on_link: Some(crate::markdown_links::editor_on_link()),
        reveal,
        full_width: s.settings.bool("markdownFullWidth"),
        on_full_width: Some(|s: &mut State, full| s.set_setting("markdownFullWidth", Value::Bool(full))),
        on_copy: Some(crate::chat_view::on_copy()),
        copied: Some(crate::chat_view::copied(s)),
        ..ui::editor::PreviewHost::new(&html)
    };
    ui::viewers::view(s, |s: &State| &s.session.viewers, |s: &mut State| &mut s.session.viewers, t, file_path, reveal)
        .or_else(|| ui::editor::view_with(s, editors, editors_mut, t, file_path, &host))
}

/// The macOS translucent sidebar is on, without Glass, which covers it. The window is
/// transparent; only this rail lets the desktop through.
fn glass_rail(s: &State) -> bool {
    cfg!(target_os = "macos") && !ui::glass::on() && s.look_value(crate::look::TRANSLUCENT_RAIL) == Value::Bool(true)
}

/// The window's ground under glass: the system's material, the theme's tint over it, and the wash
/// the rail, the tool strip and the gaps round the card share.
fn glass_root(t: &Tokens) -> El {
    // On macOS the material replaces its element's own fill, so the tint is a layer over it.
    let layer = |key: &'static str, fill: rune::Color| {
        el().key(key).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(fill).a11y_hidden()
    };
    let mut root = row().key(ROOT).w_full().h_full();
    if cfg!(target_os = "macos") && ui::glass::look().desktop {
        root = root.system_material(rune::SystemMaterial::Popover);
    }
    let [top, bottom] = ui::glass::wash(t);
    let wash = layer("glass-wash", rune::Color::TRANSPARENT).linear_gradient(180.0, [(0.0, top), (1.0, bottom)]);
    root.child(layer("glass-tint", ui::glass::window(t))).child(wash)
}

/// The desktop shell. `caption.width` is the caption buttons' width: the side panel's header ends
/// clear of them while it shows, else the main area's top row (`selectTopRowRoles`).
fn desktop_frame(
    s: &State,
    t: &'static Tokens,
    cx: &Cx<State>,
    caption: Caption,
    glass_rail: bool,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let glass = ui::glass::on();
    let (lights, caption) = (caption.lights, caption.width);
    let expanded = s.layout.record.rail_expanded;
    let side = s.layout.record.side_panel_visible && s.side_panel_tab().is_some();
    let mut parts = vec![rail(s, t, !expanded, cx.is_reduced_motion(), s.width(Edge::Rail) as f32, glass_rail, lights, layer)];
    // The rail's divider (`main`'s `border-l`). A Rune border takes no layout space and the
    // main area's fills would cover it, so the row keeps a 1 pt strip for it, as CSS does,
    // whichever screen the main area shows (workspace, snapshots, SSH, a quick chat).
    let mut shell_row = row()
        .key("shell-row")
        .grow(1.0)
        .h_full()
        .min_w(0.0);
    if !glass {
        shell_row = shell_row.pl(DIVIDER).border_sides([0.0, 0.0, 0.0, DIVIDER], t.colors.border);
    }
    if glass_rail {
        shell_row = shell_row.fill(t.colors.background);
    }
    let mut panes = vec![main_area(s, t, cx, if side { 0.0 } else { caption }, layer)];
    if side {
        panes.push(side_panel(s, t, caption, layer));
    }
    shell_row = if glass { shell_row.child(glass_card(t, panes)) } else { shell_row.children(panes) };
    parts.push(shell_row.child(crate::tool_strip::strip(s, t, caption > 0.0)));
    s.measure_panes(cx);
    parts
}

/// The workspace and side panel under glass: one rounded card on the window's ground. The clip is
/// a layer inside the card, so the card keeps its hairline.
fn glass_card(t: &Tokens, panes: Vec<El>) -> El {
    use ui::glass::{CARD_GAP, CARD_RADIUS};
    let inside = row().key("glass-card-clip").w_full().h_full().min_w(0.0).clip_rounded(CARD_RADIUS).children(panes);
    let card = row()
        .key("glass-card")
        .w_full()
        .h_full()
        .min_w(0.0)
        .radius(CARD_RADIUS)
        .fill(ui::glass::card(t))
        .child(inside);
    let card = ui::glass::lit(t, card);
    el().key("glass-card-gap").grow(1.0).h_full().min_w(0.0).py(CARD_GAP).child(card)
}

fn rail_toggle(t: &Tokens, expanded: bool) -> El {
    let glyph = if expanded {
        &i::PANEL_LEFT_COLLAPSE
    } else {
        &i::PANEL_LEFT_EXPAND
    };
    // The rail takes 200 ms both ways (`RAIL_WIDTH_MS`).
    let curve = ui::motion::panel_layout(t, true);
    shell::rail_button(t, glyph, RAIL_TOGGLE, 28.0, 14.0, false)
        .key("rail-toggle")
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.motion_curve(curve);
            s.layout_step(LayoutEvent::SetRailExpanded(json!(!expanded)))
        })
}

/// The main area's width before its first layout, so the first frame after Crew is already right.
fn main_width(s: &State, cx: &Cx<State>) -> f32 {
    let record = &s.layout.record;
    let window = cx.layout_size(ROOT).map_or(1280.0, |[w, _]| w);
    let rail = if record.rail_expanded { s.width(Edge::Rail) as f32 } else { COLLAPSED_RAIL };
    let side = if record.side_panel_visible && s.side_panel_tab().is_some() { s.width(Edge::SidePanel) as f32 } else { 0.0 };
    (window - rail - DIVIDER - side - shell::TOOL_STRIP).max(0.0)
}

/// A drag on a resizable edge: `sign` is +1 when moving right grows the part.
fn resize(edge: Edge, sign: f32) -> impl Fn(&mut State, &mut Drag, &mut Tx) + 'static {
    move |s: &mut State, d: &mut Drag, _tx: &mut Tx| match d.phase {
        Phase::Down => d.data = s.width(edge) as f32,
        Phase::Move => {
            let bounds = match edge {
                Edge::Rail => shell_layout::RAIL_WIDTH,
                Edge::SidePanel => shell_layout::SIDE_PANEL_WIDTH,
            };
            let width = f64::from(d.data + sign * d.dx).clamp(bounds.min, bounds.max);
            s.drag_width = Some((edge, width));
        }
        Phase::Up => {
            let width = s.drag_width.take().map(|(_, w)| w);
            if let Some(width) = width.filter(|_| !d.cancelled()) {
                let event = match edge {
                    Edge::Rail => LayoutEvent::SetRailWidth(json!(width)),
                    Edge::SidePanel => LayoutEvent::SetSidePanelWidth(json!(width)),
                };
                s.layout_step(event);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rail(
    s: &State,
    t: &'static Tokens,
    collapsed: bool,
    still: bool,
    width: f32,
    glass: bool,
    lights: f32,
    layer: &mut Vec<El>,
) -> El {
    let width = if collapsed { COLLAPSED_RAIL } else { width };
    let mut nav = col().key("shell-rail").role("navigation").label("Projects").w(width).h_full().clip_rounded(0.0);
    // Popover is the behind-window material this Rune pin draws. A 60% rail-ground tint keeps
    // the rows readable and the rail apart from the main area.
    nav = if glass {
        nav.system_material(rune::SystemMaterial::Popover).child(
            el().key("rail-tint").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.colors.rail_ground.alpha(0.6)).a11y_hidden(),
        )
    } else {
        nav.fill(ui::glass::pane(t.colors.rail_ground))
    };
    let mut nav = nav.child(crate::rail_view::body(s, t, collapsed, still, Some(rail_toggle(t, !collapsed)), lights, layer));
    if !collapsed {
        nav = nav.child(
            shell::resize_handle(t, "Resize projects rail")
                .key("rail-resize")
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .on_drag(resize(Edge::Rail, 1.0)),
        );
    }
    nav
}

pub(crate) fn new_tab_button(t: &Tokens) -> El {
    shell::rail_button(t, &i::PLUS, "New tab", 28.0, 14.0, false).key("new-tab")
}

/// The app's own name for a tab, where it has one.
pub(crate) fn tab_title(s: &State, tab: &model::workspace::Tab) -> Option<String> {
    crate::terminal_view::tab_title(s, tab)
        .or_else(|| crate::chat_view::tab_title(s, tab))
        .or_else(|| s.browser_tab_title(tab))
        .or_else(|| crate::crew::code_tabs::title(s, tab))
}

/// The mark before a chat's tab: the crew member it belongs to, else its agent. A Crew group's
/// tab has its faces, and an About page's its teammate's.
pub(crate) fn tab_glyph(s: &State, t: &'static Tokens, tab: &model::workspace::Tab) -> Option<El> {
    let model::workspace::Tab::AgentChat { session_id, .. } = tab else {
        return crate::crew::code_tabs::glyph(s, t, tab);
    };
    if let Some(face) = crate::crew::member_face(s, session_id, 16.0) {
        return Some(face);
    }
    let data = crate::agent_icons::chat_data(s, session_id);
    Some(crate::agent_icons::view(s, t, &data, 14.0))
}

/// A chat tab's trailing status (`useAgentChatStatusSignals`): the host's `chat_activity`
/// state, with Needs you read from the shared `chatNeedsYou` (the tab is open, so this
/// client's own session counts), so the tab, the rail and the phone pill always agree.
pub(crate) fn workspace_chat_tab(s: &State, session_id: &str) -> ui::workspace::ChatTab {
    use model::chat_activity::LiveState;
    use ui::workspace::ChatTabStatus;

    let session = s.session.chat.acp.sessions.get(session_id);
    let status = match s.chat_live_state(session_id) {
        LiveState::NeedsYou => ChatTabStatus::NeedsYou,
        LiveState::Running => ChatTabStatus::Working,
        LiveState::Done => ChatTabStatus::NewActivity,
        LiveState::Idle => ChatTabStatus::Idle,
    };
    // Only this client's own session dims the tab (`session?.status === 'closed'`).
    let closed = session.is_some_and(|session| session.status == model::acp::types::SessionStatus::Closed);
    // The live edge follows the turn alone (`alive={showWorking}`), not the slot's priority.
    let busy = s.chat_turn_busy(session_id);
    ui::workspace::ChatTab { status, busy, closed }
}

fn main_area(
    s: &State,
    t: &'static Tokens,
    cx: &Cx<State>,
    caption: f32,
    layer: &mut Vec<El>,
) -> El {
    if s.route == Route::Snapshots {
        return crate::snapshots_view::page(s, t, false, caption);
    }
    if s.ssh.model.workspace_open && s.ssh_available() {
        return crate::ssh_view::workspace(s, t, caption);
    }
    // The rail keeps its own toggle in its header, collapsed or not, so it never moves.
    let start: Vec<El> = Vec::new();
    let main = col()
        .key("shell-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0);
    // A project switch swaps the main area whole (another project's tabs or its launcher): that
    // commit lands at once instead of cross-fading the two projects.
    let shown = s.active_project().map_or("", |p| p.id.as_str()).to_owned();
    let main = if ui::workspace::swapped("shell-main", shown) { main.instant_changes() } else { main };
    let width = cx.layout_size("shell-main").map_or_else(|| main_width(s, cx), |[w, _]| w);
    if s.new_chat.quick.is_some() {
        let named = || start.into_iter().chain(crate::crew::code_tabs::view_name(s, t)).collect();
        let top = crate::crew::apart_over_code(s, t, caption)
            .unwrap_or_else(|| shell::top_row(t, named(), shell::controls_inset(caption).into_iter().collect()));
        return main
            .child(top)
            .child(crate::crew::code_tabs::over_panes(s, t, width, layer).unwrap_or_else(|| quick_main(s, t, false)));
    }
    let shown = s.active_project().filter(|p| s.session.workspace.project() == Some(p.id.as_str()));
    if let Some(project) = shown {
        let (id, name) = (project.id.clone(), project.name.clone());
        let (launcher_id, launcher_name) = (id.clone(), name.clone());
        let empty = move || crate::composer_view::launcher(s, t, &id, &name);
        let launcher = move || crate::composer_view::launcher(s, t, &launcher_id, &launcher_name);
        let leading = start
            .into_iter()
            .map(|toggle| row().pl(8.0).pr(4.0).h_full().items_center().child(toggle))
            .collect();
        let menus = std::cell::RefCell::new(Vec::new());
        let tab = |tab: &model::workspace::Tab| {
            crate::terminal_view::tab_body(s, t, tab, false)
                .or_else(|| crate::git_history_view::tab_body(s, t, tab, &mut menus.borrow_mut()))
                .or_else(|| crate::chat_view::tab_body(s, t, tab, ui::composer::view::Place::Chat))
                .or_else(|| crate::git_diff::tab_body(s, t, tab))
                .or_else(|| crate::git_view::tab_body(s, t, tab, &mut menus.borrow_mut()))
                .or_else(|| crate::github_item_view::tab_body(s, t, tab, false, &mut menus.borrow_mut()))
                .or_else(|| editor_body(s, t, tab, false))
                .or_else(|| crate::automations_view::tab_body(s, t, tab, false, &mut menus.borrow_mut()))
                .or_else(|| s.canvas_tab_body(t, tab, false))
                .or_else(|| s.browser_tab_body(t, tab, false, &mut menus.borrow_mut()))
                .or_else(|| crate::crew::code_tabs::body(s, t, cx, tab, width, &mut menus.borrow_mut()))
        };
        let slots = ui::workspace::Slots {
            leading,
            empty: &empty,
            launcher: &launcher,
            new_tab: s.new_tab_spec(),
            tab: &tab,
            title: &|tab: &model::workspace::Tab| tab_title(s, tab),
            badge: &|tab: &model::workspace::Tab| match tab {
                model::workspace::Tab::Git { cwd, .. } => model::git::changed_file_count(&s.session.git.cache, cwd),
                _ => 0,
            },
            glyph: &|tab: &model::workspace::Tab| tab_glyph(s, t, tab),
            chat_tab: &|tab: &model::workspace::Tab| match tab {
                model::workspace::Tab::AgentChat { session_id, .. } => workspace_chat_tab(s, session_id),
                _ => crate::crew::group_tab::marks(s, tab),
            },
            browser_tab: &|tab: &model::workspace::Tab| s.browser_tab_mark(tab),
            editor_busy: &|path: &str| {
                s.session.editors.docs.docs.get(path).is_some_and(|doc| doc.saving.is_some() || doc.load == model::editor::Load::Loading)
            },
            editor_slot: &|path: &str| s.session.editors.editor_slot(path),
            // Rune removes a terminal tab before its kill goes on the wire, so it has no
            // close-in-flight row to guard yet.
            terminal_closing: &|_| false,
            reload_blocked: &|session: &str| s.session.chat.acp.reload_blocked_reason(session).map(str::to_owned),
            can_fork: &|session: &str| s.fork_support(session).is_some(),
            pop_out: crate::thread_window::supported(),
            dark: true,
            caption,
        };
        let view = ui::workspace::view(&s.session.workspace, workspace, t, cx, slots, layer);
        layer.extend(menus.into_inner());
        return main.child(view);
    }
    col()
        .key("shell-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(shell::top_row(
            t,
            start,
            std::iter::once(new_tab_button(t).on_press(|s: &mut State| s.open_new_chat(None, None, "menu")))
                .chain(shell::controls_inset(caption))
                .collect(),
        ))
        .child(
            col()
                .key("workspace-main")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .center()
                .child(main_body(s, t))
                .children(crate::project_switch_view::indicator(s, t)),
        )
}

/// The web client's `NotFound` page, which replaces the whole shell.
fn not_found(t: &'static Tokens, path: &str) -> El {
    col()
        .key("not-found")
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .child(
            text("404")
                .font(mono(60.0, 700.0, 60.0))
                .color(t.colors.primary)
                .role("heading")
                .mb(16.0),
        )
        .child(
            text("Page not found")
                .font(sans(20.0, 400.0, 28.0))
                .color(t.colors.foreground)
                .mb(8.0),
        )
        .child(
            text(path.to_owned())
                .font(MONO_SM)
                .color(t.colors.muted_foreground)
                .mb(24.0),
        )
        .child(
            ui::Button::new("Return to Workspace")
                .size(ui::ButtonSize::Sm)
                .build(t)
                .key("return-to-workspace")
                .on_press(|s: &mut State| s.route = Route::Workspace),
        )
}

/// The main area's content: the launcher greeting for the active project, or what stands in
/// for it while the link is not up.
fn main_body(s: &State, t: &'static Tokens) -> El {
    let note = |line: String| {
        text(line)
            .font(TEXT_SM)
            .color(t.colors.muted_foreground)
    };
    if let Some(project) = s.active_project() {
        return crate::composer_view::launcher(s, t, &project.id, &project.name);
    }
    match &s.session.status {
        Status::Halted { code, message } => note(format!(
            "The server refused this client ({code}): {message}"
        )),
        _ if s.session.server.is_empty() => note("No server: set TROUPE_SERVER_URL".to_owned()),
        Status::Live if s.session.projects.store.is_loaded => note("No projects yet".to_owned()),
        Status::Reconnecting { .. } => note(format!("Reconnecting to {}", s.session.server)),
        Status::HostOffline => note("Host offline".to_owned()),
        _ => note(format!("Connecting to {}", s.session.server)),
    }
}

fn side_panel(s: &State, t: &'static Tokens, caption: f32, layer: &mut Vec<El>) -> El {
    let tab = s.side_panel_tab().unwrap_or_default();
    let curve = ui::motion::panel_layout(t, false);
    let close = shell::rail_button(t, &i::X, "Close panel", 28.0, 13.0, false)
        .key("close-panel")
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.motion_curve(curve);
            s.layout_step(LayoutEvent::SetSidePanelVisible(json!(false)));
        });
    let (mut actions, badge, body) = match tab {
        Tab::Explorer => {
            let actions = ui::explorer::header_actions(s, explorer_host::get, explorer_host::lens, t, layer);
            ui::explorer::layer(s, explorer_host::get, explorer_host::lens, t, explorer_host::hooks(s), layer);
            (actions, None, ui::explorer::view(s, explorer_host::get, explorer_host::lens, t, explorer_host::hooks(s)))
        }
        Tab::Changes => (crate::git_view::header_actions(s, t, layer), None, crate::git_view::changes_panel(s, t, false)),
        Tab::Github => (Vec::new(), None, crate::github_view::panel(s, t, false, layer)),
        Tab::Notes => {
            let chat = s.notes_chat();
            // `NotesPanel`'s header badge: the shown chat's note count, above zero only.
            let count = chat.as_deref().map_or(0, |chat| s.notes_of(chat).len()) as u64;
            let badge = (count > 0).then(|| {
                ui::base::CountBadge::new(count)
                    .max(99)
                    .text_size(12.0)
                    .neutral()
                    .build(t)
                    .h(16.0)
                    .min_w(16.0)
                    .key("notes-panel-count")
            });
            (Vec::new(), badge, crate::notes_view::panel(s, t, chat.as_deref(), false))
        }
    };
    actions.push(close);
    actions.extend(shell::controls_inset(caption));
    // Switching side panel views swaps its header and body whole, as a tab switch does.
    let panel = col();
    let panel = if ui::workspace::swapped("side-panel", tab.label().to_string()) { panel.instant_changes() } else { panel };
    let (enter, exit) = ui::motion::panel(t);
    panel
        .key("side-panel")
        .transition(rune::Transition::opacity())
        .transition_motion(enter, exit)
        .role("complementary")
        .label("Side panel")
        .w(s.width(Edge::SidePanel) as f32)
        .h_full()
        .border_sides([0.0, 0.0, 0.0, 1.0], ui::glass::line(t, t.colors.border))
        .child(shell::panel_header_badge(t, tab.label(), badge, actions))
        .child(body.transition(rune::Transition::none()))
        .child(
            shell::resize_handle(t, "Resize side panel")
                .key("side-panel-resize")
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .on_drag(resize(Edge::SidePanel, -1.0)),
        )
}

/// The quick chat view (`QuickChatMain`): the launcher of a new quick chat, or the quick chat
/// it started.
fn quick_main(s: &State, t: &'static Tokens, phone: bool) -> El {
    let main = col().key("quick-chat-main").grow(1.0).w_full().min_h(0.0);
    if let Some(tab) = s.quick_chat_tab() {
        let place = if phone { ui::composer::view::Place::Phone } else { ui::composer::view::Place::Chat };
        return main.children(crate::chat_view::tab_body(s, t, &tab, place));
    }
    if phone {
        main.child(crate::composer_view::launcher_phone(s, t, crate::new_chat::QUICK, ""))
    } else {
        main.child(crate::composer_view::launcher(s, t, crate::new_chat::QUICK, ""))
    }
}

/// The phone launcher over the active pane's tab (New chat), with its close control.
fn phone_launcher_overlay(s: &State, t: &'static Tokens, project: &model::projects::Project) -> El {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    let close = ui::mobile::icon_button(t, &theme::icons::X, "Close agent launcher")
        .key(format!("agent-launcher-close-{pane}"))
        .pin(None, Some(8.0), Some(8.0), None)
        .on_press(|s: &mut State| {
            // As Escape does: the Sends the launcher left waiting go with it.
            s.hide_workspace_launcher();
        });
    col()
        .key(ui::workspace::launcher_key(&pane))
        .role("dialog")
        .label("Agent launcher")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(crate::composer_view::launcher_phone(s, t, &project.id, &project.name))
        .child(close)
}

/// The main area under the phone header.
/// The phone's main area shows the active pane's chat when its active tab is one (a chat the
/// launcher just started, say); otherwise the launcher.
fn active_chat_tab(s: &State) -> Option<&model::workspace::Tab> {
    active_phone_tab(s).filter(|tab| matches!(tab, model::workspace::Tab::AgentChat { .. }))
}

/// The chat the active pane shows: where a file dropped on the web page attaches.
pub(crate) fn active_chat_session(s: &State) -> Option<String> {
    match active_chat_tab(s)? {
        model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
        _ => None,
    }
}

/// The visible project's active pane's active tab.
pub(crate) fn active_phone_tab(s: &State) -> Option<&model::workspace::Tab> {
    s.session.workspace.ready.then_some(())?;
    if s.session.workspace.project() != s.active_project().map(|p| p.id.as_str()) {
        return None;
    }
    let pane = &s.session.workspace.tree().active_pane_id;
    let leaf = model::workspace::leaves(s.session.workspace.root()).into_iter().find(|l| &l.id == pane)?;
    leaf.tabs
        .iter()
        .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
}

fn workspace_main(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    if let Some(page) = crate::crew::code_tabs::phone(s, t, layer) {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(page);
    }
    if s.new_chat.quick.is_some() {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(quick_main(s, t, true));
    }
    if let Some(project) = s.active_project()
        && s.session.workspace.launcher_pane().is_some_and(|pane| *pane == s.session.workspace.tree().active_pane_id)
        && active_phone_tab(s).is_some()
    {
        return col()
            .key("workspace-main")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(phone_launcher_overlay(s, t, project));
    }
    // An issue or PR the GitHub sheet opened.
    if let Some(tab @ model::workspace::Tab::GithubItem { .. }) = active_phone_tab(s)
        && let Some(body) = crate::github_item_view::tab_body(s, t, tab, true, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Terminal { terminal_id, .. }) = active_phone_tab(s)
        && let Some(body) = crate::terminal_view::tab_body(s, t, tab, true)
    {
        // `MobileChatShell`: the key bar shows under a terminal this client runs.
        let mut main = col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
        if s.session.terms.sessions.get(terminal_id).is_some() {
            main = main.child(crate::term_keys::bar(s, t, terminal_id));
        }
        return main;
    }
    // A file the Files sheet opened.
    if let Some(tab @ model::workspace::Tab::Editor { .. }) = active_phone_tab(s)
        && let Some(body) = editor_body(s, t, tab, true)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Automations { .. }) = active_phone_tab(s)
        && let Some(body) = crate::automations_view::tab_body(s, t, tab, true, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Canvas { .. }) = active_phone_tab(s)
        && let Some(body) = s.canvas_tab_body(t, tab, true)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Browser { .. }) = active_phone_tab(s)
        && let Some(body) = s.browser_tab_body(t, tab, true, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    // The drawer's Git history button opens the phone list. A file opened from a
    // desktop history tab is the commit diff.
    if let Some((id, cwd)) = active_phone_tab(s).and_then(|tab| match tab {
        model::workspace::Tab::GitHistory { id, cwd } => Some((id.clone(), cwd.clone())),
        _ => None,
    }) {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(crate::git_history_phone::body(s, t, &id, &cwd));
    }
    if let Some(tab @ model::workspace::Tab::CommitDiff { .. }) = active_phone_tab(s)
        && let Some(body) = crate::git_history_view::tab_body(s, t, tab, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab) = active_chat_tab(s) {
        let body = crate::chat_view::tab_body(s, t, tab, ui::composer::view::Place::Phone);
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).children(body);
    }
    if let Some(project) = s.active_project() {
        return col()
            .key("workspace-main")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(crate::composer_view::launcher_phone(s, t, &project.id, &project.name))
            .children(crate::project_switch_view::indicator(s, t));
    }
    col().key("workspace-main").grow(1.0).w_full().min_h(0.0).center().child(main_body(s, t))
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
