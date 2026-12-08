use std::ffi::OsString;
use std::path::PathBuf;

use super::{parse_devtools_active_port, LaunchSpec};

#[test]
fn parse_devtools_active_port_handles_valid_files() {
    assert_eq!(
        parse_devtools_active_port("9222\n/devtools/browser/c0ffee00-1234-4abc-8def-0123456789ab\n"),
        Some("ws://127.0.0.1:9222/devtools/browser/c0ffee00-1234-4abc-8def-0123456789ab".to_string())
    );
    assert_eq!(
        parse_devtools_active_port("45678\r\n/devtools/browser/c0ffee00-1234-4abc-8def-0123456789ab\r\n"),
        Some("ws://127.0.0.1:45678/devtools/browser/c0ffee00-1234-4abc-8def-0123456789ab".to_string())
    );
}

#[test]
fn parse_devtools_active_port_rejects_invalid_files() {
    assert_eq!(parse_devtools_active_port(""), None);
    assert_eq!(parse_devtools_active_port("9222"), None);
    assert_eq!(parse_devtools_active_port("9222\n"), None);
    assert_eq!(parse_devtools_active_port("9222\n   \n"), None);
    assert_eq!(
        parse_devtools_active_port("not-a-port\n/devtools/browser/1234"),
        None
    );
    assert_eq!(
        parse_devtools_active_port("0\n/devtools/browser/1234"),
        None
    );
    assert_eq!(
        parse_devtools_active_port("70000\n/devtools/browser/1234"),
        None
    );
    assert_eq!(
        parse_devtools_active_port("9222\ndevtools/browser/1234"),
        None
    );
    assert_eq!(
        parse_devtools_active_port("9222\n/devtools/browser/c0ffee00-1234-4abc"),
        None
    );
    assert_eq!(
        parse_devtools_active_port("9222\n/devtools/page/c0ffee00-1234-4abc-8def-0123456789ab"),
        None
    );
}

#[test]
fn launch_spec_args_selects_platform_cdp_flag() {
    let spec = LaunchSpec {
        binary: PathBuf::from("chromium"),
        state_dir: PathBuf::from("state"),
        profile_dir: PathBuf::from("state/profiles/user"),
        no_sandbox: false,
        proxy_port: 8123,
    };
    let args = spec.args();
    assert_eq!(args[0], OsString::from("--headless=new"));
    #[cfg(unix)]
    {
        assert_eq!(args[1], OsString::from("--remote-debugging-pipe"));
        assert!(!args.contains(&OsString::from("--remote-debugging-port=0")));
    }
    #[cfg(windows)]
    {
        assert_eq!(args[1], OsString::from("--remote-debugging-port=0"));
        assert!(!args.contains(&OsString::from("--remote-debugging-pipe")));
    }
    assert!(args.contains(&OsString::from("--proxy-server=http://127.0.0.1:8123")));
}
