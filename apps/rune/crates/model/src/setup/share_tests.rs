use super::*;

fn config(host: &str, port: f64) -> Answers {
    Answers {
        host: host.to_owned(),
        port: Some(port),
        sessions_dir: String::new(),
        projects_file: String::new(),
        allow_remote_writes: false,
        update_channel: None,
        update_interval_secs: None,
    }
}

#[test]
fn a_remote_page_origin_is_shared_as_it_is() {
    let share = share_url("https://troupe.example.com/", "troupe.example.com", None, None, Some("a b"));
    assert_eq!(
        share,
        Share::Ready { share_url: "https://troupe.example.com/#token=a%20b".into(), display_origin: "https://troupe.example.com".into(), has_token: true }
    );
}

#[test]
fn a_loopback_page_uses_the_detected_lan_host_on_a_wildcard_bind() {
    let c = config("0.0.0.0", 8195.0);
    let share = share_url("http://localhost:8195", "localhost", Some(&c), Some("192.168.1.4"), None);
    assert_eq!(share, Share::Ready { share_url: "http://192.168.1.4:8195/".into(), display_origin: "http://192.168.1.4:8195".into(), has_token: false });
    let share = share_url("http://127.0.0.1:8195", "127.0.0.1", Some(&c), Some("fe80::1"), Some("  "));
    assert!(matches!(share, Share::Ready { ref display_origin, has_token: false, .. } if display_origin == "http://[fe80::1]:8195"));
}

#[test]
fn a_loopback_page_without_a_lan_route_says_why() {
    let loopback = config("127.0.0.1", 8080.0);
    assert_eq!(share_url("http://localhost:8080", "localhost", Some(&loopback), None, None), Share::Unavailable(LOOPBACK_ONLY));
    let wildcard = config("0.0.0.0", 8080.0);
    assert_eq!(share_url("http://127.0.0.2:8080", "127.0.0.2", Some(&wildcard), Some(" "), None), Share::Unavailable(NO_LAN_ADDRESS));
    assert_eq!(share_url("", "", None, None, None), Share::Unavailable(NO_CONFIG));
}

#[test]
fn loopback_hostnames_follow_the_web_client() {
    for host in ["localhost", "LOCALHOST.", "127.9.0.1", "::1", "[::1]", "app.localhost"] {
        assert!(is_loopback_hostname(host), "{host}");
    }
    for host in ["192.168.1.4", "127.0.0", "127.0.0.256", "example.com", "1270.0.0.1"] {
        assert!(!is_loopback_hostname(host), "{host}");
    }
}

#[test]
fn write_admission_follows_the_url_the_link_carries() {
    assert!(link_allows_writes("https://t.example", "t.example", true, false));
    assert!(!link_allows_writes("https://t.example", "t.example", false, true));
    assert!(link_allows_writes("http://localhost:1", "localhost", false, true));
    assert!(!link_allows_writes("http://localhost:1", "localhost", true, false));
}

#[test]
fn the_qr_code_has_a_quiet_zone_and_finder_patterns() {
    let (side, dark) = qr_modules("http://192.168.1.4:8195/").expect("fits");
    assert_eq!(dark.len(), side * side);
    assert!((side - 2 * QUIET - 21).is_multiple_of(4), "a QR side is 21 + 4n modules");
    assert!(dark[..QUIET * side].iter().all(|d| !d), "the top quiet zone is light");
    assert!(dark[QUIET * side + QUIET], "the top-left finder pattern starts dark");
    let rgba = qr_rgba(side, &dark, 2);
    assert_eq!(rgba.len(), side * 2 * side * 2 * 4);
    assert_eq!(&rgba[..4], &[255, 255, 255, 255]);
}
