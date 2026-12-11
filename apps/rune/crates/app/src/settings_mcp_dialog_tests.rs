#[test]
fn only_addresses_on_this_machine_pass() {
    for (raw, ok) in [
        ("http://127.0.0.1:4321/callback?code=x", true),
        ("http://localhost/cb", true),
        ("https://app.localhost:9/cb", true),
        ("http://[::1]:80/cb", true),
        ("http://127.999.1.1/cb", false),
        ("http://example.com/cb", false),
        ("ftp://127.0.0.1/cb", false),
        ("http://evil.com\\@127.0.0.1/", false),
        ("http://127.0.0.1\\@evil.com/", true),
    ] {
        assert_eq!(super::loopback(raw), ok, "{raw}");
    }
}
