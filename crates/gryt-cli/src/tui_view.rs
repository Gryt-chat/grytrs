//! The manager's screens, rendered as internal/app's views render them.

use crate::config::Profile;
use crate::lip::{self, ACCENT, BOLD, BRAND, DANGER, MUTED, SUCCESS, Style, WARNING, pad, truncate};
use crate::tui::{App, Entry, Mode, State, available_actions};

impl App {
    fn header(&self, section: &str) -> String {
        let left = BRAND.render("gryt") + &MUTED.render("  server manager");
        let gap = (self.width as isize - lip::width(&left) as isize - lip::width(section) as isize - 2).max(1) as usize;
        lip::block(&format!("{left}{}{section}", " ".repeat(gap)), self.width, 0)
    }

    fn footer(&self, keys: &str) -> String {
        styled_block(MUTED, keys, self.width)
    }

    fn state_of(&self, p: &Profile) -> (&'static str, &'static str, Style) {
        match self.states.get(&p.id) {
            Some(State::Running) => ("●", "running", SUCCESS),
            Some(State::Unknown) => ("◆", "unknown", WARNING),
            Some(State::Unhealthy) => ("▲", "unhealthy", DANGER),
            _ => ("○", "stopped", MUTED),
        }
    }

    pub(crate) fn entry_state(&self, e: &Entry) -> (&'static str, &'static str, Style) {
        if self.working.contains(&e.key()) {
            return ("◐", "working", ACCENT);
        }
        match &e.profile {
            Some(p) => self.state_of(p),
            None if self.containers.get(e.container).copied().unwrap_or(false) => ("●", "running", SUCCESS),
            None => ("○", "stopped", MUTED),
        }
    }

    fn primary_address(&self, p: &Profile) -> String {
        if p.host != "0.0.0.0" {
            return format!("{}:{}", p.host, p.port);
        }
        let ip = crate::create::local_ipv4().into_iter().next().unwrap_or_else(|| "127.0.0.1".into());
        format!("{ip}:{}", p.port)
    }

    fn voice_cell(&self, p: &Profile) -> &'static str {
        if self.states.get(&p.id) != Some(&State::Running) {
            "—"
        } else if p.sfu_web_socket_url.is_empty() {
            "none"
        } else if !self.shared_up {
            "down"
        } else {
            "ready"
        }
    }

    fn dashboard_keys(&self) -> String {
        let mut parts: Vec<String> = vec!["↑/↓ select".into()];
        if let Some(e) = self.selected_entry() {
            let (_, word, _) = self.entry_state(&e);
            if self.working.contains(&e.key()) {
                parts.push(ACCENT.render("working…"));
            } else {
                let can = available_actions(word == "running", word == "unknown" || word == "unhealthy");
                let server = e.profile.is_some();
                if server {
                    parts.push("enter details".into());
                }
                if can.start {
                    parts.push("s start".into());
                }
                if can.stop {
                    parts.push("x stop".into());
                }
                if can.restart && server {
                    parts.push("r restart".into());
                }
                parts.push("l logs".into());
                if server {
                    parts.extend(["c settings", "e edit", "D remove"].map(String::from));
                }
            }
        }
        parts.extend(["n new", "q quit"].map(String::from));
        if !self.update_tag.is_empty() {
            parts.insert(0, "u update".into());
        }
        parts.join("   ")
    }

    fn view_dashboard(&self) -> String {
        let noun = if self.profiles.len() == 1 { "server" } else { "servers" };
        let mut summary = format!("{} {noun}", self.profiles.len());
        if self.store.preferences().is_beta() {
            summary = WARNING.render("beta") + " · " + &summary;
        }
        if self.profiles.iter().any(|p| self.states.get(&p.id) == Some(&State::Running)) {
            summary += &if self.shared_up {
                format!(" · {}", SUCCESS.render("voice ready"))
            } else {
                format!(" · {}", WARNING.render("voice server down"))
            };
        }
        let head = self.header(&summary);
        let footer = self.footer(&format!(" {}", self.dashboard_keys()));
        let body_h = 4.max(self.height as isize - 2) as usize;
        if self.profiles.is_empty() {
            let empty = BOLD.render("No servers yet")
                + "\n\n"
                + &MUTED.render("Press n to make one. It runs on this machine and takes about a minute.");
            return format!("{head}\n{}\n{footer}", lip::place_center(self.width, body_h, &empty));
        }
        let (status_w, address_w, voice_w, uploads_w) = (12, 22, 8, 8);
        let name_w = (self.width as isize - (status_w + address_w + voice_w + uploads_w) as isize - 8).clamp(12, 28) as usize;
        let mut lines = vec![
            MUTED.render(&format!(
                "  {}{}{}{}{}",
                pad("NAME", name_w),
                pad("STATUS", status_w),
                pad("ADDRESS", address_w),
                pad("VOICE", voice_w),
                pad("UPLOADS", uploads_w)
            )),
            String::new(),
        ];
        let entries = self.entries();
        for (i, item) in entries.iter().enumerate() {
            if item.profile.is_none() && (i == 0 || entries[i - 1].profile.is_some()) {
                lines.push(String::new());
                lines.push(MUTED.render("  SHARED  ") + &MUTED.render("one of each, used by every server above"));
            }
            let (glyph, word, tone) = self.entry_state(item);
            let row = match &item.profile {
                Some(p) => {
                    pad(&truncate(&p.name, name_w - 1), name_w)
                        + &pad(&format!("{glyph} {word}"), status_w)
                        + &pad(&truncate(&self.primary_address(p), address_w - 1), address_w)
                        + &pad(self.voice_cell(p), voice_w)
                        + &pad(uploads_cell(&p.storage_backend), uploads_w)
                }
                None => pad(&truncate(item.label, name_w - 1), name_w) + &pad(&format!("{glyph} {word}"), status_w) + item.role,
            };
            if i == self.selected {
                lines.push(BOLD.render(&format!("› {row}")));
            } else {
                lines.push(tone.render("  ") + &MUTED.render(&row));
            }
        }
        if self.updating {
            lines.extend([String::new(), MUTED.render(" Updating…")]);
        } else if !self.update_tag.is_empty() {
            lines.extend([String::new(), ACCENT.render(&format!(" {} is available. Press u to update.", self.update_tag))]);
        }
        if self.busy {
            lines.extend([String::new(), ACCENT.render(" Working…")]);
        }
        if !self.notice.is_empty() {
            lines.extend([String::new(), SUCCESS.render(&format!(" ✓ {}", self.notice))]);
        }
        if !self.err.is_empty() {
            lines.extend([String::new(), DANGER.render(&format!(" ! {}", self.err))]);
        }
        format!("{head}\n{}\n{footer}", lip::block(&lines.join("\n"), 0, body_h))
    }

    fn view_logs(&self) -> String {
        let header = self.header(&MUTED.render("LOGS"));
        let footer = self.footer("esc back");
        let content = if self.logs.trim().is_empty() { "No log output yet." } else { &self.logs };
        let lines: Vec<&str> = content.split('\n').collect();
        let max_lines = 4.max(self.height as isize - 7) as usize;
        let lines = &lines[lines.len().saturating_sub(max_lines)..];
        format!("{header}\n{}\n{footer}", lip::block(&format!("  {}", lines.join("\n  ")), 0, max_lines))
    }

    pub fn view(&self) -> String {
        let content = match self.mode {
            Mode::Logs => self.view_logs(),
            Mode::Dashboard => self.view_dashboard(),
        };
        lip::block(&content, self.width, self.height)
    }
}


