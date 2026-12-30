use gryt_core::lang::tr;
use std::io::{BufRead, BufReader, Read};
#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;

use gpui::{Context, Window};
use gryt_core::deep_link::{self, DeepLink};

use crate::{toasts, Client};

const SHOW: &str = "gryt-rs:show";
const QUIT: &str = "gryt-rs:quit";
static WAITING: Mutex<Vec<DeepLink>> = Mutex::new(Vec::new());

#[cfg(unix)]
type Listener = UnixListener;
#[cfg(windows)]
type Listener = std::sync::Arc<dyn gryt_helper::duplex::Claimed>;
static CLAIMED: Mutex<Option<Listener>> = Mutex::new(None);

// One lock per profile, as Electron's single-instance lock is per profile, so a second profile never takes the first one's links.
fn profile_hash() -> u64 {
    let profile = crate::local_store::root().map(|d| d.to_string_lossy().to_lowercase()).unwrap_or_default();
    profile.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

// gryt-helper's pipe: only this account may open it, and a client checks the server runs as this account too.
#[cfg(windows)]
fn pipe() -> std::path::PathBuf {
    format!(r"\\.\pipe\gryt-rs-{:016x}", profile_hash()).into()
}

// A socket in a folder only this account can open, so another account can't take the lock or push links in.
#[cfg(unix)]
fn socket() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    let dir = Some(std::env::temp_dir());
    #[cfg(not(target_os = "macos"))]
    let dir = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(run) => Some(std::path::PathBuf::from(run)),
        None => crate::local_store::root().map(|d| d.join("gryt-rs")).filter(|d| {
            std::fs::create_dir_all(d).is_ok() && std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).is_ok()
        }),
    };
    let dir = dir?;
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(&dir).ok()?;
    let ours = meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o077 == 0;
    ours.then(|| dir.join(format!("gryt-rs-{:016x}.sock", profile_hash())))
}

// Asks a copy already running on this profile to come forward; true means it answered, so this one can quit.
#[cfg(windows)]
pub fn show_running() -> bool {
    // The running copy may only take the foreground if this one, which the user just started, lets it.
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX) };
    hand_over(SHOW)
}

#[cfg(windows)]
fn connect() -> Option<Box<dyn gryt_helper::duplex::Duplex>> {
    gryt_helper::platform::connect_private(&pipe())
}

#[cfg(unix)]
fn connect() -> Option<UnixStream> {
    let stream = UnixStream::connect(socket()?).ok()?;
    stream.set_write_timeout(Some(std::time::Duration::from_millis(300))).ok()?;
    Some(stream)
}

#[cfg(windows)]
fn bind() -> Option<std::sync::Arc<dyn gryt_helper::duplex::Claimed>> {
    gryt_helper::platform::listen_private(&pipe()).ok()
}

#[cfg(windows)]
struct PipeRead(Box<dyn gryt_helper::duplex::Duplex>);

#[cfg(windows)]
impl Read for PipeRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(self.0.read_some(buf, std::time::Duration::from_secs(1))?.unwrap_or(0))
    }
}

// The lock decides which copy owns the socket; a socket file left by a copy that crashed is removed and bound again.
#[cfg(unix)]
fn bind() -> Option<UnixListener> {
    static LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let path = socket()?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock")).ok()?;
    lock.try_lock().ok()?;
    *LOCK.lock().expect("socket lock") = Some(lock);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).ok()?;
    Some(listener)
}

// The Windows setup asks a running copy to quit before it swaps the app folder.
#[cfg(windows)]
pub fn quit_running() -> bool {
    hand_over(QUIT)
}

pub fn hand_over(url: &str) -> bool {
    let Some(mut stream) = connect() else { return false };
    #[cfg(target_os = "linux")]
    let url = format!("{url}\n{}", std::env::var("XDG_ACTIVATION_TOKEN").or_else(|_| std::env::var("DESKTOP_STARTUP_ID")).unwrap_or_default());
    let sent = stream.write_all(format!("{url}\n").as_bytes()).is_ok();
    // Holds the pipe open until the running copy has read the line and closed its end.
    #[cfg(windows)]
    let _ = stream.read_some(&mut [0], std::time::Duration::from_secs(1));
    sent
}

// Takes this profile's pipe now, which only one copy can hold; false means another copy has it.
#[cfg(windows)]
pub fn claim() -> bool {
    let mut claimed = CLAIMED.lock().expect("claimed");
    if claimed.is_none() {
        *claimed = bind();
    }
    claimed.is_some()
}

pub fn listen() {
    let claimed = CLAIMED.lock().expect("claimed").take();
    let Some(listener) = claimed.or_else(bind) else { return };
    std::thread::spawn(move || {
        #[cfg(unix)]
        let streams = listener.incoming().flatten();
        #[cfg(windows)]
        let streams = std::iter::from_fn(|| listener.accept().ok().flatten().map(PipeRead));
        for stream in streams {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.take(4096));
            let _ = reader.read_line(&mut line);
            #[cfg(target_os = "linux")]
            {
                let mut token = String::new();
                let _ = reader.read_line(&mut token);
                if !token.trim().is_empty() {
                    *crate::ACTIVATION_TOKEN.lock().expect("token") = Some(token.trim().to_string());
                }
            }
            if line.trim().is_empty() {
                continue;
            }
            if line.trim() == QUIT {
                crate::tray::verb("quit");
                continue;
            }
            if line.trim() == SHOW {
                #[cfg(windows)]
                crate::tray::bring_window_forward();
                continue;
            }
            queue(line.trim());
        }
    });
}

