//! Where the person opens Troupe on another device than this computer.

use std::path::Path;

use troupe_protocol::ws::RouteKind;

use crate::web::auth::connect_grant::{allowed_app_origins_for_config, ConnectConfigFile};
use crate::web::auth::identity::HostIdentity;
use crate::web::auth::routes;

/// A link to this computer for a phone that is anywhere: the one of the account
/// it is linked to, or its own public address. `None` when it has neither. The
/// link opens nothing by itself, the device has to be let in as always.
pub(super) fn troupe_at(data_dir: &Path) -> Option<String> {
    let config = ConnectConfigFile::load(data_dir).ok().flatten();
    let apps = config.map(|config| allowed_app_origins_for_config(&config));
    if let Some(app) = apps.unwrap_or_default().first() {
        let host = HostIdentity::load_existing(data_dir).ok()?;
        return Some(format!("{app}/c/{}", host.id));
    }
    // The address of a relay is no page.
    let is_page = |kind: RouteKind| kind != RouteKind::Relay;
    let routes = routes::current(data_dir).into_iter();
    let mut pages = routes.filter(|route| is_page(route.kind));
    pages
        .find(|route| route.url.starts_with("https://"))
        .map(|route| route.url)
}
