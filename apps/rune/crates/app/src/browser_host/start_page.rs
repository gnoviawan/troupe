//! The empty browser tab's start page (`BrowserStartPage`): an opener field,
//! detected loopback development servers, recent pages, and shortcuts.

use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use model::browser::{format_recent_age, split_display_url};
use rune::{El, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;
use ui::type_::{TEXT_BASE, TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_SEMIBOLD, sans};

use super::now_u64;
use crate::State;

impl State {
    /// Renders the empty tab's start page.
    pub(super) fn browser_start_page(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> El {
        let c = &t.colors;
        let rt = self.browser.panes.get(tab_id);
        let edit = rt.map(|r| r.start_edit.clone()).unwrap_or_default();
        let field_id = tab_id.to_owned();
        let submit_id = tab_id.to_owned();
        let input = text_input(&edit, if ui::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
            .single_line()
            .align_y(rune::Align::Center)
            .key(format!("browser-start-input-{tab_id}"))
            .role("textbox")
            .label("Open URL or localhost port")
            .placeholder(
                "Enter a URL or localhost port…".to_owned(),
                c.muted_foreground,
            )
            .color(c.foreground)
            .w_full()
            .h(if phone { 44.0 } else { 36.0 })
            .px(12.0)
            .radius(8.0)
            .fill(c.secondary.alpha(0.55))
            .on_submit(move |s: &mut State, _tx: &mut Tx| {
                let raw = s
                    .browser
                    .panes
                    .get(&submit_id)
                    .map(|r| r.start_edit.text.clone())
                    .unwrap_or_default();
                s.browser_navigate(&submit_id, &raw);
            })
            .on_edit_menu(move |s: &mut State| {
                s.ensure_browser_tab(&field_id);
                let rt = s.browser.panes.get_mut(&field_id).expect("browser pane");
                &mut rt.start_edit
            });

        let mut sections = col().w_full().gap(if phone { 18.0 } else { 14.0 });
        if !self.browser.local_servers.is_empty() {
            let mut list = col().w_full().gap(6.0).child(
                text("Detected local servers")
                    .font(TEXT_XS_SEMIBOLD)
                    .color(c.muted_foreground),
            );
            for server in self.browser.local_servers.iter().take(8) {
                let url = server.url.clone();
                let row_id = tab_id.to_owned();
                list = list.child(
                    row()
                        .key(format!("browser-start-server-{}-{tab_id}", server.port))
                        .role("button")
                        .label(format!("Open {}", server.label))
                        .w_full()
                        .h(if phone { 44.0 } else { 32.0 })
                        .px(10.0)
                        .gap(8.0)
                        .items_center()
                        .radius(8.0)
                        .fill(c.card)
                        .hover(c.foreground.alpha(0.03))
                        .press(c.foreground.alpha(0.06))
                        .child(icon(&i::GLOBE, 13.0).color(c.primary))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(server.label.clone())
                                        .font(TEXT_XS_MEDIUM)
                                        .color(c.foreground),
                                )
                                .child(
                                    text(server.url.clone())
                                        .font(TEXT_XS)
                                        .color(c.muted_foreground),
                                ),
                        )
                        .child(icon(&i::ARROW_RIGHT, 12.0).color(c.muted_foreground))
                        .on_press(move |s: &mut State| s.browser_navigate(&row_id, &url)),
                );
            }
            sections = sections.child(list);
        }

        let recent = &self.browser.session.recent_urls;
        if !recent.is_empty() {
            let clear_id = tab_id.to_owned();
            let header = row()
                .w_full()
                .items_center()
                .child(
                    text("Recent pages")
                        .font(TEXT_XS_SEMIBOLD)
                        .color(c.muted_foreground),
                )
                .child(rune::el().grow(1.0))
                .child(
                    ui::Button::new("Clear")
                        .variant(ui::ButtonVariant::Ghost)
                        .size(ui::ButtonSize::Xs)
                        .ink(c.muted_foreground)
                        .build(t)
                        .key(format!("browser-start-clear-{tab_id}"))
                        .label("Clear recent pages")
                        .on_press(move |s: &mut State| {
                            let _ = &clear_id;
                            model::browser::step_session(
                                &mut s.browser.session,
                                model::browser::SessionEvent::ClearRecentUrls,
                                now_u64(),
                            );
                        }),
                );
            let mut list = col().w_full().gap(4.0).child(header);
            for entry in recent.iter().take(8) {
                let url = entry.url.clone();
                let row_id = tab_id.to_owned();
                let title = split_display_url(&entry.url)
                    .map(|p| {
                        format!(
                            "{}{}",
                            p.host,
                            if p.path == "/" { "" } else { p.path.as_str() }
                        )
                    })
                    .unwrap_or_else(|| entry.url.clone());
                list = list.child(
                    row()
                        .key(format!(
                            "browser-start-recent-{}-{tab_id}",
                            entry.visited_at
                        ))
                        .role("button")
                        .label(format!("Open {}", entry.url))
                        .w_full()
                        .min_h(if phone { 44.0 } else { 30.0 })
                        .px(8.0)
                        .gap(8.0)
                        .items_center()
                        .radius(8.0)
                        .hover(c.foreground.alpha(0.03))
                        .press(c.foreground.alpha(0.06))
                        .child(icon(&i::GLOBE, 12.0).color(c.muted_foreground))
                        .child(
                            text(title)
                                .font(TEXT_XS)
                                .color(c.foreground)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(format_recent_age(now_u64(), entry.visited_at))
                                .font(TEXT_XS)
                                .color(c.muted_foreground),
                        )
                        .on_press(move |s: &mut State| s.browser_navigate(&row_id, &url)),
                );
            }
            sections = sections.child(list);
        }

        let shortcuts = text(format!(
            "{}+L focus address bar · {}+R reload · {}+W close tab",
            if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
                "⌘"
            } else {
                "Ctrl"
            },
            if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
                "⌘"
            } else {
                "Ctrl"
            },
            if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
                "⌘"
            } else {
                "Ctrl"
            },
        ))
        .font(TEXT_XS)
        .color(c.muted_foreground)
        .wrap();

        col()
            .key(format!("browser-start-page-{tab_id}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(
                col()
                    .w_full()
                    .max_w(if phone { 560.0 } else { 640.0 })
                    .padding(if phone { 20.0 } else { 28.0 })
                    .gap(if phone { 18.0 } else { 16.0 })
                    // The page's prose wraps to the pane: a side panel opening narrows it.
                    .child(text("Open a local server or URL").font(sans(if phone { 19.0 } else { 22.0 }, 600.0, 28.0)).color(c.foreground).wrap())
                    .child(
                        text("Type a full address, a bare host, or a localhost port. Troupe detects common development servers on this machine.")
                            .font(TEXT_SM)
                            .color(c.muted_foreground)
                            .wrap(),
                    )
                    .child(input)
                    .child(sections)
                    .child(shortcuts),
            )
            .thin_bar(t)
    }
}
