//! Which build an event is about.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::catalog::{EventSpec, Os, Surface, Version};
use super::client::ClientKind;

/// The program that failed or was measured. A part that nobody knows is left
/// out of the event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub version: Option<Version>,
    pub os: Option<Os>,
    pub surface: Option<Surface>,
}

impl Program {
    /// This process.
    pub fn current(surface: Surface) -> Self {
        Self {
            version: Some(Version::current()),
            os: Some(Os::current()),
            surface: Some(surface),
        }
    }

    /// Keeps the counts of each build apart.
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.version.as_ref().map_or("", Version::as_str),
            self.os.map_or("", Os::as_str),
            self.surface.map_or("", Surface::as_str)
        )
    }

    /// Adds the parts that the event's catalog row allows.
    pub fn add_to(&self, props: &mut Map<String, Value>, spec: &EventSpec) {
        let parts = [
            ("version", self.version.as_ref().map(Version::as_str)),
            ("os", self.os.map(Os::as_str)),
            ("surface", self.surface.map(Surface::as_str)),
        ];
        for (key, value) in parts {
            if let Some(value) = value.filter(|_| spec.allows(key)) {
                props.insert(key.into(), value.into());
            }
        }
    }
}

/// What a client says about its own build.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClientBuild<'a> {
    pub version: Option<&'a str>,
    pub os: Option<&'a str>,
    /// How long ago this host served the page. Absent for a page from
    /// elsewhere, such as the Troupe Connect web app.
    pub page_age_ms: Option<f64>,
}

impl ClientBuild<'_> {
    /// `host` is this process and `uptime` how long it runs. A page has the
    /// host's version only if this run of the host served it: an update
    /// restarts the host and leaves the old page open. Its operating system is
    /// the browser's, which it does not tell.
    pub fn program(
        &self,
        client: Option<ClientKind>,
        host: Program,
        uptime: Option<Duration>,
    ) -> Program {
        match client {
            // The window of this process; it reports through a command.
            Some(ClientKind::ReactDesktop) => host,
            Some(ClientKind::RuneDesktop) => Program {
                version: self.version.and_then(Version::parse),
                os: self.os.map(Os::named),
                surface: Some(Surface::Desktop),
            },
            Some(ClientKind::ReactWeb | ClientKind::RuneWeb)
                if self.is_page_of_this_run(uptime) =>
            {
                Program { os: None, ..host }
            }
            Some(ClientKind::ReactWeb | ClientKind::RuneWeb) | None => Program::default(),
        }
    }

    fn is_page_of_this_run(&self, uptime: Option<Duration>) -> bool {
        self.page_age_ms
            .zip(uptime)
            .is_some_and(|(age, uptime)| (0.0..=uptime.as_secs_f64() * 1_000.0).contains(&age))
    }
}
