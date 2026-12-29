use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{
    CHOICE_FILE, Classic, EnvFix, Pending, classic_exe, env_fixes, install, launch_command, launch_pending,
    prepare, write_react,
};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("n3-switch-back-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn choice(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(CHOICE_FILE)).unwrap()).unwrap()
}

#[test]
fn switch_back_writes_react_and_launches_the_classic_exe() {
    let data = dir("flow");
    std::fs::write(
        data.join(CHOICE_FILE),
        r#"{"client":"rune","runeVersion":"0.6.117","failedStarts":1}"#,
    )
    .unwrap();
    let classic = data.join("Troupe");
    std::fs::write(&classic, "").unwrap();
    assert!(install(&data, Some(plain(&classic))));

    prepare().unwrap();
    assert_eq!(
        choice(&data),
        json!({"client": "react", "runeVersion": "0.6.117", "failedStarts": 0})
    );

    let mut launched = Vec::new();
    launch_pending(|pending| {
        launched.push(pending.clone());
        Ok(())
    });
    assert_eq!(
        launched,
        vec![Pending {
            exe: classic.clone(),
            stale: vec![]
        }]
    );
    // Once: a second quit hook starts nothing.
    launch_pending(|_| panic!("launched twice"));

    // A repeat writes the same file.
    prepare().unwrap();
    assert_eq!(choice(&data)["client"], "react");
    launch_pending(|_| Ok(()));

    // The classic exe is gone: nothing is written or queued, and the error names no path.
    std::fs::write(data.join(CHOICE_FILE), r#"{"client":"rune"}"#).unwrap();
    std::fs::remove_file(&classic).unwrap();
    let err = prepare().unwrap_err();
    assert!(!err.contains(&*data.to_string_lossy()), "{err}");
    assert_eq!(choice(&data), json!({"client": "rune"}));
    launch_pending(|_| panic!("launched without a target"));
}

fn plain(exe: &Path) -> Classic {
    Classic {
        exe: exe.to_path_buf(),
        image: None,
        in_mount: false,
        stale: vec![],
    }
}

#[test]
fn switch_back_starts_from_a_missing_or_broken_file() {
    let data = dir("fresh");
    write_react(&data).unwrap();
    assert_eq!(choice(&data), json!({"client": "react", "failedStarts": 0}));
    std::fs::write(data.join(CHOICE_FILE), "[1,2]").unwrap();
    write_react(&data).unwrap();
    assert_eq!(choice(&data), json!({"client": "react", "failedStarts": 0}));
}

#[test]
fn switch_back_needs_an_absolute_classic_exe() {
    assert_eq!(classic_exe(|_| None), None);
    assert_eq!(classic_exe(|_| Some("  ".into())), None);
    assert_eq!(classic_exe(|_| Some("Troupe".into())), None);
    let abs = std::env::temp_dir().join("Troupe");
    let classic = classic_exe(|_| Some(abs.display().to_string())).unwrap();
    assert_eq!(classic.exe, abs);
}

/// The env the AppImage runtime gives the classic app, which it passes on to Rune. AppImage is
/// Linux only; its Unix paths are not absolute on Windows.
#[cfg(unix)]
fn appimage_env(name: &str) -> Option<String> {
    match name {
        "TROUPE_CLASSIC_EXE" => Some("/tmp/.mount_TroupeAb12/usr/bin/troupe".into()),
        "APPIMAGE" => Some("/home/me/Apps/Troupe_0.6.132_amd64.AppImage".into()),
        "APPDIR" => Some("/tmp/.mount_TroupeAb12".into()),
        "ARGV0" => Some("./Troupe_0.6.132_amd64.AppImage".into()),
        "OWD" => Some("/home/me/Apps".into()),
        _ => None,
    }
}

#[cfg(unix)]
#[test]
fn switch_back_starts_the_appimage_file_not_its_mounted_exe() {
    let classic = classic_exe(appimage_env).unwrap();
    assert!(classic.in_mount);
    assert_eq!(
        classic.image,
        Some(PathBuf::from("/home/me/Apps/Troupe_0.6.132_amd64.AppImage"))
    );
    assert_eq!(classic.stale, vec![PathBuf::from("/tmp/.mount_TroupeAb12")]);
}

#[cfg(unix)]
#[test]
fn switch_back_targets_an_existing_appimage_file_only() {
    let apps = dir("image");
    let image = apps.join("Troupe.AppImage");
    std::fs::write(&image, "").unwrap();
    let image_text = image.display().to_string();
    let env = |name: &str| match name {
        "APPIMAGE" => Some(image_text.clone()),
        other => appimage_env(other),
    };
    let classic = classic_exe(env).unwrap();
    assert_eq!(classic.target(), Ok(image.clone()));
    // The image file was deleted after Rune started.
    std::fs::remove_file(&image).unwrap();
    assert!(classic.target().is_err());
    // A folder by that name is no file to start.
    std::fs::create_dir(&image).unwrap();
    assert!(classic.target().is_err());
    // No (or a relative) APPIMAGE: the mounted exe would crash, so there is no target.
    for missing in [None, Some("Troupe.AppImage")] {
        let env = |name: &str| match name {
            "APPIMAGE" => missing.map(str::to_owned),
            other => appimage_env(other),
        };
        let classic = classic_exe(env).unwrap();
        assert!(classic.in_mount);
        assert_eq!(classic.image, None);
        assert!(classic.target().is_err());
    }
}

#[cfg(unix)]
#[test]
fn switch_back_finds_the_mount_without_appdir() {
    // APPDIR missing: the exe's `.mount_*` folder right under /tmp is still the mount.
    let env = |name: &str| match name {
        "APPDIR" => None,
        other => appimage_env(other),
    };
    let classic = classic_exe(env).unwrap();
    assert!(classic.in_mount);
    assert_eq!(classic.stale, vec![PathBuf::from("/tmp/.mount_TroupeAb12")]);
    // ... or under TMPDIR.
    let env = |name: &str| match name {
        "APPDIR" => None,
        "TMPDIR" => Some("/var/tmp/me".into()),
        "TROUPE_CLASSIC_EXE" => Some("/var/tmp/me/.mount_TroupeQ/usr/bin/troupe".into()),
        other => appimage_env(other),
    };
    assert!(classic_exe(env).unwrap().in_mount);
    // A `.mount_*` folder elsewhere, or a bare `.mount_`, is not a mount.
    for exe in [
        "/home/me/.mount_Troupe/troupe",
        "/tmp/.mount_/troupe",
        "/tmp/x/.mount_T/troupe",
    ] {
        let env = |name: &str| match name {
            "APPDIR" => None,
            "TROUPE_CLASSIC_EXE" => Some(exe.into()),
            other => appimage_env(other),
        };
        assert!(!classic_exe(env).unwrap().in_mount, "{exe}");
    }
}

#[cfg(unix)]
#[test]
fn switch_back_resolves_an_appdir_symlink() {
    let root = dir("symlink");
    let mount = root.join("real-mount");
    std::fs::create_dir_all(mount.join("usr/bin")).unwrap();
    std::fs::write(mount.join("usr/bin/troupe"), "").unwrap();
    let link = root.join("appdir-link");
    std::os::unix::fs::symlink(&mount, &link).unwrap();
    let exe = mount.join("usr/bin/troupe").display().to_string();
    let link_text = link.display().to_string();
    let env = |name: &str| match name {
        "TROUPE_CLASSIC_EXE" => Some(exe.clone()),
        "APPDIR" => Some(link_text.clone()),
        other => appimage_env(other),
    };
    let classic = classic_exe(env).unwrap();
    assert!(classic.in_mount, "APPDIR is a symlink to the exe's mount");
    let real = std::fs::canonicalize(&mount).unwrap();
    assert!(
        classic.stale.contains(&link) && classic.stale.contains(&real),
        "{:?}",
        classic.stale
    );
}

#[cfg(unix)]
#[test]
fn switch_back_keeps_an_exe_outside_the_appimage_mount() {
    // A .deb classic app started from a terminal of some other AppImage app.
    let env = |name: &str| match name {
        "TROUPE_CLASSIC_EXE" => Some("/usr/bin/troupe".into()),
        other => appimage_env(other),
    };
    let classic = classic_exe(env).unwrap();
    assert!(!classic.in_mount);
    assert_eq!(classic.exe, PathBuf::from("/usr/bin/troupe"));
    // That app's APPDIR still goes from the launch env.
    assert_eq!(classic.stale, vec![PathBuf::from("/tmp/.mount_TroupeAb12")]);
}

#[cfg(unix)]
#[test]
fn switch_back_cleans_every_variable_pointing_into_the_mount() {
    let env: Vec<(String, String)> = [
        ("APPIMAGE", "/home/me/Apps/Troupe.AppImage"),
        ("APPDIR", "/tmp/.mount_TroupeAb12"),
        ("ARGV0", "./Troupe.AppImage"),
        ("OWD", "/home/me/Apps"),
        (
            "GIO_MODULE_DIR",
            "/tmp/.mount_TroupeAb12/usr/lib/gio/modules",
        ),
        (
            "GDK_PIXBUF_MODULE_FILE",
            "/tmp/.mount_TroupeAb12/usr/lib/gdk-pixbuf/loaders.cache",
        ),
        (
            "GTK_PATH",
            "/tmp/.mount_TroupeAb12/usr/lib/gtk-3.0:/tmp/.mount_TroupeAb12/usr/lib",
        ),
        (
            "PATH",
            "/tmp/.mount_TroupeAb12/usr/bin:/usr/local/bin:/usr/bin:",
        ),
        (
            "XDG_DATA_DIRS",
            "/tmp/.mount_TroupeAb12/usr/share:/usr/share",
        ),
        ("LD_LIBRARY_PATH", "/tmp/.mount_TroupeAb12/usr/lib"),
        ("GTK_THEME", "Adwaita:dark"),
        ("HOME", "/home/me"),
        // A sibling mount sharing the prefix is not the old mount.
        ("OTHER_APP", "/tmp/.mount_TroupeAb123/usr/bin"),
        ("SOME_FLAGS", "--modules=/tmp/.mount_TroupeAb12/lib"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let fixes = env_fixes(env, &[PathBuf::from("/tmp/.mount_TroupeAb12")]);
    let remove = |n: &str| EnvFix::Remove(n.to_owned());
    let set = |n: &str, v: &str| EnvFix::Set(n.to_owned(), v.to_owned());
    assert_eq!(
        fixes,
        vec![
            remove("APPIMAGE"),
            remove("APPDIR"),
            remove("ARGV0"),
            remove("OWD"),
            remove("GIO_MODULE_DIR"),
            remove("GDK_PIXBUF_MODULE_FILE"),
            remove("GTK_PATH"),
            set("PATH", "/usr/local/bin:/usr/bin:"),
            set("XDG_DATA_DIRS", "/usr/share"),
            remove("LD_LIBRARY_PATH"),
            remove("SOME_FLAGS"),
        ]
    );
    // Without a mount only the runtime variables go.
    let env = vec![
        ("APPDIR".to_owned(), "/x".to_owned()),
        ("PATH".to_owned(), "/usr/bin".to_owned()),
    ];
    assert_eq!(env_fixes(env, &[]), vec![remove("APPDIR")]);
}

/// The real launch starts the exe with the wait flag, without the classic exe variable, the
/// AppImage variables, or variables pointing into the old mount.
#[cfg(unix)]
#[test]
fn switch_back_launch_starts_the_exe_detached() {
    use std::os::unix::fs::PermissionsExt;
    let data = dir("launch");
    let marker = data.join("started");
    let script = data.join("classic.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$TROUPE_RUNE_HANDOFF_WAIT:${{TROUPE_CLASSIC_EXE:-unset}}:${{APPDIR:-unset}}:${{APPIMAGE:-unset}}\" > '{}'\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    super::launch(&Pending {
        exe: script.clone(),
        stale: vec![],
    })
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !std::fs::read_to_string(&marker).is_ok_and(|t| t.ends_with('\n'))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap().trim(),
        "1:unset:unset:unset"
    );
}

#[test]
fn the_launch_itself_cleans_the_variables_it_inherits() {
    let pending = Pending { exe: "/opt/troupe".into(), stale: vec!["/tmp/.mount_old".into()] };
    let inherited = [("PATH", "/tmp/.mount_old/usr/bin:/usr/local/bin:/usr/bin"), ("GTK_PATH", "/tmp/.mount_old/gtk"), ("HOME", "/home/u")];
    let command = super::launch_command_from(&pending, &[], inherited.into_iter().map(|(name, value)| (name.into(), value.into())));
    let given = |wanted: &str| command.get_envs().find(|(name, _)| *name == wanted).map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()));
    assert_eq!(given("PATH"), Some(Some("/usr/local/bin:/usr/bin".to_owned())), "the rest of it stays");
    assert_eq!(given("GTK_PATH"), Some(None), "nothing is left of it");
    assert_eq!(given("HOME"), None, "it is inherited as it is");
}
