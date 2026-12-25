//! Property for the environment a host tool gets from an AppImage build (#3012, P1.3bb), from
//! d5992dccb (#1517): the AppImage runtime points library and search paths into its own mount,
//! and node, git and the rest inherited them, so they loaded the bundled libraries and failed.
//!
//! Each case makes up the user's own environment, then does to it what the AppImage runtime
//! does. A command cleaned for a host tool must get the user's environment back, as if there
//! were no AppImage. Paths include some that only look like the mount, and names that are not
//! UTF-8.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStringExt;
use std::process::Command;

use proptest::prelude::*;
use proptest::sample::select;

use super::appimage_env::clean_appimage_env_with;

type Env = BTreeMap<&'static str, OsString>;

const MOUNT: &str = "/tmp/.mount_abc";
/// The user's own entries. Some look like the mount without being in it.
const HOST: [&[u8]; 8] = [
    b"/usr/bin",
    b"/home/u/.local/lib",
    b"/tmp/.mount_abcd/usr/lib",
    b"/tmp/.mount_ab",
    b"/home/u/tmp/.mount_abc/lib",
    b"relative/lib",
    b"/home/\xff\xfe",
    b"",
];
const BUNDLED: [&str; 3] = ["/usr/lib", "/usr/lib/x86_64-linux-gnu", ""];
/// The lists the runtime adds its own entries to.
const LISTS: [&str; 5] = [
    "LD_LIBRARY_PATH",
    "PATH",
    "XDG_DATA_DIRS",
    "PYTHONPATH",
    "PERLLIB",
];
const MARKERS: [&str; 5] = [
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    super::launcher_preload::LAUNCHER_PRELOAD_VAR,
];

/// What the runtime does to one list.
#[derive(Clone, Debug)]
struct Added {
    before: Vec<&'static str>,
    after: Vec<&'static str>,
    /// It ends with a separator when the user had no such list.
    trailing: bool,
}

fn host_list() -> impl Strategy<Value = Option<Vec<&'static [u8]>>> {
    prop::option::weighted(0.7, proptest::collection::vec(select(&HOST[..]), 1..5))
}

fn added() -> impl Strategy<Value = Added> {
    let bundled = |most| proptest::collection::vec(select(&BUNDLED[..]), 0..most);
    (bundled(3), bundled(2), any::<bool>()).prop_map(|(before, after, trailing)| Added {
        before,
        after,
        trailing,
    })
}

fn joined<T: AsRef<[u8]>>(entries: &[T]) -> OsString {
    let entries: Vec<&[u8]> = entries.iter().map(AsRef::as_ref).collect();
    OsString::from_vec(entries.join(&b':'))
}

/// An empty list is like no list. One of empty entries is not: `:` makes the loader search the
/// current folder.
fn meaning(value: Option<&OsStr>) -> Option<&OsStr> {
    value.filter(|value| !value.is_empty())
}

/// The environment a child of `env` gets once its command is cleaned.
fn child(env: &Env) -> BTreeMap<String, OsString> {
    let mut command = Command::new("tool");
    command.env_clear().envs(env);
    clean_appimage_env_with(&mut command, |name| env.get(name).cloned());
    let kept = command
        .get_envs()
        .filter_map(|(name, value)| Some((name, value?)));
    kept.map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_owned()))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn a_host_tool_gets_the_users_own_environment(
        lists in proptest::collection::vec((host_list(), added()), LISTS.len()),
        // Whether the runtime saved the user's two loader variables.
        (saved_libraries, saved_preload) in any::<(bool, bool)>(),
        // It may put its own libraries in place of the saved ones, not before them.
        replaced in any::<bool>(),
        preload in prop::option::of(Just("/usr/lib/libhook.so")),
        python in select(&[None, Some("/usr"), Some("/tmp/.mount_abcd/usr")][..]),
        python_bundled in any::<bool>(),
        markers in proptest::collection::vec(any::<bool>(), MARKERS.len()),
    ) {
        let mut user = Env::from([("HOME", "/home/u".into()), ("LANG", "C".into())]);
        let mut inside = user.clone();
        for (name, (own, added)) in LISTS.into_iter().zip(&lists) {
            let bundled = |tail: &&'static str| format!("{MOUNT}{tail}").into_bytes();
            let mut all: Vec<Vec<u8>> = added.before.iter().map(bundled).collect();
            match own {
                Some(own) => {
                    user.insert(name, joined(own));
                    all.extend(own.iter().map(|entry| entry.to_vec()));
                }
                None if added.trailing && !all.is_empty() => all.push(Vec::new()),
                None => {}
            }
            all.extend(added.after.iter().map(bundled));
            if !all.is_empty() {
                inside.insert(name, joined(&all));
            }
        }
        let saved = |env: &Env, name: &str| env.get(name).cloned().unwrap_or_default();
        if saved_libraries {
            inside.insert("LD_LIBRARY_PATH_ORIG", saved(&user, "LD_LIBRARY_PATH"));
            if replaced {
                let own = format!("{MOUNT}/usr/lib:/opt/bundled/lib");
                inside.insert("LD_LIBRARY_PATH", own.into());
            }
        }
        if let Some(preload) = preload {
            user.insert("LD_PRELOAD", preload.into());
        }
        inside.insert("LD_PRELOAD", "/usr/lib/libwayland-client.so.0".into());
        if saved_preload {
            inside.insert("LD_PRELOAD_ORIG", saved(&user, "LD_PRELOAD"));
        } else {
            // Nothing says what the user had, and the app's own must not reach the tool.
            user.remove("LD_PRELOAD");
        }
        if let Some(python) = python.filter(|_| !python_bundled) {
            user.insert("PYTHONHOME", python.into());
            inside.insert("PYTHONHOME", python.into());
        } else if python_bundled {
            inside.insert("PYTHONHOME", format!("{MOUNT}/usr").into());
        }
        for (name, present) in MARKERS.into_iter().zip(&markers) {
            if *present || name == "APPDIR" || name == "APPIMAGE" {
                let value = if name == "APPDIR" { MOUNT } else { "/home/u/app" };
                inside.insert(name, value.into());
            }
        }

        let tool = child(&inside);
        for name in inside.keys().chain(user.keys()) {
            let got = meaning(tool.get(*name).map(OsString::as_os_str));
            let own = meaning(user.get(name).map(OsString::as_os_str));
            let expected = if name.ends_with("_ORIG") || (*name == "PATH" && own.is_none()) {
                // The runtime's copies of the user's values are left alone. So is its PATH when
                // the user has none: no tool may get an empty one.
                inside.get(name).map(OsString::as_os_str)
            } else {
                own
            };
            prop_assert_eq!(got, meaning(expected), "{} from {:?}", name, inside.get(name));
        }

        // Without both of the runtime's own variables this is no AppImage: nothing changes.
        for name in ["APPDIR", "APPIMAGE"] {
            for value in [None, Some(OsString::new())] {
                let mut outside = inside.clone();
                outside.remove(name);
                outside.extend(value.map(|value| (name, value)));
                let same: BTreeMap<String, OsString> =
                    outside.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
                prop_assert_eq!(child(&outside), same, "without {}", name);
            }
        }
    }
}
