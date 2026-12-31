use std::path::Path;

// A lock left by another container names a host that is gone, and Chromium won't start.
pub const STALE: [&str; 3] = ["SingletonLock", "SingletonSocket", "SingletonCookie"];

const COMMON: &[&str] = &[
    "--kiosk",
    "--ozone-platform=wayland",
    "--force-device-scale-factor=1",
    "--hide-scrollbars",
    "--no-first-run",
    "--no-default-browser-check",
    "--noerrdialogs",
    "--disable-session-crashed-bubble",
    "--password-store=basic",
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

// Told to pick a port itself, Chromium says to every site that a program is using it, and here people are.
pub fn args(port: u16, profile: &Path, url: &str, size: (u32, u32), node: Option<&Path>, mute: bool, extra: &[String]) -> Vec<String> {
    let mut a = vec![format!("--user-data-dir={}", profile.display()), format!("--window-size={},{}", size.0, size.1), format!("--remote-debugging-port={port}")];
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gpu_flags_follow_the_node() {
        let with = args(9, Path::new("/p"), "https://example.com", (64, 32), Some(Path::new("/dev/dri/renderD129")), false, &through(7));
        assert!(with.contains(&"--render-node-override=/dev/dri/renderD129".into()) && !with.contains(&"--disable-gpu".into()));
        let without = args(9, Path::new("/p"), "https://example.com", (64, 32), None, true, &[]);
        assert!(without.contains(&"--disable-gpu".into()) && without.contains(&"--mute-audio".into()));
        assert!(!with.iter().chain(&without).any(|a| a.contains("no-sandbox")));
        assert!(with.contains(&"--remote-debugging-port=9".into()));
        assert!(with.contains(&"--proxy-server=http://127.0.0.1:7".into()) && with.last().unwrap() == "https://example.com");
    }
}
