use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::config::{Profile, Store};
use crate::docker::{Check, check, docker_checks};
use crate::http;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Health {
    status: String,
    service: String,
    reason: String,
    detail: String,
}

/// doctor.Unhealthy: a Gryt server's own 503, so a broken server isn't read as a squatter.
pub fn unhealthy(res: &http::Response) -> Option<String> {
    if res.status != 503 {
        return None;
    }
    let body: Health = serde_json::from_slice(&res.body).ok()?;
    if body.service != "signaling-server" || body.status != "unhealthy" {
        return None;
    }
    let mut reason = if body.reason.is_empty() { "health check failed".into() } else { body.reason };
    if !body.detail.is_empty() {
        reason += &format!(" {}", body.detail);
    }
    Some(reason)
}

/// Go's syscall error text: "permission denied" rather than "Permission denied (os error 13)".
fn errno_text(e: &std::io::Error) -> String {
    let text = e.to_string();
    let text = text.split(" (os error").next().unwrap_or(&text);
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_lowercase().chain(chars).collect())
}

fn config_writable(root: &Path) -> Check {
    let shown = root.to_string_lossy();
    let fix = "Set GRYT_CONFIG_DIR to a directory you can write to";
    let made = if root.exists() && !root.is_dir() {
        Err(format!("mkdir {shown}: not a directory"))
    } else {
        crate::config::mkdir_private(root).map_err(|e| format!("mkdir {shown}: {}", errno_text(&e)))
    };
    if let Err(e) = made {
        return check("Config directory", false, format!("{shown}: {e}"), fix);
    }
    let probe = root.join(".write-test");
    if crate::config::write_private(&probe, b"").is_err() {
        return check("Config directory", false, format!("{shown}: not writable"), fix);
    }
    let _ = std::fs::remove_file(probe);
    check("Config directory", true, shown, "")
}

fn duplicate_ports(profiles: &[Profile]) -> Option<Check> {
    let mut seen: Vec<(String, &str)> = Vec::new();
    for p in profiles {
        let key = p.address();
        if let Some((_, first)) = seen.iter().find(|(k, _)| *k == key) {
            let detail = format!("{first} and {} both use {key}", p.name);
            return Some(check("Ports", false, detail, "Edit one of them with e and give it a different port"));
        }
        seen.push((key, &p.name));
    }
    (!profiles.is_empty()).then(|| check("Ports", true, format!("{} server(s), no clashes", profiles.len()), ""))
}

fn squatted_ports(profiles: &[Profile]) -> Option<Check> {
    for p in profiles {
        let Ok(res) = http::get(&format!("http://{}/health", p.address()), Duration::from_secs(1)) else { continue };
        if let Some(reason) = unhealthy(&res) {
            return Some(check(
                "Server health",
                false,
                format!("{} is running, but says its {reason}", p.name),
                "Stop it with x and start it with s, which hands its data folder back to it. l shows why.",
            ));
        }
        if !(200..300).contains(&res.status) {
            return Some(check(
                "Port owners",
                false,
                format!("{} uses {} and something there answered {}", p.name, p.address(), http::status_text(res.status)),
                "Edit it with e and pick another port. On macOS, 5000 belongs to AirPlay Receiver.",
            ));
        }
    }
    (!profiles.is_empty()).then(|| check("Port owners", true, "no server's port is held by anything else", ""))
}

pub fn run(store: &Store) -> i32 {
    let profiles = store.list().unwrap_or_else(|e| crate::fatal(e));
    let mut checks = docker_checks();
    checks.push(config_writable(&store.root));
    checks.extend(duplicate_ports(&profiles));
    checks.extend(squatted_ports(&profiles));
    for c in &checks {
        println!("{}  {:<20} {}", if c.ok { "ok  " } else { "FAIL" }, c.name, c.detail);
    }
    let problems: Vec<&Check> = checks.iter().filter(|c| !c.ok).collect();
    if problems.is_empty() {
        return 0;
    }
    println!();
    for p in problems {
        println!("{}: {}", p.name, p.fix);
    }
    1
}
