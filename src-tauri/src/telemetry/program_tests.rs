use std::time::Duration;

use super::catalog::{Os, Surface, Version};
use super::client::ClientKind;
use super::program::{ClientBuild, Program};

const UPTIME: Option<Duration> = Some(Duration::from_secs(60));

fn host() -> Program {
    Program {
        version: Version::parse("0.8.7"),
        os: Some(Os::Linux),
        surface: Some(Surface::Server),
    }
}

fn page(age_ms: f64) -> ClientBuild<'static> {
    ClientBuild {
        page_age_ms: Some(age_ms),
        ..ClientBuild::default()
    }
}

#[test]
fn the_window_of_the_desktop_app_is_the_host() {
    let window = ClientBuild::default().program(Some(ClientKind::ReactDesktop), host(), UPTIME);
    assert_eq!(window, host());
}

#[test]
fn rune_desktop_names_its_own_build_and_never_gets_the_hosts() {
    let named = |version, os| {
        ClientBuild {
            version,
            os,
            page_age_ms: Some(1.0),
        }
        .program(Some(ClientKind::RuneDesktop), host(), UPTIME)
    };
    let desktop = |version: Option<&str>, os| Program {
        version: version.and_then(Version::parse),
        os,
        surface: Some(Surface::Desktop),
    };

    assert_eq!(
        named(Some("0.8.2"), Some("macos")),
        desktop(Some("0.8.2"), Some(Os::Macos))
    );
    assert_eq!(
        named(Some("0.8.0-nightly.20261223.45.gabcdef1"), None),
        desktop(Some("0.8.0-nightly"), None)
    );
    assert_eq!(
        named(Some("/home/alice"), Some("alice's laptop")),
        desktop(None, Some(Os::Other))
    );
    assert_eq!(named(None, None), desktop(None, None));
}

#[test]
fn a_page_has_the_hosts_version_only_if_this_run_of_the_host_served_it() {
    let from_here = Program { os: None, ..host() };
    for client in [ClientKind::ReactWeb, ClientKind::RuneWeb] {
        let program = |build: ClientBuild<'_>, uptime| build.program(Some(client), host(), uptime);

        assert_eq!(program(page(0.0), UPTIME), from_here);
        assert_eq!(program(page(59_000.0), UPTIME), from_here);
        assert_eq!(
            program(page(61_000.0), UPTIME),
            Program::default(),
            "open since before the host started, so maybe since before an update"
        );
        assert_eq!(program(page(-1.0), UPTIME), Program::default());
        assert_eq!(program(page(0.0), None), Program::default());
        assert_eq!(
            program(ClientBuild::default(), UPTIME),
            Program::default(),
            "a page from elsewhere"
        );
        let claimed = ClientBuild {
            version: Some("0.8.2"),
            os: Some("macos"),
            page_age_ms: None,
        };
        assert_eq!(program(claimed, UPTIME), Program::default());
    }
    assert_eq!(page(0.0).program(None, host(), UPTIME), Program::default());
}
