//! The manager's screens, rendered as internal/app's views render them.

use crate::config::Profile;
use crate::{updater, wizard};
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
        // Wider than 100 columns with a server selected, so it wraps past the screen as Go's does (GRYT-2413).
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

    fn version_line(&self, p: &Profile) -> String {
        let Some(current) = self.versions.get(&p.id).filter(|v| !v.is_empty()) else { return String::new() };
        if self.server_latest.is_empty() || !updater::newer(current, &self.server_latest) {
            return MUTED.render(current) + &MUTED.render("   up to date");
        }
        let latest = self.server_latest.strip_prefix('v').unwrap_or(&self.server_latest);
        MUTED.render(current) + " → " + &WARNING.render(latest) + &MUTED.render(&format!("   gryt pull {}", p.id))
    }

    fn view_detail(&self) -> String {
        let Some(p) = self.selected_profile() else { return self.view_dashboard() };
        let (glyph, word, tone) = self.state_of(&p);
        let head = self.header(&tone.render(&format!("{glyph} {word}")));
        let mut keys = " esc back   s start   x stop   r restart   l logs   c settings   e edit".to_string();
        if !self.update_tag.is_empty() {
            keys = format!(" u update  {keys}");
        }
        let footer = self.footer(&keys);
        let port = p.port;
        let indent = |s: String| format!("  {s}");
        let mut lines = vec![String::new(), indent(BOLD.render(&p.name))];
        if p.host != "0.0.0.0" {
            lines.extend([String::new(), indent(MUTED.render("Bound to one address")), indent(BOLD.render(&format!("{}:{port}", p.host)))]);
        } else {
            let lan = crate::create::local_addresses();
            if !lan.is_empty() {
                lines.extend([String::new(), indent(MUTED.render("On your network"))]);
                for (i, (ip, label)) in lan.iter().enumerate() {
                    if i == 0 {
                        lines.push(indent(BOLD.render(&format!("{ip}:{port}")) + &MUTED.render(&format!("   {label}"))));
                    } else {
                        lines.push(indent(MUTED.render(&format!("{ip}:{port}   {label}"))));
                    }
                }
            }
            lines.extend([String::new(), indent(MUTED.render("From the internet"))]);
            if self.public_ip.is_empty() && crate::stun::lookup_disabled() {
                lines.push(indent(MUTED.render("lookup turned off")));
            } else if self.public_ip.is_empty() {
                lines.push(indent(MUTED.render("checking…")));
            } else {
                lines.push(indent(BOLD.render(&format!("{}:{port}", self.public_ip))));
                lines.push(indent(MUTED.render(&format!("only if port {port} is forwarded to this machine"))));
            }
            lines.extend([String::new(), indent(MUTED.render("This machine only")), indent(MUTED.render(&format!("127.0.0.1:{port}")))]);
        }
        let version = self.version_line(&p);
        if !version.is_empty() {
            lines.extend([String::new(), format!("  {}\n  {version}", MUTED.render("Version"))]);
        }
        let security = match p.security.as_str() {
            "strict" => "Accounts only, hidden from discovery, invite-only",
            "community" => "Accounts and local identities, discoverable, invite-only",
            _ => "Accounts only, discoverable, invite-only",
        };
        let facts = [format!("voice {}", self.voice_cell(&p)), format!("uploads {}", uploads_cell(&p.storage_backend)), security.into()];
        lines.extend([String::new(), indent(MUTED.render(&facts.join("  ·  ")))]);
        if !self.err.is_empty() {
            lines.extend([String::new(), indent(DANGER.render(&format!("! {}", self.err)))]);
        }
        let body_h = 4.max(self.height as isize - 2) as usize;
        format!("{head}\n{}\n{footer}", lip::block(&lines.join("\n"), 0, body_h))
    }

    fn view_remove(&self) -> String {
        let Some(p) = self.selected_profile() else { return self.view_dashboard() };
        let head = self.header(&DANGER.render(&format!("remove {}", p.name)));
        let mut lines = vec![
            BOLD.render(&format!("Delete {} for good?", p.name)),
            String::new(),
            format!("  Its containers, gryt-{0} and gryt-{0}-image-worker", p.id),
            format!("  {}, with its database, uploads and settings", self.store.server_dir(&p.id).display()),
        ];
        if self.profiles.len() == 1 {
            lines.push("  The shared voice server too, since no other server here uses it".into());
        }
        lines.extend([
            String::new(),
            MUTED.render(&format!("There's no undo. Type {} and press enter to delete it.", p.id)),
            String::new(),
            format!("  › {}{}", self.remove_input, ACCENT.render("▏")),
        ]);
        if !self.remove_input.is_empty() && !p.id.starts_with(&self.remove_input) {
            lines.extend([String::new(), DANGER.render(&format!("  That isn't {}.", p.id))]);
        }
        format!("{head}\n{}\n{}", lines.join("\n"), self.footer(" enter delete   esc cancel"))
    }

    pub(crate) fn setting_rows(&self) -> Vec<SettingRow> {
        let Some(s) = &self.settings else { return Vec::new() };
        let on_off = |b: bool| if b { "on" } else { "off" }.to_string();
        let yes_no: &'static [&'static str] = &["on", "off"];
        vec![
            SettingRow {
                key: "joinPolicy",
                label: "Who can join",
                help: "Invite means somebody needs a link. Open means anybody who can reach the address.",
                options: &["invite", "open"],
                value: s.join_policy.clone(),
            },
            SettingRow {
                key: "discoverable",
                label: "LAN discovery",
                help: "Advertises the server over mDNS, so clients on this network list it without being given the address.",
                options: yes_no,
                value: on_off(s.discoverable),
            },
            SettingRow {
                key: "lanOpen",
                label: "Open on the LAN",
                help: "Lets anybody already on this network join without an invite.",
                options: yes_no,
                value: on_off(s.lan_open),
            },
            SettingRow {
                key: "profanityMode",
                label: "Profanity filter",
                help: "off leaves messages alone · flag marks them · censor hides the word · block refuses the message.",
                options: &["off", "flag", "censor", "block"],
                value: s.profanity_mode.clone(),
            },
        ]
    }

    fn view_settings(&self) -> String {
        let Some(p) = self.selected_profile() else { return self.view_dashboard() };
        let head = self.header(&MUTED.render("SETTINGS"));
        let footer = self.footer(" ↑/↓ select   space change   esc back");
        let mut lines = vec![String::new(), format!("  {}", BOLD.render(&p.name))];
        if !self.settings_err.is_empty() {
            lines.extend([String::new(), format!("  {}", WARNING.render(&self.settings_err))]);
            if self.settings_unreachable {
                lines.extend([String::new(), format!("  {}", MUTED.render("Start it with s, then come back."))]);
            }
        } else if self.settings.is_none() {
            lines.extend([String::new(), format!("  {}", MUTED.render("Reading settings…"))]);
        } else {
            for (i, row) in self.setting_rows().iter().enumerate() {
                if i == self.settings_cursor {
                    lines.push(format!("› {}{}", BOLD.render(&pad(row.label, 20)), ACCENT.render(&row.value)));
                    let wrap_at = 30.max(72.min(self.width as isize - 4) as usize);
                    lines.push(format!("  {}", MUTED.render(&wrap_text(row.help, wrap_at))));
                } else {
                    lines.push(format!("  {}{}", MUTED.render(&pad(row.label, 20)), MUTED.render(&row.value)));
                }
            }
            if self.settings_busy {
                lines.extend([String::new(), format!("  {}", ACCENT.render("Applying…"))]);
            }
        }
        let body_h = 4.max(self.height as isize - 2) as usize;
        format!("{head}\n{}\n{footer}", lip::block(&lines.join("\n"), 0, body_h))
    }

    fn view_wizard(&self) -> String {
        let Some(w) = &self.wizard else { return self.view_dashboard() };
        let field = &w.fields[w.step];
        let (step, total) = w.progress();
        let head = self.header(&MUTED.render("NEW SERVER"));
        let keys = if !field.options.is_empty() {
            "space tick   ↑/↓ move   enter next   shift+tab back   esc cancel"
        } else if w.complete() {
            "enter save   shift+tab back   esc cancel"
        } else {
            "enter next   shift+tab back   ←/→ choose   esc cancel"
        };
        let footer = self.footer(&format!(" {keys}"));
        let mut lines = vec![
            String::new(),
            format!("  {}   {}", MUTED.render(&format!("Step {step} of {total}")), wizard::progress_dots(step, total)),
            String::new(),
            format!("  {}", BOLD.render(field.label)),
        ];
        if !field.helper.is_empty() {
            let wrap_at = 30.max(72.min(self.width as isize - 4) as usize);
            lines.push(format!("  {}", MUTED.render(&wrap_text(field.helper, wrap_at))));
        }
        lines.extend([String::new(), format!("  {}", wizard::control(field))]);
        if self.busy {
            lines.extend([String::new(), format!("  {}", ACCENT.render("Saving…"))]);
        } else if !w.err.is_empty() {
            lines.extend([String::new(), format!("  {}", DANGER.render(&format!("! {}", w.err)))]);
        }
        let body_h = 4.max(self.height as isize - 2) as usize;
        format!("{head}\n{}\n{footer}", lip::block(&lines.join("\n"), 0, body_h))
    }

    pub fn view(&self) -> String {
        let content = match self.mode {
            Mode::Logs => self.view_logs(),
            Mode::Dashboard => self.view_dashboard(),
            Mode::Detail => self.view_detail(),
            Mode::Remove => self.view_remove(),
            Mode::Settings => self.view_settings(),
            Mode::Wizard => self.view_wizard(),
        };
        lip::block(&content, self.width, self.height)
    }
}


