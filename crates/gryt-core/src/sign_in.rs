use std::path::Path;

pub const NAME: &str = "chat.gryt.server";

// Starts the server program when the user signs in. No admin rights: an entry of the user's own on every OS.
pub fn set(on: bool, exe: &Path, root: &Path) -> Result<(), String> {
    #[cfg(windows)]
    return win::set(on, exe, root);
    #[cfg(not(windows))]
    {
        let path = entry_path().ok_or("no home folder")?;
        if !on {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let text = if cfg!(target_os = "macos") { launch_agent(exe, root) } else { autostart(exe, root) };
        std::fs::create_dir_all(path.parent().expect("has a parent")).and_then(|_| std::fs::write(path, text)).map_err(|e| e.to_string())
    }
}

pub fn enabled() -> bool {
    #[cfg(windows)]
    return win::enabled();
    #[cfg(not(windows))]
    entry_path().is_some_and(|p| p.exists())
}

#[cfg(not(windows))]
fn entry_path() -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/LaunchAgents").join(format!("{NAME}.plist")));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|c| !c.is_empty()).map_or_else(|| home.join(".config"), Into::into);
    Some(config.join("autostart").join(format!("{NAME}.desktop")))
}

// Interactive, because macOS slows down a background job, and this one carries calls. It isn't kept alive: quitting it is allowed.
#[cfg(any(not(windows), test))]
fn launch_agent(exe: &Path, root: &Path) -> String {
    let text = |p: &Path| p.display().to_string().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{NAME}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>host</string><string>{}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
  <key>AssociatedBundleIdentifiers</key><string>chat.gryt.rs.mac</string>
</dict>
</plist>
"#,
        text(exe),
        text(root)
    )
}

#[cfg(any(not(windows), test))]
fn autostart(exe: &Path, root: &Path) -> String {
    // The desktop entry spec's two layers: \ " ` $ escaped inside quotes, then every \ doubled again, and % doubled.
    let quoted = |p: &Path| {
        let inside: String = p.display().to_string().chars().flat_map(|c| if matches!(c, '\\' | '"' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
        format!("\"{}\"", inside.replace('\\', "\\\\").replace('%', "%%"))
    };
    format!("[Desktop Entry]\nType=Application\nName=Gryt server\nExec={} host {}\nTerminal=false\nNoDisplay=true\n", quoted(exe), quoted(root))
}

#[cfg(windows)]
mod win {
    use std::path::Path;

    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

    fn reg(args: &[&str]) -> bool {
        let exe = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\reg.exe");
        let mut reg = std::process::Command::new(exe);
        std::os::windows::process::CommandExt::creation_flags(&mut reg, 0x0800_0000);
        reg.args(args).output().is_ok_and(|o| o.status.success())
    }

    pub fn enabled() -> bool {
        reg(&["query", RUN, "/v", super::NAME])
    }

    pub fn set(on: bool, exe: &Path, root: &Path) -> Result<(), String> {
        let line = format!("\"{}\" host \"{}\"", exe.display(), root.display());
        let done = if on { reg(&["add", RUN, "/v", super::NAME, "/d", &line, "/f"]) } else { reg(&["delete", RUN, "/v", super::NAME, "/f"]) || !enabled() };
        done.then_some(()).ok_or_else(|| crate::lang::tr("Windows refused it").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_odd_characters_stays_one_argument() {
        let (exe, root) = (Path::new("/a & b/gryt-server"), Path::new("/x \"$y\" 5%/s"));
        let plist = launch_agent(exe, root);
        assert!(plist.contains("<string>/a &amp; b/gryt-server</string><string>host</string>"));
        assert_eq!(autostart(exe, root).lines().nth(3).unwrap(), r#"Exec="/a & b/gryt-server" host "/x \\"\\$y\\" 5%%/s""#);
    }
}
