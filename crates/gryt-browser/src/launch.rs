use std::path::Path;

// A lock left by another container names a host that is gone, and Chromium won't start.
pub const STALE: [&str; 4] = ["SingletonLock", "SingletonSocket", "SingletonCookie", "DevToolsActivePort"];

const COMMON: &[&str] = &[
    "--kiosk",
    "--ozone-platform=wayland",
    "--remote-debugging-port=0",
    "--force-device-scale-factor=1",
    "--no-first-run",
    "--no-default-browser-check",
    "--noerrdialogs",
    "--disable-session-crashed-bubble",
    "--password-store=basic",
    "--disable-extensions",
    "--disable-sync",
    "--disk-cache-size=67108864",
    "--disable-breakpad",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
    "--disable-background-timer-throttling",
    "--disable-features=WaylandOverlayDelegation,WaylandWindowOcclusion,Translate",
];

pub fn args(profile: &Path, url: &str, size: (u32, u32), node: Option<&Path>, mute: bool, extra: &[String]) -> Vec<String> {
    let mut a = vec![format!("--user-data-dir={}", profile.display()), format!("--window-size={},{}", size.0, size.1)];
    a.extend(COMMON.iter().map(|s| s.to_string()));
    match node {
        Some(n) => a.extend([format!("--render-node-override={}", n.display()), "--ignore-gpu-blocklist".into(), "--enable-gpu-rasterization".into()]),
        None => a.push("--disable-gpu".into()),
    }
    if mute {
        a.push("--mute-audio".into());
    }
    a.extend_from_slice(extra);
    a.push(url.into());
    a
}

// Loopback normally skips a proxy, and WebRTC and QUIC would go around it.
pub fn through(gate: u16) -> Vec<String> {
    [&format!("--proxy-server=http://127.0.0.1:{gate}"), "--proxy-bypass-list=<-loopback>", "--force-webrtc-ip-handling-policy=disable_non_proxied_udp", "--webrtc-ip-handling-policy=disable_non_proxied_udp", "--disable-quic"].map(String::from).to_vec()
}

pub const KEPT_ENV: &[&str] = &["PATH", "LANG", "LC_ALL", "TZ", "LD_LIBRARY_PATH", "LIBVA_DRIVER_NAME", "LIBVA_DRIVERS_PATH", "FONTCONFIG_FILE", "PULSE_SERVER"];

pub fn socket_in(devtools_active_port: &str) -> Option<(u16, String)> {
    let (port, path) = devtools_active_port.split_once('\n')?;
    let port = port.trim().parse().ok().filter(|p| *p != 0)?;
    path.trim().starts_with('/').then(|| (port, format!("ws://127.0.0.1:{port}{}", path.trim())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gpu_flags_follow_the_node() {
        let with = args(Path::new("/p"), "https://example.com", (64, 32), Some(Path::new("/dev/dri/renderD129")), false, &through(7));
        assert!(with.contains(&"--render-node-override=/dev/dri/renderD129".into()) && !with.contains(&"--disable-gpu".into()));
        let without = args(Path::new("/p"), "https://example.com", (64, 32), None, true, &[]);
        assert!(without.contains(&"--disable-gpu".into()) && without.contains(&"--mute-audio".into()));
        assert!(!with.iter().chain(&without).any(|a| a.contains("no-sandbox")));
        assert!(with.contains(&"--proxy-server=http://127.0.0.1:7".into()) && with.last().unwrap() == "https://example.com");
    }

    #[test]
    fn a_half_written_file_is_not_read_yet() {
        assert_eq!(socket_in("41235\n/devtools/browser/x\n"), Some((41235, "ws://127.0.0.1:41235/devtools/browser/x".into())));
        assert_eq!((socket_in(""), socket_in("0\n/a"), socket_in("412"), socket_in("41235\n")), (None, None, None, None));
    }
}
