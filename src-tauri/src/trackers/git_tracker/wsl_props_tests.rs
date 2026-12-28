//! Property tests for reading a WSL location from a Windows path (#3012, P1.3ac), from
//! 4eaa848b6 (#1341): Windows git refuses a repository under `\\wsl.localhost\<distro>` or
//! `\\wsl$\<distro>`, so every git runner reads the distro and the Linux path from the project
//! path and runs `wsl.exe -d <distro> --exec git -C <linux path>` instead, mapping the paths
//! git prints back to the share.
//!
//! Paths are generated in every spelling the parser accepts: a `\\`, `//` or `\\?\UNC\`
//! prefix, either share host in any letter case, `\` and `/` separators, repeated or not, and
//! a trailing separator or none. The oracle is the documented reading: the share as the path
//! named it, the distro, and the remaining non-empty parts joined under `/`.

use proptest::prelude::*;

use super::*;

const SEPARATORS: [&str; 5] = [r"\", "/", r"\\", "//", r"\/"];

/// `host` with each ASCII letter in a random case.
fn any_case(host: &'static str) -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<bool>(), host.len()).prop_map(move |upper| {
        host.chars()
            .zip(upper)
            .map(|(c, up)| if up { c.to_ascii_uppercase() } else { c })
            .collect()
    })
}

fn host() -> impl Strategy<Value = String> {
    prop_oneof![any_case("wsl.localhost"), any_case("wsl$")]
}

fn prefix() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(r"\\"), Just("//"), Just(r"\\?\UNC\")]
}

fn distro() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[A-Za-z0-9._-]{1,12}").expect("pattern")
}

/// Path parts: never empty, never holding a separator.
fn parts() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(
        proptest::string::string_regex("[a-z0-9 ._-]{1,8}").expect("pattern"),
        0..5,
    )
}

fn separator() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&SEPARATORS[..])
}

/// `items` joined with a random separator between each pair.
fn joined(items: Vec<String>) -> impl Strategy<Value = String> {
    let gaps = items.len().saturating_sub(1);
    proptest::collection::vec(separator(), gaps).prop_map(move |seps| {
        let mut out = String::new();
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(seps[i - 1]);
            }
            out.push_str(item);
        }
        out
    })
}

/// A WSL path with the host, distro and parts it was built from.
fn wsl_path() -> impl Strategy<Value = (String, String, String, Vec<String>)> {
    (
        prefix(),
        host(),
        distro(),
        parts(),
        proptest::option::of(separator()),
    )
        .prop_flat_map(|(prefix, host, distro, parts, trailing)| {
            let mut items = vec![host.clone(), distro.clone()];
            items.extend(parts.iter().cloned());
            joined(items).prop_map(move |body| {
                let path = format!("{prefix}{body}{}", trailing.unwrap_or(""));
                (path, host.clone(), distro.clone(), parts.clone())
            })
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn a_wsl_path_reads_as_its_share_distro_and_linux_path(
        (path, host, distro, parts) in wsl_path(),
    ) {
        let want = WslPath {
            share: format!(r"\\{host}\{distro}"),
            distro,
            linux_path: format!("/{}", parts.join("/")),
        };
        prop_assert_eq!(parse_wsl_path(&path), Some(want), "{}", path);
    }

    #[test]
    fn a_path_git_prints_maps_back_to_the_share(
        (path, _host, _distro, _parts) in wsl_path(),
        printed in parts(),
    ) {
        let target = parse_wsl_path(&path).expect("a WSL path");
        let linux_path = format!("/{}", printed.join("/"));
        let host_path = target.host_path(&linux_path);
        let host_path = host_path.to_str().expect("utf-8");
        prop_assert!(!host_path.contains('/'), "{}", host_path);
        prop_assert_eq!(
            parse_wsl_path(host_path),
            Some(WslPath { share: target.share.clone(), distro: target.distro.clone(), linux_path }),
            "{}", host_path
        );
    }

    #[test]
    fn a_path_on_another_host_is_not_wsl(
        prefix in prefix(),
        host in prop_oneof![
            Just("wsl"),
            Just("wsl.localhost.example"),
            Just("wslXlocalhost"),
            Just("server"),
            Just("localhost"),
        ],
        rest in parts(),
    ) {
        let mut items = vec![host.to_owned(), "Ubuntu".to_owned()];
        items.extend(rest);
        let path = format!(r"{prefix}{}", items.join(r"\"));
        prop_assert_eq!(parse_wsl_path(&path), None, "{}", path);
    }

    #[test]
    fn the_runner_env_is_added_to_wslenv(existing in proptest::option::of("[A-Z_/:]{0,20}")) {
        let wslenv = wslenv_with_git_vars(existing.as_deref());
        match existing.as_deref() {
            Some(existing) if !existing.is_empty() => {
                prop_assert_eq!(wslenv, format!("{existing}:{FORWARDED_ENV}"));
            }
            _ => prop_assert_eq!(wslenv, FORWARDED_ENV),
        }
    }
}
