//! The desktop app's What's New modal (`use-whats-new.ts`, `WhatsNewModal.tsx`): once per
//! launch compare the running build with the version this install last recorded, fetch the
//! GitHub release notes through the host, mark the version seen even when that fetch fails,
//! and show the notes once.

use std::sync::{Arc, OnceLock};

use rune::{El, col, icon, row, text};
use serde::Deserialize;
use theme::Tokens;
use ui::markdown::Hooks;
use ui::overlay::{Dialog, DialogKind};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

pub const MODAL: &str = "whats-new-modal";

/// The install-local `whats-new.json` adapter. `read` answers the recorded version; `write`
/// records one. The desktop shell supplies closures over its data file; the web client never
/// does, as the React hook is desktop-only.
#[derive(Clone)]
pub struct Store {
    pub read: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub write: Arc<dyn Fn(String) + Send + Sync>,
}

static STORE: OnceLock<Store> = OnceLock::new();

/// Sets the install-local store; call before the app runs.
pub fn set_store(store: Store) {
    let _ = STORE.set(store);
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub version: String,
    pub notes: Option<String>,
    pub html_url: Option<String>,
}

#[derive(Default)]
pub struct WhatsNewUi {
    started: bool,
    asked: bool,
    pub modal: Option<ReleaseNotes>,
}

impl State {
    /// The launch check. A fresh install records silently; an update asks the host for the
    /// release by `v{version}`.
    pub(crate) fn whats_new_start(&mut self) {
        if cfg!(target_arch = "wasm32") || self.whats_new.started {
            return;
        }
        // Setup runs before the link: without a host there is no release record to show, so
        // the check waits for `connect` rather than consuming its one launch.
        if self.host.is_none() {
            return;
        }
        self.whats_new.started = true;
        let Some(store) = STORE.get() else { return };
        let current = crate::settings_about::build_version().to_owned();
        let last = (store.read)();
        match model::whats_new::start(&current, last.as_deref()) {
            model::whats_new::Start::Fresh => (store.write)(current),
            model::whats_new::Start::SameOrOlder => {}
            model::whats_new::Start::Updated => {
                self.whats_new.asked = true;
                let version = model::whats_new::normalize_version(&current);
                log::info!("[whats-new] updated to {version}; fetching release notes");
                self.host.as_mut().expect("checked above").fetch(
                    format!("/host/release-notes/{version}"),
                    crate::host::Fetch::ReleaseNotes,
                );
            }
        }
    }

    /// The host answered. Persist the version before opening anything, exactly as the React
    /// hook does, so a network or release-shape failure never re-shows the modal each launch.
    pub(crate) fn whats_new_fetched(
        &mut self,
        result: Result<serde_json::Value, client::http::HttpError>,
    ) {
        if !self.whats_new.asked {
            return;
        }
        self.whats_new.asked = false;
        let current = crate::settings_about::build_version().to_owned();
        if let Some(store) = STORE.get() {
            (store.write)(current);
        }
        let notes = result
            .ok()
            .and_then(|value| serde_json::from_value::<Option<ReleaseNotes>>(value).ok())
            .flatten();
        if let Some(notes) = notes {
            log::info!("[whats-new] showing release notes for {}", notes.version);
            self.whats_new.modal = Some(notes);
            self.overlays.open(MODAL);
        } else {
            log::info!("[whats-new] no release notes resolved for this version");
        }
    }

    fn whats_new_close(&mut self) {
        self.whats_new.modal = None;
        self.close(MODAL);
    }
}

/// The modal above the shell. Its notes use chat Markdown; web links use the app-wide
/// external-link confirm.
pub(crate) fn build(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(notes) = s.whats_new.modal.clone() else {
        return;
    };
    let c = &t.colors;
    let sparkles = theme::icons::named("Sparkles").expect("bundled icon");
    let external = theme::icons::named("ExternalLink").expect("bundled icon");
    let heading = row()
        .key("version")
        .w_full()
        .items_end()
        .gap(8.0)
        .child(
            text("Updated to version")
                .font(sans(12.0, 500.0, 16.0))
                .color(c.muted_foreground),
        )
        .child(
            text(notes.version.clone())
                .font(sans(14.0, 600.0, 20.0))
                .color(c.foreground),
        );
    let hooks = Hooks {
        on_link: std::rc::Rc::new(|s: &mut State, target, _tx| {
            if let ui::markdown::LinkTarget::Url(url) = target {
                s.request_link_open(&url);
            }
        }),
        ..Hooks::default()
    };
    let notes_body = if let Some(markdown) = notes.notes.clone().filter(|n| !n.trim().is_empty()) {
        col()
            .key("notes-scroll")
            .w_full()
            .max_h(320.0)
            .child(ui::markdown::prose(t, "notes", &markdown, false, &hooks))
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
    } else {
        col().key("notes-empty").w_full().child(
            text("Release notes aren't available for this version.")
                .font(sans(12.0, 400.0, 18.0))
                .color(c.muted_foreground)
                .wrap(),
        )
    };
    let mut footer = Vec::new();
    if let Some(url) = notes
        .html_url
        .clone()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
    {
        footer.push(
            Button::new("View on GitHub")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .icon(external)
                .build(t)
                .key("view-on-github")
                .on_press(move |s: &mut State| s.request_link_open(&url)),
        );
    }
    footer.push(
        Button::new("Got it")
            .size(ButtonSize::Sm)
            .build(t)
            .key("got-it")
            .on_press(|s: &mut State| s.whats_new_close()),
    );
    let title_mark = row()
        .key("mark")
        .size(20.0, 20.0)
        .radius(4.0)
        .fill(c.primary.alpha(0.1))
        .center()
        .a11y_hidden()
        .child(icon(sparkles, 12.0).color(c.primary));
    let body = col()
        .key("whats-new-body")
        .w_full()
        .gap(16.0)
        .items_stretch()
        .child(title_mark)
        .child(heading)
        .child(
            col()
                .key("release-notes")
                .w_full()
                .gap(6.0)
                .child(
                    text("Release Notes")
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(notes_body),
        );
    let mut dialog = Dialog::new(MODAL, "What's New")
        .kind(DialogKind::Alert)
        .width(500.0)
        .child(body)
        .open(s.overlays.is_open(MODAL))
        .on_close(|s: &mut State| s.whats_new_close());
    for button in footer {
        dialog = dialog.footer(button);
    }
    dialog.build(t, layer);
}

#[cfg(test)]
#[path = "whats_new_tests.rs"]
mod tests;
