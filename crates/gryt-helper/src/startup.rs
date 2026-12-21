use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::channel::{self, Link};

// The Electron app registers chat.gryt.helper through SMAppService, so this one needs its own label.
pub const LABEL: &str = "chat.gryt.rs.helper";
const OLD_LABEL: &str = "chat.gryt.helper";
pub const AGENTS_DIR_ENV: &str = "GRYT_RS_LAUNCH_AGENTS_DIR";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

pub fn helper_binary() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.with_file_name("gryt-helper");
    path.is_file().then_some(path)
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn launch_agent(binary: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{LABEL}</string>\n    <key>ProgramArguments</key>\n    <array>\n        <string>{}</string>\n    </array>\n    <key>RunAtLoad</key>\n    <true/>\n    <key>LimitLoadToSessionType</key>\n    <string>Aqua</string>\n    <key>ProcessType</key>\n    <string>Background</string>\n</dict>\n</plist>\n",
        escape_xml(&binary.to_string_lossy())
    )
}

pub fn autostart_entry(binary: &Path) -> String {
    let file = binary.to_string_lossy();
    let exec = if file.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\\' | '`' | '$')) {
        let escaped: String = file.chars().flat_map(|c| if matches!(c, '"' | '\\' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
        format!("\"{escaped}\"")
    } else {
        file.to_string()
    };
    format!("[Desktop Entry]\nType=Application\nName=Gryt helper\nComment=Lets games tell Gryt what you're playing\nExec={exec}\nTryExec={file}\nNoDisplay=true\nTerminal=false\nX-GNOME-Autostart-enabled=true\n")
}

fn entry_path() -> PathBuf {
    entry_for(LABEL)
}

fn entry_for(label: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        let dir = std::env::var_os(AGENTS_DIR_ENV).filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join("Library/LaunchAgents"));
        return dir.join(format!("{label}.plist"));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    config.join(format!("autostart/{label}.desktop"))
}

// Only the file goes: booting out the old label could stop the Electron app's helper.
fn forget_old_entry() {
    let _ = std::fs::remove_file(entry_for(OLD_LABEL));
}

fn launchctl(args: &[&str]) {
    if std::env::var_os(AGENTS_DIR_ENV).is_some_and(|d| !d.is_empty()) {
        return;
    }
    let _ = Command::new("launchctl").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn needs_approval() -> bool {
    if !cfg!(target_os = "macos") || std::env::var_os(AGENTS_DIR_ENV).is_some_and(|d| !d.is_empty()) {
        return false;
    }
    let Ok(out) = Command::new("launchctl").args(["print-disabled", &domain()]).stdin(Stdio::null()).stderr(Stdio::null()).output() else { return false };
    disabled_in(&String::from_utf8_lossy(&out.stdout))
}

pub fn disabled_in(listing: &str) -> bool {
    listing.lines().any(|l| {
        let l = l.trim();
        l.starts_with(&format!("\"{LABEL}\"")) && (l.ends_with("=> disabled") || l.ends_with("=> true"))
    })
}

fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}

pub fn is_registered() -> bool {
    entry_path().exists() || entry_for(OLD_LABEL).exists()
}

pub fn register(binary: &Path) -> io::Result<()> {
    forget_old_entry();
    let path = entry_path();
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let text = if cfg!(target_os = "macos") { launch_agent(binary) } else { autostart_entry(binary) };
    std::fs::write(&path, text)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    if cfg!(target_os = "macos") {
        launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
        launchctl(&["bootstrap", &domain(), &path.to_string_lossy()]);
    }
    Ok(())
}

pub fn unregister() -> io::Result<()> {
    forget_old_entry();
    if cfg!(target_os = "macos") {
        launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    }
    match std::fs::remove_file(entry_path()) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn running() -> bool {
    Link::connect(&channel::private_path(), Duration::from_secs(1)).is_some()
}

pub fn start_now(binary: &Path) {
    if running() {
        return;
    }
    if cfg!(target_os = "macos") {
        std::thread::sleep(Duration::from_millis(1_500));
        if running() {
            return;
        }
    }
    let _ = Command::new(binary).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launch_agent_runs_the_helper_at_login() {
        let text = launch_agent(Path::new("/Apps/Gryt & Co/gryt-helper"));
        assert!(text.contains("<string>/Apps/Gryt &amp; Co/gryt-helper</string>"));
        assert!(text.contains("<key>RunAtLoad</key>\n    <true/>"));
    }

    #[test]
    fn a_login_item_turned_off_shows_in_the_disabled_list() {
        let off = "disabled services = {\n\t\"chat.gryt.rs.helper\" => disabled\n\t\"chat.gryt.helper\" => enabled\n}";
        assert!(disabled_in(off));
        assert!(!disabled_in("disabled services = {\n\t\"chat.gryt.rs.helper\" => enabled\n\t\"chat.gryt.helper\" => disabled\n}"));
        assert!(!disabled_in(""));
    }

    #[test]
    fn a_path_with_a_space_is_quoted_in_the_autostart_entry() {
        assert!(autostart_entry(Path::new("/opt/gryt/gryt-helper")).contains("Exec=/opt/gryt/gryt-helper\n"));
        assert!(autostart_entry(Path::new("/opt/my gryt/gryt-helper")).contains("Exec=\"/opt/my gryt/gryt-helper\"\n"));
    }
}
