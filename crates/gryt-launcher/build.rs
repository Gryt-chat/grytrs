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
    let icon = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("../gryt-desktop/assets/gryt.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe not found, so GrytRS.exe has no icon");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let script = out.join("launcher.rc");
    std::fs::write(&script, format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "\\\\"))).expect("write the rc");
    let res = out.join("launcher.res");
    match Command::new(&rc).arg("/nologo").arg("/fo").arg(&res).arg(&script).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", res.display()),
        other => println!("cargo:warning=rc.exe failed ({other:?}), so GrytRS.exe has no icon"),
    }
}