pub(crate) struct SettingRow {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub options: &'static [&'static str],
    pub value: String,
}

/// wrapText: words broken onto lines of at most `w` cells, continued with the same indent.
pub(crate) fn wrap_text(text: &str, w: usize) -> String {
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else { return String::new() };
    let (mut lines, mut current) = (Vec::new(), first.to_string());
    for word in words {
        if lip::width(&current) + 1 + lip::width(word) > w {
            lines.push(std::mem::replace(&mut current, word.to_string()));
        } else {
            current = format!("{current} {word}");
        }
    }
    lines.push(current);
    lines.join("\n  ")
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
        let mut emit = |name: &str, app: &App| {
            text += &format!("=== {name}\n{}\n", app.view());
        };
        // Same-length roots on both sides, since a path on screen decides where a line wraps.
        let root = std::path::PathBuf::from(std::env::var("VIEW_ROOT").unwrap());
        let dirs: Vec<std::path::PathBuf> = (0..3).map(|i| root.join(format!("r{i}"))).collect();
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
        let mut m = full(base(2, false));
        (m.mode, m.selected) = (Mode::Detail, 0);
        m.versions = HashMap::from([("alpha".into(), "1.2.0".into())]);
        m.server_latest = "v1.3.0".into();
        emit("detail-behind", &m);
        (m.server_latest, m.public_ip, m.update_tag, m.err) = ("v1.2.0".into(), "203.0.113.7".into(), "v9.9.9".into(), "boom".into());
        emit("detail-current-public", &m);
        m.selected = 2;
        emit("detail-bound", &m);
        (m.mode, m.selected, m.remove_input) = (Mode::Remove, 0, "alx".into());
        emit("remove-wrong", &m);
        m.remove_input = "al".into();
        m.profiles.truncate(1);
        emit("remove-last", &m);
        let mut m = full(base(2, false));
        m.mode = Mode::Settings;
        emit("settings-reading", &m);
        (m.settings_err, m.settings_unreachable) = ("The server is not answering.".into(), true);
        emit("settings-unreachable", &m);
        m.settings_unreachable = false;
        emit("settings-error", &m);
        m.settings_err.clear();
        m.settings = Some(crate::management::Settings { join_policy: "invite".into(), discoverable: true, profanity_mode: "censor".into(), ..Default::default() });
        (m.settings_cursor, m.settings_busy) = (3, true);
        emit("settings-rows", &m);
        (m.width, m.settings_cursor) = (40, 1);
        emit("settings-narrow", &m);
        let mut m = full(base(2, false));
        m.mode = Mode::Wizard;
        m.wizard = Some(crate::wizard::Wizard::new(&crate::config::ports_in_use(&m.profiles)));
        emit("wizard-name", &m);
        fn w(m: &mut App) -> &mut crate::wizard::Wizard {
            m.wizard.as_mut().unwrap()
        }
        w(&mut m).next();
        emit("wizard-error", &m);
        w(&mut m).key("M", "M");
        w(&mut m).key("y", "y");
        w(&mut m).key("left", "");
        emit("wizard-typed", &m);
        for _ in 0..3 {
            w(&mut m).next();
        }
        emit("wizard-security", &m);
        w(&mut m).key("right", "");
        emit("wizard-community", &m);
        for _ in 0..3 {
            w(&mut m).next();
        }
        w(&mut m).key("down", "");
        emit("wizard-reach", &m);
        for _ in 0..10 {
            w(&mut m).key("down", "");
        }
        w(&mut m).key("space", " ");
        w(&mut m).next();
        emit("wizard-domain", &m);
        for c in "wss://x".chars() {
            w(&mut m).key(&c.to_string(), &c.to_string());
        }
        emit("wizard-complete", &m);
        m.busy = true;
        emit("wizard-saving", &m);
        m.busy = false;
        w(&mut m).previous();
        emit("wizard-back", &m);
        m.profiles[1].sfu_web_socket_url = "ws://localhost:5005,wss://b.example,wss://a.example".into();
        m.wizard = Some(crate::wizard::Wizard::from_profile(&m.profiles[1]));
        w(&mut m).step = 6;
        emit("wizard-edit-reach", &m);
        w(&mut m).step = 7;
        emit("wizard-edit-domain", &m);
        w(&mut m).step = 0;
        emit("wizard-edit-name", &m);
        std::fs::write(out, text).unwrap();
        for d in dirs {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
