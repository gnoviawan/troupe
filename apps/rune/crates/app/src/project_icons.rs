//! Project logos (`useProjectIcon` and `ProjectIcon`). The host's shared resolver
//! (`POST /project/icon`) reads well-known icon files in the project, then a favicon derived
//! from its git remote. A hit lands in the project's `icon` field (persisted with the project
//! prefs, so it shows at once on the next start) as `{dataUri, mime, source, fetchedAt}`;
//! a resolved miss stores `null`, which draws the letter badge.
//!
//! Two clocks bound re-resolution, as in the renderer: an icon fresher than [`STALE_MS`] is
//! kept, and a project tried in the last [`STALE_MS`] for the same path is not tried again,
//! so a miss cannot loop. A custom icon (`source: "custom"`, uploaded in Project settings and
//! shared through `project_custom_icons`) is never resolved over.
//!
//! The tile is `.project-avatar`: a fixed square with 4 px corners. An image (custom or
//! resolved) covers it on the neutral `muted` surface, never the project colour, so
//! transparent corners stay quiet; the 0.5 px inset ring is drawn over it, all clipped once by
//! the rounded tile. Without one, `ui::shell::project_badge` draws the monogram.

use std::collections::HashMap;

use client::http::{HttpError, HttpRequest, Method};
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, Project, ProjectUpdates};
use rune::{El, SurfaceFit, el};
use serde_json::{Value, json};
use theme::Tokens;

use crate::host::Fetch;
use crate::project_custom_icons::CustomIcons;
use crate::{State, ids};

/// How long an icon, or a failed try, stands before the project is resolved again.
const STALE_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// The last resolve sent per project id: when, and for which path.
#[derive(Default)]
pub struct Attempts(HashMap<String, (f64, String)>);

impl Attempts {
    /// Forget the project's last try, so it is resolved on the next tick (a custom icon was
    /// removed).
    pub fn forget(&mut self, project_id: &str) {
        self.0.remove(project_id);
    }
}

/// The stored icon's `data:` URI, when there is one.
pub fn data_uri(project: &Project) -> Option<&str> {
    project.client.icon.as_ref()?.get("dataUri")?.as_str()
}

fn fetched_at(project: &Project) -> Option<f64> {
    project.client.icon.as_ref()?.get("fetchedAt")?.as_f64()
}

/// The projects to resolve now, with their paths; records each as tried at `now`. A project
/// with a custom icon, stored or on its shared key (`custom`), is never resolved.
pub fn due(projects: &[Project], attempts: &mut Attempts, custom: &CustomIcons, now: f64) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for project in projects {
        let Some(path) = project.path.as_deref().filter(|p| !p.is_empty()) else {
            continue;
        };
        if crate::project_custom_icons::is_custom(project) || custom.has(&project.id) {
            continue;
        }
        let tried = attempts.0.get(&project.id).is_some_and(|(at, p)| p == path && now - at < STALE_MS);
        let fresh = fetched_at(project).is_some_and(|at| now - at < STALE_MS);
        if tried || fresh {
            continue;
        }
        attempts.0.insert(project.id.clone(), (now, path.to_owned()));
        out.push((project.id.clone(), path.to_owned()));
    }
    out
}

/// The `icon` field a resolve reply stores: the payload and its fetch stamp, or `null`
/// for a miss. `None` when the reply is unreadable (the stored icon stays).
pub fn stored(reply: &Value, now: f64) -> Option<Value> {
    match reply {
        Value::Null => Some(Value::Null),
        Value::Object(icon) => {
            let uri = icon.get("dataUri")?.as_str()?;
            Some(json!({
                "dataUri": uri,
                "mime": icon.get("mime").cloned().unwrap_or(Value::Null),
                "source": icon.get("source").cloned().unwrap_or(Value::Null),
                "fetchedAt": now,
            }))
        }
        _ => None,
    }
}

