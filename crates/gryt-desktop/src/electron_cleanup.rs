use std::path::{Path, PathBuf};

use serde_json::{json, Value};

const NOTE: &str = "electron-handover.json";
const KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const DISPLAY_NAME: &str = "Gryt Chat";

#[derive(Debug, Clone, PartialEq, Default)]
struct Uninstall {
    quiet: Option<String>,
    plain: Option<String>,
}

fn uninstall_entry(reg_output: &str) -> Option<Uninstall> {
    let mut found = None;
    let mut current = (false, Uninstall::default());
    for line in reg_output.lines().chain(["HKEY_END"]) {
        if line.starts_with("HKEY_") {
            if current.0 {
                found = Some(current.1.clone());
            }
            current = (false, Uninstall::default());
            continue;
        }
        let mut parts = line.trim().splitn(3, "    ");
        let (Some(name), Some(_), Some(data)) = (parts.next(), parts.next(), parts.next()) else { continue };
        match name {
            "DisplayName" => current.0 = data.trim() == DISPLAY_NAME,
            "QuietUninstallString" => current.1.quiet = Some(data.trim().to_string()),
            "UninstallString" => current.1.plain = Some(data.trim().to_string()),
            _ => {}
        }
    }
    found
}

fn split_command(command: &str) -> Option<(PathBuf, Vec<String>)> {
    let command = command.trim();
    let (program, rest) = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => command.split_once(' ').unwrap_or((command, "")),
    };
    Some((PathBuf::from(program), rest.split_whitespace().map(str::to_string).collect()))
}

// Only electron-builder's own uninstaller, so a tampered entry can't make GrytRS run something else.
fn uninstaller(entry: &Uninstall) -> Option<(PathBuf, Vec<String>)> {
    let (program, mut args) = match (&entry.quiet, &entry.plain) {
        (Some(q), _) => split_command(q)?,
        (None, Some(p)) => split_command(p)?,
        _ => return None,
    };
    let name = program.to_string_lossy().rsplit(['\\', '/']).next()?.to_lowercase();
    if !(name.starts_with("uninstall") && name.ends_with(".exe")) {
        return None;
    }
    if !args.iter().any(|a| a == "/S") {
        args.push("/S".into());
    }
    Some((program, args))
}

#[cfg(windows)]
fn installed() -> Option<Uninstall> {
    use std::os::windows::process::CommandExt as _;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall", "/s"])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    uninstall_entry(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "macos")]
fn app_bundle() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let places = [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))];
    places.into_iter().flatten().map(|d| d.join(format!("{DISPLAY_NAME}.app"))).find(|app| {
        std::fs::read(app.join("Contents/Info.plist")).is_ok_and(|plist| plist.windows(13).any(|w| w == b"com.gryt.chat"))
    })
}

fn electron_installed() -> bool {
    #[cfg(windows)]
    return installed().is_some();
    #[cfg(target_os = "macos")]
    return app_bundle().is_some();
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

pub fn data_folder() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let places: Vec<PathBuf> = std::env::var_os("HOME")
        .map(|h| ["Gryt Chat", "gryt-chat"].iter().map(|n| Path::new(&h).join("Library/Application Support").join(n)).collect())
        .unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    let places: Vec<PathBuf> = crate::local_store::root().map(|r| vec![r.join("gryt-chat")]).unwrap_or_default();
    places.into_iter().find(|p| looks_like_electron(p))
}

fn looks_like_electron(folder: &Path) -> bool {
    folder.join("gryt-global.json").is_file() || folder.join("Local State").is_file()
}

#[derive(Debug, PartialEq)]
enum Sweep {
    Wait,
    Delete(PathBuf),
    Forget,
}

fn decide(note: &Value, now: i64, electron_back: bool) -> Sweep {
    let (Some(folder), Some(after)) = (note["folder"].as_str(), note["after"].as_i64()) else { return Sweep::Forget };
    match (electron_back, now >= after) {
        (true, _) => Sweep::Forget,
        (false, false) => Sweep::Wait,
        (false, true) if looks_like_electron(Path::new(folder)) => Sweep::Delete(folder.into()),
        (false, true) => Sweep::Forget,
    }
}

fn note_path() -> Option<PathBuf> {
    crate::local_store::root().map(|r| r.join("gryt-rs").join(NOTE))
}

pub fn sweep() {
    let Some(path) = note_path() else { return };
    let Some(note) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return };
    match decide(&note, crate::now_ms(), electron_installed()) {
        Sweep::Wait => {}
        Sweep::Forget => drop(std::fs::remove_file(&path)),
        Sweep::Delete(folder) => match std::fs::remove_dir_all(&folder) {
            Ok(()) => {
                println!("handover removed the Electron app's old folder");
                let _ = std::fs::remove_file(&path);
            }
            Err(e) => eprintln!("handover couldn't remove the Electron app's old folder: {e}"),
        },
    }
}

