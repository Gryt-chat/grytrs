// Embeds the app icon and version text on Windows with the SDK's own rc.exe, so
// no crate is needed for it. Without rc.exe the build still works, iconless.

use std::path::PathBuf;
use std::process::Command;

fn rc_exe() -> Option<PathBuf> {
    if let Some(rc) = std::env::var_os("RC") {
        return Some(rc.into());
    }
    let bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&bin).ok()?.flatten().map(|e| e.path()).filter(|p| p.join(r"x64\rc.exe").exists()).collect();
    versions.sort();
    versions.pop().map(|v| v.join(r"x64\rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=assets/gryt.rc");
    println!("cargo:rerun-if-changed=assets/gryt.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe not found, so the exe has no icon");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("gryt.res");
    let status = Command::new(&rc).arg("/nologo").arg("/fo").arg(&out).arg("assets/gryt.rc").status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", out.display()),
        other => println!("cargo:warning=rc.exe failed ({other:?}), so the exe has no icon"),
    }
}
