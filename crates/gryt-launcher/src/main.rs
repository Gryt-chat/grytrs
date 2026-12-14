#![cfg_attr(windows, windows_subsystem = "windows")]

const MAGIC: &[u8; 10] = b"GRYTSETUP1";
const APP_EXE: &str = "gryt-desktop.exe";
// A version that fails to stay up this many starts running is rolled back on the next one.
const TRIES: u32 = 2;

// A setup is the launcher with `[zip][version][u32 version len][u64 zip len][MAGIC]` appended.
fn split(file: &[u8]) -> Option<(&[u8], &[u8], &str)> {
    let rest = file.strip_suffix(MAGIC.as_slice())?;
    let (rest, zip_len) = rest.split_at_checked(rest.len().checked_sub(8)?)?;
    let zip_len = usize::try_from(u64::from_le_bytes(zip_len.try_into().ok()?)).ok()?;
    let (rest, version_len) = rest.split_at_checked(rest.len().checked_sub(4)?)?;
    let version_len = u32::from_le_bytes(version_len.try_into().ok()?) as usize;
    let (rest, version) = rest.split_at_checked(rest.len().checked_sub(version_len)?)?;
    let (exe, zip) = rest.split_at_checked(rest.len().checked_sub(zip_len)?)?;
    let version = std::str::from_utf8(version).ok().filter(|v| valid_version(v))?;
    (!exe.is_empty() && !zip.is_empty()).then_some((exe, zip, version))
}

fn append(exe: &[u8], zip: &[u8], version: &str) -> Vec<u8> {
    [exe, zip, version.as_bytes(), &(version.len() as u32).to_le_bytes(), &(zip.len() as u64).to_le_bytes(), MAGIC].concat()
}

// The version names a folder, so it can't carry a path or a drive.
fn valid_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')) && !v.contains("..")
}

// A shortcut stores its target as UTF-16, and sometimes also in the ANSI code page.
fn mentions(file: &[u8], path: &str) -> bool {
    let wide: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
    !path.is_empty() && (file.windows(wide.len()).any(|w| w == wide) || file.windows(path.len()).any(|w| w == path.as_bytes()))
}

#[derive(Debug, PartialEq)]
enum Trial {
    Run(Option<u32>),
    RollBack,
}