/// A style with Width set: wrap the plain text, style each line, pad to the width.
fn styled_block(style: Style, text: &str, w: usize) -> String {
    lip::block(&style.render(&lip::wrap(text, w)), w, 0)
}

fn uploads_cell(backend: &str) -> &'static str {
    match backend {
        "filesystem" => "folder",
        "s3" => "s3",
        _ => "here",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::mpsc::channel;

    use super::*;
    use crate::config::Store;

    fn profile(id: &str, name: &str, host: &str, port: i64, backend: &str, sfu: &str) -> Profile {
        Profile {
            id: id.into(),
            name: name.into(),
            host: host.into(),
            port,
            security: "balanced".into(),
            storage_backend: backend.into(),
            sfu_web_socket_url: sfu.into(),
            ..Default::default()
        }
    }

    /// Writes the same screens as the Go harness in scripts/cli-parity/tui, for diffing.
    #[test]
    fn dump_views() {
        let Ok(out) = std::env::var("VIEW_DUMP") else { return };
        let mut text = String::new();
        let mut emit = |name: &str, app: &App| text += &format!("=== {name}\n{}\n", app.view());
        let dirs: Vec<std::path::PathBuf> = (0..3).map(|i| std::env::temp_dir().join(format!("gryt-tui-dump-{}-{i}", std::process::id()))).collect();
        let base = |i: usize, beta: bool| {
            let store = Store { root: dirs[i].clone() };
            if beta {
                store.set_channel("beta").unwrap();
            }
            App::new(store, "v0.1.0", channel().0)
        };
        let full = |mut app: App| {
            app.profiles = vec![
                profile("alpha", "Alpha", "0.0.0.0", 5270, "filesystem", "ws://localhost:5005"),
                profile("beta", "Beta with a rather long name indeed", "0.0.0.0", 5271, "shared", "ws://localhost:5005"),
                profile("gamma", "Gamma", "127.0.0.1", 5272, "s3", ""),
            ];
            app.states = HashMap::from([("alpha".into(), State::Running), ("gamma".into(), State::Unknown)]);
            app.containers = HashMap::from([("gryt-sfu".into(), true)]);
            app.shared_up = true;
            app
        };
        emit("empty", &base(0, false));
        let mut m = full(base(0, false));
        emit("three", &m);
        m.selected = 3;
        emit("sfu-selected", &m);
        m.selected = 4;
        m.shared_up = false;
        emit("minio-selected-voice-down", &m);
        let mut m = full(base(1, true));
        m.selected = 1;
        (m.notice, m.err, m.update_tag) = ("Started Beta".into(), "docker compose: boom".into(), "v9.9.9".into());
        emit("beta-notice-err-update", &m);
        m.updating = true;
        m.working = HashSet::from(["beta".to_string()]);
        emit("updating-working", &m);
        let mut m = full(base(2, false));
        (m.width, m.height, m.selected) = (60, 12, 2);
        emit("narrow", &m);
        (m.width, m.height) = (100, 30);
        m.states.insert("gamma".into(), State::Unhealthy);
        emit("unhealthy", &m);
        (m.mode, m.logs) = (Mode::Logs, "line one\nline two".into());
        emit("logs", &m);
        m.logs.clear();
        emit("logs-empty", &m);
        (m.height, m.logs) = (8, "1\n2\n3\n4\n5\n6\n7".into());
        emit("logs-tail", &m);
        std::fs::write(out, text).unwrap();
        for d in dirs {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
