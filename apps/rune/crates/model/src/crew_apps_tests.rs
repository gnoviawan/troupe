use serde_json::json;

use super::*;

#[test]
fn a_name_loses_our_words_and_nothing_else() {
    for (title, listing, want) in [
        (Some("Canva MCP"), "com.example/canva", "Canva"),
        (Some("Xendit MCP Server"), "com.example/xendit", "Xendit"),
        (
            Some("MCP Server for Xendit"),
            "com.example/xendit",
            "Xendit",
        ),
        (Some("Xendit (MCP)"), "com.example/xendit", "Xendit"),
        (Some("Xendit - MCP-Server"), "com.example/xendit", "Xendit"),
        (Some("Google Sheets"), "com.example/sheets", "Google Sheets"),
        (
            Some("Web Server Logs"),
            "com.example/logs",
            "Web Server Logs",
        ),
        (Some("For Teams"), "com.example/teams", "For Teams"),
        (Some("MCP"), "com.example/mcp", "Example"),
        (None, "com.example/mcp", "Example"),
        (None, "io.github.acme/mcp-server", "Acme"),
        (None, "io.github.acme/shop-notes", "Shop notes"),
        (None, "io.github.acme/notes-mcp-server", "Notes"),
        (None, "mcp", "App"),
    ] {
        assert_eq!(plain_name(title, listing), want, "{title:?} {listing}");
    }
}

#[test]
fn a_shelf_app_has_one_name_whatever_the_catalog_calls_it() {
    assert_eq!(plain_name(None, "com.notion/mcp"), "Notion");
    assert_eq!(plain_name(Some("Canva MCP"), "com.canva.mcp/mcp"), "Canva");
    for app in &SHELF {
        for text in [app.title, app.line] {
            assert!(
                !text.to_lowercase().contains("mcp") && !text.to_lowercase().contains("server"),
                "{text}"
            );
        }
    }
}

#[test]
fn an_app_fits_the_job_that_names_it() {
    assert!(fits("com.buffer/mcp", "Buffer", "Instagram"));
    assert!(fits("com.zapier/mcp", "Zapier", "Inbox"));
    assert!(fits("com.stripe/mcp", "Stripe", "Bookkeeping"));
    assert!(fits("com.example/ig", "Instagram", "Posts on Instagram"));
    assert!(!fits("com.stripe/mcp", "Stripe", "Customer chat"));
    assert!(
        !fits("com.example/wa", "WhatsApp Business", "Business admin"),
        "a word every shop uses fits nobody"
    );
    assert!(!fits("com.example/notes", "Notes", ""));
}

#[test]
fn the_search_finds_an_app_by_what_it_reaches() {
    let found = |query| {
        SHELF
            .iter()
            .filter(|app| shelf_matches(app, query))
            .map(|app| app.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(found("gmail"), ["Zapier"]);
    assert_eq!(found("tiktok"), ["Buffer"], "its line has no room for the name");
    assert_eq!(found("Instagram posts"), ["Buffer", "Canva"]);
    assert_eq!(found("whatsapp"), Vec::<&str>::new());
    assert_eq!(found("").len(), SHELF.len());
}

#[test]
fn a_tile_keeps_its_colour() {
    assert_eq!(tint("WhatsApp Business"), Tint::Own("#25d366"));
    assert_eq!(tint("Google Sheets"), Tint::Own("#1fa463"));
    for unknown in ["Team notes", "Canvas LMS", ""] {
        assert!(matches!(tint(unknown), Tint::Quiet(name) if QUIET_TINTS.contains(&name)), "{unknown}");
    }
    assert_eq!(tint("Team notes"), tint(" team notes "));
}

#[test]
fn googles_apps_have_a_letter_each() {
    let letters = ["Google Sheets", "Google Calendar", "Google", "whatsapp", ""].map(tile_letter);
    assert_eq!(letters, ["S", "C", "G", "W", "?"]);
}

#[test]
fn the_apps_left_out_are_one_line() {
    assert_eq!(
        hidden_line(1, false),
        "1 more doesn't run on your computer."
    );
    assert_eq!(
        hidden_line(1234, false),
        "1,234 more don't run on your computer."
    );
    assert_eq!(
        hidden_line(12, true),
        "At least 12 more don't run on your computer."
    );
}

/// The host's whole list, `CONSENT_WARNING_COPY`: each has words of its own, and the two that a
/// plain sentence cannot carry open the review.
#[test]
fn every_warning_has_words_and_the_hard_ones_open_the_details() {
    let known = [
        "runs-local-code",
        "runs-inline-code",
        "mounts-host-path",
        "mounts-sensitive-path",
        "sends-data-remote",
        "mutable-tag",
        "deprecated",
        "from-file",
    ];
    let unknown = consent_words("something-new");
    for warning in known {
        assert!(
            !crate::settings::mcp_install::warning_text(warning).is_empty(),
            "{warning} is one of the host's"
        );
        assert_ne!(consent_words(warning), unknown, "{warning}");
    }
    let hard: Vec<&str> = known
        .into_iter()
        .filter(|warning| needs_details(warning))
        .collect();
    assert_eq!(hard, ["runs-inline-code", "mounts-sensitive-path"]);
    assert!(needs_details("something-new"));
}

#[test]
fn a_failure_says_what_to_do_next_without_a_code() {
    for failure in [
        Failure::Save,
        Failure::Unsupported(json!({"code": "invalid-url"})),
        Failure::Host("MCP_PLAN_EXPIRED".into()),
        Failure::Host("MCP_CATALOG_NOT_FOUND".into()),
        Failure::Host("NETWORK_ERROR".into()),
    ] {
        let words = failure_words(&failure);
        assert!(
            !words.contains('_') && !words.contains("MCP") && !words.contains("server"),
            "{words}"
        );
        assert_eq!(
            words.contains("Start over"),
            failure.can_start_over() && !matches!(failure, Failure::Unsupported(_)),
            "{words}"
        );
    }
}

#[test]
fn a_first_check_says_what_the_app_can_do() {
    assert_eq!(
        probe_words(&Probe::Connected(6), "Gmail", "Leo"),
        "It works. Leo can do 6 things with it."
    );
    assert_eq!(
        probe_words(&Probe::Connected(1), "Gmail", "Your crew"),
        "It works. Your crew can do 1 thing with it."
    );
    assert_eq!(
        probe_words(&Probe::SignInRequired, "Gmail", "Leo"),
        "One more step: sign in to Gmail."
    );
    let away = probe_words(
        &Probe::Disconnected(Some("ECONNREFUSED".into())),
        "Gmail",
        "Leo",
    );
    assert!(!away.contains("ECONNREFUSED"), "{away}");
}
