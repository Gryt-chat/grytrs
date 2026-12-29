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

// Appended: with_extension would turn both app-0.1.0 and app-0.1.1 into app-0.1.removing.
fn set_aside(app: &std::path::Path) -> std::path::PathBuf {
    let mut name = app.as_os_str().to_owned();
    name.push(".removing");
    name.into()
}

fn stale_apps<'a>(names: impl IntoIterator<Item = &'a str>, keep: &[&str]) -> Vec<&'a str> {
    names
        .into_iter()
        .filter(|n| n.strip_prefix("app-").is_some_and(|v| ![".tmp", ".removing", ".zip"].iter().any(|s| v.ends_with(s)) && !keep.contains(&v)))
        .collect()
}

// Semver order: build metadata ignored, a release beats its own prereleases.
fn newer(a: &str, b: &str) -> bool {
    use std::cmp::Ordering;
    fn part(x: &str, y: &str) -> Ordering {
        match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        }
    }
    let split = |v: &str| {
        let v = v.split('+').next().unwrap_or("");
        let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p.to_string())));
        (core.split('.').map(str::to_string).collect::<Vec<_>>(), pre)
    };
    let ((ca, pa), (cb, pb)) = (split(a), split(b));
    let dotted = |x: &[String], y: &[String]| x.iter().zip(y).map(|(x, y)| part(x, y)).find(|o| o.is_ne()).unwrap_or(x.len().cmp(&y.len()));
    let order = dotted(&ca, &cb).then_with(|| match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => dotted(&x.split('.').map(str::to_string).collect::<Vec<_>>(), &y.split('.').map(str::to_string).collect::<Vec<_>>()),
    });
    order.is_gt()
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

    // An app is about 100 MB unpacked.
    const UNPACKED_MAX: usize = 1024 * 1024 * 1024;
    const NO_WINDOW: u32 = 0x0800_0000;
    const ACTIVATOR: &str = "{677B9F6F-6F81-4A48-B8E7-A0100A0980E5}";
    const UNINSTALL: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\GrytRS";
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const RUN_NAME: &str = "chat.gryt.rs";
    const PUBLISHER: &str = "Gryt Chat";
    const SITE: &str = "https://gryt.chat";
    const LINK: &str = "GrytRS.lnk";
    const REMOVE_ENV: &str = "GRYT_RS_REMOVE_DIR";

    type Hwnd = *mut core::ffi::c_void;

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
        private: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, kind: u32) -> i32;
        fn SetProcessDPIAware() -> i32;
        fn GetDpiForSystem() -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: Hwnd, instance: Hwnd, param: Hwnd) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Hwnd;
        fn Process32FirstW(snapshot: Hwnd, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: Hwnd, entry: *mut ProcessEntry) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Hwnd;
        fn QueryFullProcessImageNameW(process: Hwnd, flags: u32, name: *mut u16, len: *mut u32) -> i32;
        fn TerminateProcess(process: Hwnd, code: u32) -> i32;
        fn CloseHandle(handle: Hwnd) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateFontW(h: i32, w: i32, esc: i32, orient: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Hwnd;
        fn DeleteObject(object: Hwnd) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    // Runs `work` off the UI thread, and only shows "Installing GrytRS…" if it takes long enough to notice.
    fn with_progress<T: Send>(work: impl FnOnce() -> T + Send) -> T {
        std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            scope.spawn(move || tx.send(work()));
            if let Ok(done) = rx.recv_timeout(std::time::Duration::from_millis(300)) {
                return done;
            }
            let (window, font) = unsafe {
                SetProcessDPIAware();
                let scale = |px: i32| px * GetDpiForSystem() as i32 / 96;
                let (w, h) = (scale(320), scale(90));
                let (x, y) = ((GetSystemMetrics(0) - w) / 2, (GetSystemMetrics(1) - h) / 2);
                // WS_POPUP | WS_VISIBLE | WS_BORDER, with SS_CENTER | SS_CENTERIMAGE on the static control.
                let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("Installing GrytRS\u{2026}").as_ptr(), 0x9080_0201, x, y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
                let font = CreateFontW(-scale(15), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
                SendMessageW(window, 0x0030, font as usize, 1);
                (window, font)
            };
            loop {
                let mut msg = Msg { hwnd: std::ptr::null_mut(), message: 0, wparam: 0, lparam: 0, time: 0, pt: [0; 2], private: 0 };
                while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1) } != 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                if let Ok(done) = rx.recv_timeout(std::time::Duration::from_millis(15)) {
                    unsafe {
                        DestroyWindow(window);
                        DeleteObject(font);
                    }
                    return done;
                }
            }
        })
    }

    // The app is a grandchild of whatever the user clicked, and Windows only lets that first process take focus.
    fn pass_focus_on() {
        unsafe { AllowSetForegroundWindow(u32::MAX) };
    }

    pub fn main() {
        pass_focus_on();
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

    fn install_root() -> Result<PathBuf, String> {
        Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("No local app data folder.")?).join("Programs").join("GrytRS"))
    }

    // A bare "reg" or "cmd" would be looked up next to the setup first, which is usually Downloads.
    fn system32(exe: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(exe)
    }

    fn here() -> Result<PathBuf, String> {
        std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).ok_or_else(|| "Can't find where GrytRS is installed.".into())
    }

    fn same_dir(a: &Path, b: &Path) -> bool {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
            _ => false,
        }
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
            // The portable zip has the app right beside this launcher, with no versions to pick from.
            None if previous.is_none() && root.join(APP_EXE).is_file() => {
                pass_focus_on();
                return Command::new(root.join(APP_EXE)).args(args).current_dir(&root).spawn().map(drop).map_err(|e| format!("GrytRS wouldn't start: {e}"));
            }
            None => {
                let p = previous.clone().ok_or("GrytRS isn't installed properly. Run its setup again.")?;
                let _ = std::fs::remove_file(root.join("trial"));
                let _ = put(&root, "current", &p);
                p
            }
        };
        // With the app already up this start only hands it a link. A restart from the app is a real start while the old copy quits.
        let handing_over = std::env::var_os("GRYT_RS_RESTARTED").is_none() && close_all(running_from(&root, true), false) > 0;
        let tries = std::fs::read_to_string(root.join("trial")).ok().and_then(|s| s.trim().parse().ok()).filter(|_| !handing_over);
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
        pass_focus_on();
        Command::new(dir.join(APP_EXE)).args(args).current_dir(&dir).spawn().map_err(|e| format!("GrytRS {version} wouldn't start: {e}"))?;
        // An update or a rollback changed the version, so Apps and features catches up once the app is on its way.
        if read(&root.join("listed")).as_deref() != Some(version.as_str()) && reg_value(UNINSTALL, Some("UninstallString")).is_some() {
            register_uninstall(&root, &version);
        }
        Ok(())
    }

    fn install(exe: &[u8], zip: &[u8], version: &str, quiet: bool) -> Result<(), String> {
        let root = install_root()?;
        let current = read(&root.join("current")).filter(|v| root.join(format!("app-{v}")).join(APP_EXE).is_file());
        // Running an old setup again must not undo an update, so an install that's as new just opens.
        if current.as_deref().is_some_and(|c| !newer(version, c)) {
            if !quiet {
                pass_focus_on();
                Command::new(root.join("GrytRS.exe")).current_dir(&root).spawn().map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        std::fs::create_dir_all(&root).map_err(|e| format!("Can't create {}: {e}", root.display()))?;
        let dir = root.join(format!("app-{version}"));
        let staging = root.join(format!("app-{version}.tmp"));
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir(&staging).map_err(|e| e.to_string())?;
        let package = root.join(format!("app-{version}.zip"));
        let unpacked = with_progress(|| {
            let tar = if gryt_xz::is_xz(zip) { gryt_xz::unpack(zip, UNPACKED_MAX).ok() } else { None };
            let unpacked = std::fs::write(&package, tar.as_deref().unwrap_or(zip)).is_ok() && unzip(&package, &staging);
            let _ = std::fs::remove_file(&package);
            unpacked
        });
        if !unpacked || !staging.join(APP_EXE).is_file() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("This setup didn't unpack. Download it again.".into());
        }
        with_progress(|| quit_running(&root, &staging));
        if read(&root.join("current")).is_some_and(|c| !newer(version, &c)) {
            let _ = std::fs::remove_dir_all(&staging);
            if !quiet {
                pass_focus_on();
                Command::new(root.join("GrytRS.exe")).current_dir(&root).spawn().map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        if dir.exists() && std::fs::remove_dir_all(&dir).is_err() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("GrytRS {version} is running. Quit it, then run the setup again."));
        }
        std::fs::rename(&staging, &dir).map_err(|e| e.to_string())?;
        let launcher = root.join("GrytRS.exe");
        let next = root.join("GrytRS.exe.new");
        std::fs::write(&next, exe).map_err(|e| e.to_string())?;
        if std::fs::rename(&next, &launcher).is_err() && !launcher.is_file() {
            return Err("Can't put GrytRS.exe in place.".into());
        }
        let _ = std::fs::remove_file(&next);
        if let Some(old) = read(&root.join("current")).filter(|o| o != version) {
            let _ = std::fs::write(root.join("previous"), old);
        }
        std::fs::write(root.join("current"), version).map_err(|e| e.to_string())?;
        let previous = read(&root.join("previous"));
        let names: Vec<String> = std::fs::read_dir(&root).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        for stale in stale_apps(names.iter().map(String::as_str), &[version, previous.as_deref().unwrap_or(version)]) {
            let _ = std::fs::remove_dir_all(root.join(stale));
        }
        for marker in ["trial", "skip"] {
            let _ = std::fs::remove_file(root.join(marker));
        }
        register_uninstall(&root, version);
        // The app writes the shortcuts, since the Start menu one carries its notification ids.
        let mut shortcuts = Command::new(dir.join(APP_EXE));
        shortcuts.arg("--install-shortcuts").current_dir(&dir).creation_flags(NO_WINDOW);
        if current.is_none() {
            shortcuts.arg("--desktop");
        }
        let _ = shortcuts.status();
        if !quiet {
            pass_focus_on();
            Command::new(&launcher).current_dir(&root).spawn().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    // Handles to every process started from the install folder: the app and its helpers.
    fn running_from(root: &Path, app_only: bool) -> Vec<Hwnd> {
        let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
        let prefix = format!("{}\\", norm(&root.display().to_string()));
        let app = format!("\\{}", APP_EXE.to_lowercase());
        let me = std::process::id();
        let mut found = Vec::new();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(2, 0);
            if snapshot as isize == -1 {
                return found;
            }
            let mut entry: ProcessEntry = std::mem::zeroed();
            entry.size = std::mem::size_of::<ProcessEntry>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more {
                let process = if entry.pid == me { std::ptr::null_mut() } else { OpenProcess(0x1001, 0, entry.pid) };
                if !process.is_null() {
                    let mut name = [0u16; 1024];
                    let mut len = name.len() as u32;
                    let path = (QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0).then(|| norm(&String::from_utf16_lossy(&name[..len as usize])));
                    let ours = path.is_some_and(|p| p.starts_with(&prefix) && (!app_only || p.ends_with(&app)));
                    if ours {
                        found.push(process);
                    } else {
                        CloseHandle(process);
                    }
                }
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        found
    }

    fn close_all(processes: Vec<Hwnd>, end: bool) -> usize {
        let n = processes.len();
        for p in processes {
            unsafe {
                if end {
                    TerminateProcess(p, 1);
                }
                CloseHandle(p);
            }
        }
        n
    }

    // A copy from 1.0.3 on quits when asked; an older or stuck one is ended after a few seconds.
    fn quit_running(root: &Path, staging: &Path) {
        if close_all(running_from(root, false), false) == 0 {
            return;
        }
        let _ = Command::new(staging.join(APP_EXE)).arg("--quit-running").current_dir(staging).creation_flags(NO_WINDOW).status();
        for _ in 0..50 {
            if close_all(running_from(root, false), false) == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        close_all(running_from(root, false), true);
        for _ in 0..30 {
            if close_all(running_from(root, false), false) == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    fn unzip(zip: &Path, into: &Path) -> bool {
        Command::new(system32("tar.exe")).arg("-xf").arg(zip).arg("-C").arg(into).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success())
    }

    fn reg(args: &[&str]) -> bool {
        Command::new(system32("reg.exe")).args(args).creation_flags(NO_WINDOW).output().is_ok_and(|o| o.status.success())
    }

    fn reg_value(key: &str, name: Option<&str>) -> Option<String> {
        let mut cmd = Command::new(system32("reg.exe"));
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
        for (name, value) in [("DisplayName", "GrytRS"), ("Publisher", PUBLISHER), ("DisplayVersion", version), ("DisplayIcon", &launcher), ("InstallLocation", &location), ("UninstallString", &uninstall), ("URLInfoAbout", SITE), ("HelpLink", SITE)] {
            reg(&["add", UNINSTALL, "/v", name, "/d", value, "/f"]);
        }
        let kb = std::fs::read_dir(root.join(format!("app-{version}"))).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>() / 1024;
        for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", kb)] {
            reg(&["add", UNINSTALL, "/v", name, "/t", "REG_DWORD", "/d", &value.to_string(), "/f"]);
        }
        let _ = std::fs::write(root.join("listed"), version);
    }

    fn uninstall(quiet: bool) -> Result<(), String> {
        let root = here()?;
        // The last step deletes this whole folder, so it has to be the one setup installs to.
        if !same_dir(&root, &install_root()?) || !root.join("current").is_file() {
            return Err(format!("{} isn't where GrytRS is installed, so nothing was removed.", root.display()));
        }
        const YES: i32 = 6;
        if !quiet && message("Remove GrytRS from this PC?\n\nYour accounts, messages and settings stay, so installing it again picks up where you left off.", 0x24) != YES {
            return Ok(());
        }
        let apps: Vec<PathBuf> = std::fs::read_dir(&root).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-")) && p.is_dir()).collect();
        let mut moved: Vec<(&PathBuf, PathBuf)> = Vec::new();
        for app in &apps {
            let aside = set_aside(app);
            if std::fs::rename(app, &aside).is_err() {
                for (app, aside) in moved.iter().rev() {
                    let _ = std::fs::rename(aside, app);
                }
                return Err("GrytRS is running. Quit it, then remove it again.".into());
            }
            moved.push((app, aside));
        }
        remove_server_program();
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
        let start = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs"));
        let desktop = reg_value(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", Some("Desktop")).map(PathBuf::from);
        let links = [start.as_ref().map(|s| s.join(LINK)), start.map(|s| s.join("Gryt.lnk")), desktop.map(|d| d.join(LINK))];
        for link in links.into_iter().flatten() {
            if std::fs::read(&link).is_ok_and(|bytes| mentions(&bytes, &root.display().to_string())) {
                let _ = std::fs::remove_file(link);
            }
        }
        reg(&["delete", UNINSTALL, "/f"]);
        // A hidden cmd removes the folder once this exits; the path goes in by env so cmd expands it once and a % stays literal.
        Command::new(system32("cmd.exe"))
            .env(REMOVE_ENV, &root)
            .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"%{REMOVE_ENV}%\""))
            .creation_flags(NO_WINDOW)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }

    // What the app downloaded to host servers. It lets go of the ports, and the servers' own folders stay.
    fn remove_server_program() {
        let folder = |k: &str, rest: &str| std::env::var_os(k).map(|v| PathBuf::from(v).join(rest));
        let (Some(dir), Some(servers)) = (folder("LOCALAPPDATA", r"Gryt\server"), folder("APPDATA", r"gryt-rs\gryt-servers")) else { return };
        let exe = dir.join("gryt-server.exe");
        if exe.is_file() {
            let _ = Command::new(exe).arg("host").arg(servers).arg("--remove").creation_flags(NO_WINDOW).status();
        }
        reg(&["delete", RUN, "/v", "chat.gryt.server", "/f"]);
        for _ in 0..20 {
            if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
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
    #[test]
    fn an_update_keeps_only_the_new_and_the_previous_app() {
        let names = ["app-1.0.4", "app-1.0.5", "app-1.0.6", "app-1.0.7.tmp", "app-1.0.3.removing", "logs"];
        assert_eq!(super::stale_apps(names, &["1.0.6", "1.0.5"]), ["app-1.0.4"]);
    }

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
    fn every_version_folder_is_set_aside_under_its_own_name() {
        let root = std::path::Path::new("GrytRS");
        assert_eq!(set_aside(&root.join("app-0.1.0")), root.join("app-0.1.0.removing"));
        assert_ne!(set_aside(&root.join("app-0.1.0")), set_aside(&root.join("app-0.1.1")));
    }

    #[test]
    fn only_a_newer_version_counts_as_newer() {
        for (a, b) in [("0.1.1", "0.1.0"), ("0.2.0", "0.1.9"), ("0.10.0", "0.9.0"), ("1.0.0", "1.0.0-beta.9"), ("1.0.0-beta.10", "1.0.0-beta.9"), ("1.0.0-beta.1", "1.0.0-alpha.3"), ("1.0.0-beta", "1.0.0-1")] {
            assert!(newer(a, b), "{a} > {b}");
            assert!(!newer(b, a), "{b} < {a}");
        }
        for same in ["0.1.0", "1.0.0-beta.2"] {
            assert!(!newer(same, same));
        }
        assert!(!newer("1.0.0+build.2", "1.0.0+build.1"));
    }

    #[test]
    fn a_new_version_gets_two_starts_before_it_is_rolled_back() {
        assert_eq!(trial(None), Trial::Run(None));
        assert_eq!(trial(Some(0)), Trial::Run(Some(1)));
        assert_eq!(trial(Some(1)), Trial::Run(Some(2)));
        assert_eq!(trial(Some(2)), Trial::RollBack);
    }
}