/// `ProjectIcon`: the project's icon (resolved or custom) on the avatar tile, `size` px with
/// 4 px corners, else the monogram tile.
pub fn view(s: &State, t: &Tokens, project: &Project, size: f32) -> El {
    tile(s, t, data_uri(project), &project.name, &project.color, size)
}

/// The tile for an icon `src` (a `data:` URI), else the monogram of `name` on `color`: the
/// Project settings preview passes the draft name and colour.
pub fn tile(s: &State, t: &Tokens, src: Option<&str>, name: &str, color: &str, size: f32) -> El {
    let picture = src.and_then(|src| s.session.chat.images.as_ref()?.get(src));
    match picture.filter(|image| image.is_ready() && image.error().is_none()) {
        Some(image) => image_tile(t, image.pixels(), color, size),
        None => ui::shell::project_badge(t, name, color, size),
    }
}

/// The image tile: the picture on the neutral backing ([`image_backing`]) under the colour's
/// 0.5 px ring. The backing, the image and the ring are one group the rounded tile clips once.
pub(crate) fn image_tile(t: &Tokens, pixels: &rune::Pixels, color: &str, size: f32) -> El {
    let (_, ring) = ui::shell::project_avatar_colors(t, color);
    el()
        .size(size, size)
        .shrink()
        .radius(4.0)
        .clip_rounded(4.0)
        .fill(image_backing(t))
        .a11y_hidden()
        .child(el().absolute(0.0, 0.0).size(size, size).pixels_fit(pixels, SurfaceFit::Fill))
        .child(el().absolute(0.0, 0.0).size(size, size).radius(4.0).box_shadow(ui::shell::project_avatar_ring(ring)))
}

/// What shows through an icon's transparent pixels: the neutral `muted` surface
/// (`.project-avatar-media::before`), never the project colour.
pub(crate) fn image_backing(t: &Tokens) -> rune::Color {
    t.colors.muted
}

impl State {
    /// Resolves the logos of projects that have none fresh. Runs every poll; [`due`] keeps it
    /// to one request per project per path a day.
    pub(crate) fn project_icons_tick(&mut self) {
        if self.session.host.is_none() || !self.session.projects.store.is_loaded {
            return;
        }
        let due = due(&self.session.projects.store.projects, &mut self.rail.icon_attempts, &self.rail.custom_icons, ids::now_ms());
        let Some(host) = &mut self.session.host else {
            return;
        };
        for (project, path) in due {
            let request = HttpRequest {
                method: Method::Post,
                path: "/project/icon".to_owned(),
                body: Some(json!({ "cwd": path })),
                command_id: None,
            };
            host.request(request, Fetch::ProjectIcon { project, path });
        }
    }

    /// Stores one resolve's icon, unless the project went away or moved since. A failed
    /// request keeps the stored icon.
    pub(crate) fn project_icon_fetched(&mut self, project: String, path: String, result: Result<Value, HttpError>) {
        let current = self.session.projects.store.projects.iter().any(|p| p.id == project && p.path.as_deref() == Some(path.as_str()));
        if !current {
            return;
        }
        // A custom icon set while the resolve was out wins.
        let custom = self.session.projects.store.projects.iter().any(|p| p.id == project && crate::project_custom_icons::is_custom(p));
        if custom || self.rail.custom_icons.has(&project) {
            return;
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => {
                log::warn!("[rail] project icon for {project} did not resolve: {error:?}");
                return;
            }
        };
        let Some(icon) = stored(&reply, ids::now_ms()) else {
            log::warn!("[rail] project icon for {project} had an unreadable body");
            return;
        };
        let client = ClientFields { icon: Some(icon), ..ClientFields::default() };
        self.projects_step(ProjectEvent::UpdateProject(project, ProjectUpdates { client, ..ProjectUpdates::default() }));
    }
}

#[cfg(test)]
#[path = "project_icons_tests.rs"]
mod tests;
