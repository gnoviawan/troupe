//! Embeds the Troupe icon in `troupe-rune.exe` as icon resource 1, which Explorer shows and
//! `main` hands to Rune for the window and the taskbar. Other targets embed nothing.

use std::path::{Path, PathBuf};

fn main() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).expect("apps/rune/crates/desktop sits four levels down");
    let icon = repo.join("src-tauri").join("icons").join("icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("troupe-rune.rc");
    let quoted = icon.display().to_string().replace('\\', "\\\\");
    std::fs::write(&rc, format!("1 ICON \"{quoted}\"\n")).expect("write troupe-rune.rc");
    embed_resource::compile(&rc, embed_resource::NONE).manifest_required().expect("embed the Troupe icon");
}