pub fn queue(url: &str) {
    match deep_link::parse(url) {
        Some(DeepLink::Auth(_)) => println!("link     ignored a sign-in callback, which is the Electron app's (GrytRS signs in over loopback)"),
        Some(link) => {
            println!("link     {}", crate::log_capture::variant(&link));
            WAITING.lock().expect("links").push(link);
            crate::wake();
        }
        None => println!("link     ignored a link it cannot read"),
    }
}

pub fn drain(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let links = std::mem::take(&mut *WAITING.lock().expect("links"));
    if links.is_empty() {
        return;
    }
    for link in links {
        match link {
            DeepLink::Invite { host, code, welcome } => {
                if welcome {
                    crate::local_store::set_item(&gryt_core::cloud::welcome_key(&host), "1".into());
                    crate::tour::after_creating(&host);
                }
                c.offer_invite(&host, &code, false, false, false, window, cx)
            }
            DeepLink::Owl(worn) => {
                c.open_user_settings("profile");
                crate::owl_designer::open_shared("all".into(), &worn);
            }
            DeepLink::Card(text) => {
                c.open_user_settings("card");
                if !crate::card_page::show_shared(c, &text, window, cx) {
                    let mut st = c.shared.lock().expect("ui state");
                    toasts::push(&mut st, toasts::line("link", tr(deep_link::NO_CARD), toasts::Tone::Bad, crate::now_ms()));
                }
            }
            DeepLink::Auth(_) => {}
        }
    }
    crate::activate(window);
    cx.notify();
}

#[cfg(not(target_os = "linux"))]
pub fn register() -> Result<String, String> {
    #[cfg(windows)]
    let exe = crate::updater::launch_exe().map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let key = format!(r"HKCU\Software\Classes\{}", deep_link::PROTOCOL);
    let command = format!("\"{}\" \"%1\"", exe.display());
    let open = format!(r"{key}\shell\open\command");
    let steps: [Vec<&str>; 3] = [
        vec!["add", &key, "/ve", "/d", "URL:Gryt", "/f"],
        vec!["add", &key, "/v", tr("URL Protocol"), "/d", "", "/f"],
        vec!["add", &open, "/ve", "/d", &command, "/f"],
    ];
    for step in steps {
        let mut reg = std::process::Command::new("reg");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut reg, 0x0800_0000);
        let done = reg.args(&step).output().map_err(|e| e.to_string())?;
        if !done.status.success() {
            return Err(String::from_utf8_lossy(&done.stderr).trim().to_string());
        }
    }
    Ok(command)
}

#[cfg(target_os = "linux")]
pub fn register() -> Result<String, String> {
    let exe = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).map_or_else(std::env::current_exe, Ok).map_err(|e| e.to_string())?;
    let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(std::path::PathBuf::from);
    let data = data.or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/share"))).ok_or("no HOME")?;
    let icons = data.join("icons/hicolor/scalable/apps");
    let _ = std::fs::create_dir_all(&icons).and_then(|()| std::fs::write(icons.join(format!("{}.svg", crate::APP_ID)), include_bytes!("../assets/logo.svg")));
    let apps = data.join("applications");
    let desktop_file = format!("{}.desktop", crate::APP_ID);
    let file = apps.join(&desktop_file);
    std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
    std::fs::write(&file, desktop_entry(&exe.to_string_lossy())).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("update-desktop-database").arg(&apps).output();
    let scheme = format!("x-scheme-handler/{}", deep_link::PROTOCOL);
    let done = std::process::Command::new("xdg-mime").args(["default", &desktop_file, &scheme]).output().map_err(|e| format!("xdg-mime: {e}"))?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).trim().to_string());
    }
    Ok(format!("{} through {}", exe.display(), file.display()))
}

#[cfg(target_os = "linux")]
fn desktop_entry(exe: &str) -> String {
    let mut escaped = String::new();
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' => escaped.extend(['\\', '\\', c]),
            '\\' => escaped.push_str(r"\\\\"),
            '%' => escaped.push_str("%%"),
            c => escaped.push(c),
        }
    }
    // xdg-open without a desktop environment runs the first word as is, quotes and all.
    let plain = !exe.contains(|c| " \t\n\"'\\><~|&;$*?#()`".contains(c));
    let exec = if plain { escaped } else { format!("\"{escaped}\"") };
    let lines = ["[Desktop Entry]", "Type=Application", "Name=GrytRS", &format!("Exec={exec} %U"), &format!("Icon={}", crate::APP_ID), "Terminal=false", "Categories=Network;", &format!("MimeType=x-scheme-handler/{};", deep_link::PROTOCOL), "NoDisplay=true"];
    lines.join("\n") + "\n"
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn exec_line_quotes_and_escapes_the_path_twice() {
        let entry = super::desktop_entry(r#"/opt/My Apps/50% "gryt"\$x"#);
        assert!(entry.contains(r#"Exec="/opt/My Apps/50%% \\"gryt\\"\\\\\\$x" %U"#), "{entry}");
        assert!(entry.contains("MimeType=x-scheme-handler/gryt;"));
        assert!(super::desktop_entry("/opt/gryt/gryt-desktop").contains("Exec=/opt/gryt/gryt-desktop %U"));
    }
}

#[cfg(all(test, unix))]
mod lock_tests {
    #[test]
    fn only_one_copy_binds_the_profile_socket() {
        let first = super::bind();
        assert!(first.is_some());
        assert!(super::bind().is_none(), "a second bind while the first holds the lock");
        let _ = std::fs::remove_file(super::socket().unwrap());
    }
}