fn wait_for_exit(pid: u32, within: std::time::Duration) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let done = WaitForSingleObject(process, within.as_millis().min(u32::MAX as u128) as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        done
    }
    #[cfg(unix)]
    {
        let until = std::time::Instant::now() + within;
        while unsafe { libc::kill(pid as i32, 0) } == 0 {
            if std::time::Instant::now() > until {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        true
    }
}

fn remove_program() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let Some(entry) = installed() else { return Ok(()) };
        let (program, args) = uninstaller(&entry).ok_or("its uninstall entry doesn't name its uninstaller")?;
        if !program.is_file() {
            return Err("its uninstaller is gone".into());
        }
        let status = std::process::Command::new(&program).args(&args).creation_flags(0x0800_0000).status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("its uninstaller exited with {status}"));
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(app) = app_bundle() {
        let trash = std::env::var_os("HOME").map(|h| Path::new(&h).join(".Trash")).ok_or("no home folder")?;
        let to = trash.join(format!("{DISPLAY_NAME} {}.app", crate::now_ms()));
        std::fs::rename(&app, to).map_err(|e| format!("couldn't move it to the Trash: {e}"))?;
    }
    Ok(())
}

pub fn after(pid: u32) {
    crate::handover_import::finished();
    if !wait_for_exit(pid, std::time::Duration::from_secs(120)) {
        eprintln!("handover the Electron app is still running, so it stays installed");
        return;
    }
    match remove_program() {
        Ok(()) => println!("handover removed the Electron app"),
        Err(e) => eprintln!("handover couldn't remove the Electron app: {e}"),
    }
    #[cfg(any(windows, target_os = "linux"))]
    if let Err(e) = crate::links::register() {
        eprintln!("link     could not register gryt://: {e}");
    }
    if let (Some(folder), Some(path)) = (data_folder(), note_path()) {
        let note = json!({ "folder": folder, "after": crate::now_ms() + KEEP_MS });
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = crate::local_store::write_atomically(&path, &note.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REG: &str = "\r
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Other\r
    DisplayName    REG_SZ    Something Else\r
    UninstallString    REG_SZ    \"C:\\x\\Uninstall Other.exe\"\r
\r
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\5b2c\r
    DisplayName    REG_SZ    Gryt Chat\r
    QuietUninstallString    REG_SZ    \"C:\\Programs\\gryt-chat\\Uninstall Gryt Chat.exe\" /currentuser /S\r
    UninstallString    REG_SZ    \"C:\\Programs\\gryt-chat\\Uninstall Gryt Chat.exe\" /currentuser\r
";

    #[test]
    fn the_gryt_chat_entry_is_found_among_the_others() {
        let entry = uninstall_entry(REG).unwrap();
        assert_eq!(entry.quiet.as_deref(), Some("\"C:\\Programs\\gryt-chat\\Uninstall Gryt Chat.exe\" /currentuser /S"));
        assert!(uninstall_entry(&REG.replace("Gryt Chat\r", "Gryt Chat Beta\r")).is_none());
    }

    #[test]
    fn the_uninstaller_runs_quietly_and_only_if_it_is_one() {
        let entry = uninstall_entry(REG).unwrap();
        let (program, args) = uninstaller(&entry).unwrap();
        assert!(program.to_string_lossy().ends_with("\\Uninstall Gryt Chat.exe"));
        assert_eq!(args, ["/currentuser", "/S"]);
        let plain = Uninstall { quiet: None, plain: entry.plain.clone() };
        assert_eq!(uninstaller(&plain).unwrap().1, ["/currentuser", "/S"]);
        let other = Uninstall { quiet: Some("\"C:\\Windows\\cmd.exe\" /c del".into()), plain: None };
        assert!(uninstaller(&other).is_none());
        assert!(uninstaller(&Uninstall::default()).is_none());
    }

    #[test]
    fn the_old_folder_goes_after_a_week_unless_electron_came_back() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gryt-global.json"), "{}").unwrap();
        let note = json!({ "folder": dir.path(), "after": 1000 });
        assert_eq!(decide(&note, 999, false), Sweep::Wait);
        assert_eq!(decide(&note, 1000, false), Sweep::Delete(dir.path().to_path_buf()));
        assert_eq!(decide(&note, 1000, true), Sweep::Forget);
        assert_eq!(decide(&json!({ "folder": "/nowhere/gryt-chat", "after": 1 }), 5, false), Sweep::Forget);
        assert_eq!(decide(&json!({}), 5, false), Sweep::Forget);
    }
}