fn trial(tries: Option<u32>) -> Trial {
    match tries {
        None => Trial::Run(None),
        Some(n) if n >= TRIES => Trial::RollBack,
        Some(n) => Trial::Run(Some(n + 1)),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("GrytRS.exe is the Windows launcher");
}

#[cfg(windows)]
fn main() {
    win::main();
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const NO_WINDOW: u32 = 0x0800_0000;
    const ACTIVATOR: &str = "{677B9F6F-6F81-4A48-B8E7-A0100A0980E5}";
    const UNINSTALL: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\GrytRS";
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const RUN_NAME: &str = "chat.gryt.rs";

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }

    pub fn main() {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        let quiet = args.iter().any(|a| a == "--quiet");
        let done = match args.first().and_then(|a| a.to_str()) {
            Some("--uninstall") => uninstall(quiet),
            Some("--make-setup") => make_setup(&args[1..]),
            _ => match own_payload() {
                Some(file) => match split(&file) {
                    Some((exe, zip, version)) => install(exe, zip, version, quiet),
                    None => Err("This setup is damaged. Download it again.".into()),
                },
                None => launch(&args),
            },
        };
        if let Err(e) = done {
            if quiet {
                eprintln!("{e}");
            } else {
                message(&e, 0x10);
            }
            std::process::exit(1);
        }
    }

    fn message(text: &str, kind: u32) -> i32 {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("GrytRS").as_ptr(), kind) }
    }

    fn own_payload() -> Option<Vec<u8>> {
        use std::io::{Read as _, Seek as _, SeekFrom};
        let mut f = std::fs::File::open(std::env::current_exe().ok()?).ok()?;
        let mut tail = [0u8; MAGIC.len()];
        f.seek(SeekFrom::End(-(MAGIC.len() as i64))).ok()?;
        f.read_exact(&mut tail).ok()?;
        if &tail != MAGIC {
            return None;
        }
        std::fs::read(std::env::current_exe().ok()?).ok()
    }

    fn here() -> Result<PathBuf, String> {
        std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).ok_or_else(|| "Can't find where GrytRS is installed.".into())
    }

    fn read(path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| valid_version(s))
    }

    fn put(root: &Path, key: &str, value: &str) -> std::io::Result<()> {
        let temp = root.join(format!("{key}.new"));
        std::fs::write(&temp, value)?;
        std::fs::rename(temp, root.join(key))
    }

    fn launch(args: &[OsString]) -> Result<(), String> {
        let root = here()?;
        let installed = |key: &str| read(&root.join(key)).filter(|v| root.join(format!("app-{v}")).join(APP_EXE).is_file());
        let previous = installed("previous");
        let mut version = match installed("current") {
            Some(v) => v,
            None => {
                let p = previous.clone().ok_or("GrytRS isn't installed properly. Run its setup again.")?;
                let _ = std::fs::remove_file(root.join("trial"));
                let _ = put(&root, "current", &p);
                p
            }
        };
        let tries = std::fs::read_to_string(root.join("trial")).ok().and_then(|s| s.trim().parse().ok());
        match trial(tries) {
            Trial::Run(Some(n)) => {
                let _ = put(&root, "trial", &n.to_string());
            }
            Trial::Run(None) => {}
            Trial::RollBack => {
                let _ = std::fs::remove_file(root.join("trial"));
                if let Some(previous) = previous.filter(|p| *p != version) {
                    let _ = put(&root, "skip", &version);
                    let _ = put(&root, "current", &previous);
                    version = previous;
                }
            }
        }
        let dir = root.join(format!("app-{version}"));
        Command::new(dir.join(APP_EXE)).args(args).current_dir(&dir).spawn().map(drop).map_err(|e| format!("GrytRS {version} wouldn't start: {e}"))
    }

    fn install(exe: &[u8], zip: &[u8], version: &str, quiet: bool) -> Result<(), String> {
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("No local app data folder.")?).join("Programs").join("GrytRS");
        std::fs::create_dir_all(&root).map_err(|e| format!("Can't create {}: {e}", root.display()))?;
        let dir = root.join(format!("app-{version}"));
        let staging = root.join(format!("app-{version}.tmp"));
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir(&staging).map_err(|e| e.to_string())?;
        let package = root.join(format!("app-{version}.zip"));
        std::fs::write(&package, zip).map_err(|e| e.to_string())?;
        let unpacked = unzip(&package, &staging);
        let _ = std::fs::remove_file(&package);
        if !unpacked || !staging.join(APP_EXE).is_file() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("This setup didn't unpack. Download it again.".into());
        }
        if dir.exists() && std::fs::remove_dir_all(&dir).is_err() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("GrytRS {version} is running. Quit it, then run the setup again."));
        }
        std::fs::rename(&staging, &dir).map_err(|e| e.to_string())?;
        let launcher = root.join("GrytRS.exe");
        let fresh = root.join("GrytRS.exe.new");
        std::fs::write(&fresh, exe).map_err(|e| e.to_string())?;
        if std::fs::rename(&fresh, &launcher).is_err() && !launcher.is_file() {
            return Err("Can't put GrytRS.exe in place.".into());
        }
        let _ = std::fs::remove_file(&fresh);
        if let Some(old) = read(&root.join("current")).filter(|o| o != version) {
            let _ = std::fs::write(root.join("previous"), old);
        }
        std::fs::write(root.join("current"), version).map_err(|e| e.to_string())?;
        for marker in ["trial", "skip"] {
            let _ = std::fs::remove_file(root.join(marker));
        }
        register_uninstall(&root, version);
        if !quiet {
            Command::new(&launcher).current_dir(&root).spawn().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn unzip(zip: &Path, into: &Path) -> bool {
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
        Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(into).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success())
    }

    fn reg(args: &[&str]) -> bool {
        Command::new("reg").args(args).creation_flags(NO_WINDOW).output().is_ok_and(|o| o.status.success())
    }

    fn reg_value(key: &str, name: Option<&str>) -> Option<String> {
        let mut cmd = Command::new("reg");
        cmd.args(["query", key]).creation_flags(NO_WINDOW);
        match name {
            Some(n) => cmd.args(["/v", n]),
            None => cmd.arg("/ve"),
        };
        let out = cmd.output().ok().filter(|o| o.status.success())?;
        String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
    }

    fn register_uninstall(root: &Path, version: &str) {
        let launcher = root.join("GrytRS.exe").display().to_string();
        let uninstall = format!("\"{launcher}\" --uninstall");
        let location = root.display().to_string();
        for (name, value) in [("DisplayName", "GrytRS"), ("Publisher", "Gryt"), ("DisplayVersion", version), ("DisplayIcon", &launcher), ("InstallLocation", &location), ("UninstallString", &uninstall)] {
            reg(&["add", UNINSTALL, "/v", name, "/d", value, "/f"]);
        }
        for name in ["NoModify", "NoRepair"] {
            reg(&["add", UNINSTALL, "/v", name, "/t", "REG_DWORD", "/d", "1", "/f"]);
        }
    }

    fn uninstall(quiet: bool) -> Result<(), String> {
        let root = here()?;
        const YES: i32 = 6;
        if !quiet && message("Remove GrytRS from this PC?\n\nYour accounts, messages and settings stay, so installing it again picks up where you left off.", 0x24) != YES {
            return Ok(());
        }
        let apps: Vec<PathBuf> = std::fs::read_dir(&root).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-")) && p.is_dir()).collect();
        for app in &apps {
            let aside = app.with_extension("removing");
            if std::fs::rename(app, &aside).is_err() {
                return Err("GrytRS is running. Quit it, then remove it again.".into());
            }
        }
        let ours = |v: Option<String>| v.is_some_and(|v| v.to_lowercase().contains(&root.display().to_string().to_lowercase()));
        if ours(reg_value(RUN, Some(RUN_NAME))) {
            reg(&["delete", RUN, "/v", RUN_NAME, "/f"]);
            reg(&["delete", APPROVED, "/v", RUN_NAME, "/f"]);
        }
        if ours(reg_value(r"HKCU\Software\Classes\gryt\shell\open\command", None)) {
            reg(&["delete", r"HKCU\Software\Classes\gryt", "/f"]);
        }
        let server = format!(r"HKCU\Software\Classes\CLSID\{ACTIVATOR}");
        if ours(reg_value(&format!(r"{server}\LocalServer32"), None)) {
            reg(&["delete", &server, "/f"]);
            reg(&["delete", r"HKCU\Software\Classes\AppUserModelId\Gryt.Desktop", "/f"]);
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let link = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\GrytRS.lnk");
            if std::fs::read(&link).is_ok_and(|bytes| mentions(&bytes, &root.display().to_string())) {
                let _ = std::fs::remove_file(link);
            }
        }
        reg(&["delete", UNINSTALL, "/f"]);
        // The running launcher can't delete itself, so a hidden shell removes the folder once it has exited.
        let line = format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", root.display());
        Command::new("cmd").raw_arg(line).creation_flags(NO_WINDOW).spawn().map(drop).map_err(|e| e.to_string())
    }

    fn make_setup(args: &[OsString]) -> Result<(), String> {
        let [zip, version, out] = args else { return Err("usage: GrytRS.exe --make-setup <zip> <version> <out>".into()) };
        let version = version.to_str().filter(|v| valid_version(v)).ok_or("not a version")?;
        let me = std::fs::read(std::env::current_exe().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let exe = split(&me).map_or(me.as_slice(), |(exe, _, _)| exe);
        let zip = std::fs::read(zip).map_err(|e| e.to_string())?;
        std::fs::write(out, append(exe, &zip, version)).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_splits_back_into_its_parts() {
        let file = append(b"MZ launcher", b"PK zip bytes", "1.2.0-beta.3");
        assert_eq!(split(&file), Some((&b"MZ launcher"[..], &b"PK zip bytes"[..], "1.2.0-beta.3")));
        assert_eq!(split(b"MZ launcher with no payload"), None);
        assert_eq!(split(&file[..file.len() - 1]), None);
        assert_eq!(split(&append(b"MZ", b"", "1.0.0")), None);
        assert_eq!(split(&append(b"", b"PK", "1.0.0")), None);
    }

    #[test]
    fn lengths_past_the_start_of_the_file_are_refused() {
        let mut file = append(b"MZ", b"PK", "1.0.0");
        let at = file.len() - MAGIC.len() - 8;
        file[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(split(&file), None);
    }

    #[test]
    fn a_version_can_only_name_a_plain_folder() {
        for ok in ["1.2.0", "0.2.0-beta.1", "1.0.0+build.5"] {
            assert!(valid_version(ok), "{ok}");
        }
        for bad in ["", "..", "1.0/../x", r"1.0\x", "C:", "1.0 0", "1..0"] {
            assert!(!valid_version(bad), "{bad}");
        }
        assert_eq!(split(&append(b"MZ", b"PK", "../evil")), None);
    }

    #[test]
    fn only_a_shortcut_into_the_install_is_ours() {
        let root = r"C:\Users\x\AppData\Local\Programs\GrytRS";
        let wide: Vec<u8> = format!(r"{root}\GrytRS.exe").encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(mentions(&[b"L\0\0\0".as_slice(), &wide].concat(), root));
        assert!(mentions(format!("xx{root}\\GrytRS.exe").as_bytes(), root));
        assert!(!mentions(b"C:\\Program Files\\Gryt\\Gryt.exe", root));
        assert!(!mentions(b"anything", ""));
    }

    #[test]
    fn a_new_version_gets_two_starts_before_it_is_rolled_back() {
        assert_eq!(trial(None), Trial::Run(None));
        assert_eq!(trial(Some(0)), Trial::Run(Some(1)));
        assert_eq!(trial(Some(1)), Trial::Run(Some(2)));
        assert_eq!(trial(Some(2)), Trial::RollBack);
    }
}
