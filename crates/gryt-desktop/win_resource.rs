// Shared by gryt-desktop's and gryt-launcher's build.rs through include!, so both exes say the same.
fn rc_exe() -> Option<std::path::PathBuf> {
    if let Some(rc) = std::env::var_os("RC") {
        return Some(rc.into());
    }
    let bin = std::path::PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<std::path::PathBuf> = std::fs::read_dir(&bin).ok()?.flatten().map(|e| e.path()).filter(|p| p.join(r"x64\rc.exe").exists()).collect();
    versions.sort();
    versions.pop().map(|v| v.join(r"x64\rc.exe"))
}

// Icon 1 is the one GPUI's window class and Explorer load. The strings are what Properties, Task Manager and SmartScreen show.
fn resource_script(icon: &std::path::Path, file: &str, version: &str) -> String {
    let mut n = [0u16; 3];
    for (slot, part) in n.iter_mut().zip(version.split(['-', '+']).next().unwrap_or("").split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    let icon = icon.display().to_string().replace('\\', "\\\\");
    let [a, b, c] = n;
    format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "GrytRS"
      VALUE "ProductName", "GrytRS"
      VALUE "CompanyName", "Gryt Chat"
      VALUE "LegalCopyright", "Copyright © 2022-2026 Gryt Chat"
      VALUE "LegalTrademarks", "Gryt Chat is a trademark of Gryt Chat"
      VALUE "OriginalFilename", "{file}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

fn embed_resource(icon: &std::path::Path, file: &str, version: &str) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe not found, so {file} has no icon or details");
        return;
    };
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let script = out.join("app.rc");
    std::fs::write(&script, resource_script(icon, file, version)).expect("write the rc");
    let res = out.join("app.res");
    match std::process::Command::new(&rc).args(["/nologo", "/c65001", "/fo"]).arg(&res).arg(&script).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", res.display()),
        other => println!("cargo:warning=rc.exe failed ({other:?}), so {file} has no icon or details"),
    }
}
