use std::collections::BTreeSet;

use crate::config::{self, Profile};
use crate::env::SFU_PORT;
use crate::lip::{ACCENT, BOLD, MUTED};

const INPUT_WIDTH: usize = 48;
const DOMAIN_CHOICE: &str = "ask";

#[derive(Clone, Default)]
pub struct Input {
    pub value: Vec<char>,
    pub pos: usize,
    pub placeholder: String,
}

impl Input {
    pub fn set(&mut self, value: &str) {
        self.value = value.chars().collect();
        self.pos = self.value.len();
    }

    pub fn text(&self) -> String {
        self.value.iter().collect()
    }

    pub fn key(&mut self, key: &str, typed: &str) {
        match key {
            "left" | "ctrl+b" => self.pos = self.pos.saturating_sub(1),
            "right" | "ctrl+f" => self.pos = (self.pos + 1).min(self.value.len()),
            "home" | "ctrl+a" => self.pos = 0,
            "end" | "ctrl+e" => self.pos = self.value.len(),
            "backspace" | "ctrl+h" if self.pos > 0 => {
                self.pos -= 1;
                self.value.remove(self.pos);
            }
            "delete" | "ctrl+d" if self.pos < self.value.len() => {
                self.value.remove(self.pos);
            }
            "ctrl+u" => {
                self.value.drain(..self.pos);
                self.pos = 0;
            }
            "ctrl+k" => self.value.truncate(self.pos),
            _ if !typed.is_empty() && !typed.chars().any(char::is_control) => {
                for c in typed.chars() {
                    self.value.insert(self.pos, c);
                    self.pos += 1;
                }
            }
            _ => {}
        }
    }

    pub fn view(&self) -> String {
        let prompt = "\x1b[37m\x1b[m";
        let cursor = |c: &str| format!("\x1b[7;34m{c}\x1b[m");
        if self.value.is_empty() && !self.placeholder.is_empty() {
            let p: Vec<char> = self.placeholder.chars().collect();
            let min = crate::lip::width(&self.placeholder).min(INPUT_WIDTH + 1);
            let avail = (INPUT_WIDTH + 1).saturating_sub(min);
            let rest: String = p.iter().take(min).skip(1).collect();
            return format!("{prompt}{}{}{}", cursor(&p[0].to_string()), MUTED.render(&rest), MUTED.render(&" ".repeat(avail)));
        }
        let before: String = self.value[..self.pos].iter().collect();
        let mut v = before;
        if self.pos < self.value.len() {
            v += &cursor(&self.value[self.pos].to_string());
            v += &self.value[self.pos + 1..].iter().collect::<String>();
        } else {
            v += &cursor(" ");
        }
        let width = crate::lip::width(&self.text());
        if width <= INPUT_WIDTH {
            let mut padding = INPUT_WIDTH - width;
            if self.pos < self.value.len() {
                padding += 1;
            }
            v += &" ".repeat(padding);
        }
        format!("{prompt}{v}")
    }
}

#[derive(Clone)]
pub struct Tick {
    pub label: String,
    pub value: String,
    pub chosen: bool,
}

#[derive(Clone, Default)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub helper: &'static str,
    pub input: Input,
    pub choices: Vec<&'static str>,
    pub choice: usize,
    pub when: Option<(&'static str, &'static str)>,
    pub fallback: String,
    pub recommended: &'static str,
    pub options: Vec<Tick>,
    pub cursor: usize,
}

impl Field {
    fn input(key: &'static str, label: &'static str, helper: &'static str, fallback: &str, placeholder: &str) -> Field {
        let placeholder = if placeholder.is_empty() { fallback } else { placeholder };
        let input = Input { placeholder: placeholder.into(), ..Default::default() };
        Field { key, label, helper, input, fallback: fallback.into(), ..Default::default() }
    }

    pub fn value(&self) -> String {
        if !self.options.is_empty() {
            return self.options.iter().filter(|o| o.chosen).map(|o| o.value.as_str()).collect::<Vec<_>>().join(",");
        }
        if !self.choices.is_empty() {
            return self.choices[self.choice].into();
        }
        let typed = self.input.text();
        if typed.trim().is_empty() { self.fallback.clone() } else { typed.trim().into() }
    }
}

#[derive(Clone)]
pub struct Wizard {
    admin_port: i64,
    pub fields: Vec<Field>,
    pub step: usize,
    pub err: String,
    original: Option<Profile>,
}

impl Wizard {
    pub fn new(taken: &[i64]) -> Wizard {
        let port = config::free_port(taken).to_string();
        let mut with_port = taken.to_vec();
        with_port.push(config::free_port(taken) as i64);
        let admin_port = config::free_admin_port(&with_port) as i64;
        let mut reach = vec![Tick { label: "This machine only (localhost)".into(), value: format!("ws://localhost:{SFU_PORT}"), chosen: true }];
        for (ip, label) in crate::create::local_addresses() {
            reach.push(Tick { label: format!("{ip}  ({label})"), value: format!("ws://{ip}:{SFU_PORT}"), chosen: false });
        }
        reach.push(Tick { label: "A domain or address I will type".into(), value: DOMAIN_CHOICE.into(), chosen: false });
        let mut domain = Field::input(
            "domain",
            "Its address",
            "Include the scheme. Behind a reverse proxy with TLS this is wss://, otherwise ws:// and the port.",
            "",
            "wss://voice.example.com",
        );
        domain.when = Some(("reach", DOMAIN_CHOICE));
        let fields = vec![
            Field::input("name", "Server name", "Shown to people who connect.", "", "My Gryt Server"),
            Field::input(
                "host",
                "Bind address",
                "0.0.0.0 accepts connections from other machines. Use 127.0.0.1 to keep the server on this one.",
                "0.0.0.0",
                "0.0.0.0",
            ),
            Field::input(
                "port",
                "Port",
                "TCP port exposed by Docker and used by clients. Offered because nothing else on this machine holds it.",
                &port,
                &port,
            ),
            Field {
                key: "security",
                label: "Security level",
                helper: "Strict hides discovery; Community permits local identities.",
                choices: config::SECURITY_LEVELS.to_vec(),
                choice: 1,
                recommended: "balanced",
                ..Default::default()
            },
            Field::input(
                "voice",
                "Voice seats",
                "0 means no limit, which is the server's own default. A cap is about your CPU and upload bandwidth, not about ports.",
                "0",
                "0",
            ),
            Field::input("proxy", "Trusted proxy hops", "Set to 1 for one reverse proxy or tunnel; otherwise leave 0.", "0", "0"),
            Field {
                key: "reach",
                label: "Where will people connect from?",
                helper: "Space ticks, ↑/↓ moves. Tick every route that applies; clients use whichever answers fastest.",
                options: reach,
                ..Default::default()
            },
            domain,
        ];
        Wizard { admin_port, fields, step: 0, err: String::new(), original: None }
    }

    pub fn from_profile(p: &Profile) -> Wizard {
        let mut w = Wizard::new(&[]);
        w.original = Some(p.clone());
        let mut values = std::collections::HashMap::from([
            ("name", p.name.clone()),
            ("host", p.host.clone()),
            ("port", p.port.to_string()),
            ("voice", p.voice_max_users.to_string()),
            ("proxy", p.trusted_proxy_hops.to_string()),
        ]);
        let mut chosen: BTreeSet<String> = p.sfu_web_socket_url.split(',').filter(|e| !e.is_empty()).map(String::from).collect();
        for field in &mut w.fields {
            if let Some(v) = values.get(field.key) {
                field.input.set(v);
            }
            if field.key == "reach" && !p.sfu_web_socket_url.is_empty() {
                for o in &mut field.options {
                    o.chosen = chosen.remove(&o.value);
                }
                if !chosen.is_empty() {
                    field.options.last_mut().expect("the typed choice").chosen = true;
                    values.insert("domain", chosen.iter().cloned().collect::<Vec<_>>().join(","));
                }
            }
            if field.key == "security" {
                if let Some(i) = field.choices.iter().position(|c| *c == p.security) {
                    field.choice = i;
                }
            }
        }
        w
    }

    fn shown(&self, i: usize) -> bool {
        let Some((key, want)) = self.fields[i].when else { return true };
        match self.fields.iter().find(|f| f.key == key) {
            Some(other) if !other.options.is_empty() => other.options.iter().any(|o| o.chosen && o.value == want),
            Some(other) => other.value() == want,
            None => false,
        }
    }

    fn visible(&self) -> Vec<usize> {
        (0..self.fields.len()).filter(|&i| self.shown(i)).collect()
    }

    pub fn progress(&self) -> (usize, usize) {
        let steps = self.visible();
        let at = steps.iter().position(|&i| i == self.step).map_or(1, |n| n + 1);
        (at, steps.len())
    }

    pub fn next(&mut self) {
        if let Err(e) = self.validate_step() {
            self.err = e;
            return;
        }
        self.err.clear();
        let steps = self.visible();
        if let Some(n) = steps.iter().position(|&i| i == self.step) {
            if n + 1 < steps.len() {
                self.step = steps[n + 1];
            }
        }
    }

    pub fn previous(&mut self) {
        self.err.clear();
        let steps = self.visible();
        if let Some(n) = steps.iter().position(|&i| i == self.step).filter(|&n| n > 0) {
            self.step = steps[n - 1];
        }
    }

    pub fn on_last_step(&self) -> bool {
        self.visible().last() == Some(&self.step)
    }

    pub fn complete(&self) -> bool {
        self.on_last_step() && self.validate_step().is_ok()
    }

    pub fn key(&mut self, key: &str, typed: &str) {
        let field = &mut self.fields[self.step];
        if !field.options.is_empty() {
            match key {
                "up" | "k" => field.cursor = field.cursor.saturating_sub(1),
                "down" | "j" if field.cursor + 1 < field.options.len() => field.cursor += 1,
                " " | "space" | "x" => field.options[field.cursor].chosen = !field.options[field.cursor].chosen,
                _ => {}
            }
            return;
        }
        if !field.choices.is_empty() {
            let n = field.choices.len();
            match key {
                "left" | "h" => field.choice = (field.choice + n - 1) % n,
                "right" | "l" | "space" => field.choice = (field.choice + 1) % n,
                _ => {}
            }
            return;
        }
        field.input.key(key, typed);
    }

    fn validate_step(&self) -> Result<(), String> {
        let f = &self.fields[self.step];
        let value = f.value();
        let int = |v: &str| v.parse::<i64>().ok();
        let err = match f.key {
            "name" if value.is_empty() => "enter a server name",
            "port" if !int(&value).is_some_and(|p| (1..=65535).contains(&p)) => "port must be between 1 and 65535",
            "voice" if !int(&value).is_some_and(|n| n >= 0) => "voice seats must be zero or greater",
            "proxy" if !int(&value).is_some_and(|n| (0..=16).contains(&n)) => "proxy hops must be between 0 and 16",
            "reach" if value.is_empty() => "tick at least one way for people to connect",
            "domain" if value.is_empty() => "enter the address, or untick it on the previous step",
            "domain" if !value.starts_with("ws://") && !value.starts_with("wss://") => "start with ws:// or wss://",
            _ => return Ok(()),
        };
        Err(err.into())
    }

    pub fn profile(&self, existing: &[Profile]) -> Result<Profile, String> {
        let value = |key: &str| self.fields.iter().find(|f| f.key == key).map(Field::value).unwrap_or_default();
        let mut p = Profile::new(&value("name"));
        p.extra_env.clear();
        if let Some(o) = &self.original {
            (p.id, p.created_at, p.storage_backend) = (o.id.clone(), o.created_at.clone(), o.storage_backend.clone());
            p.extra_env = o.extra_env.clone();
            // A new JWT secret signs everybody out, so an edit keeps the server's own.
            (p.jwt_secret, p.admin_token, p.admin_port) = (o.jwt_secret.clone(), o.admin_token.clone(), o.admin_port);
        } else if let Some(taken) = existing.iter().find(|e| e.id == p.id) {
            return Err(format!("server {} already exists. Choose a different name, or edit that one with e", config::go_quote(&taken.id)));
        }
        p.host = value("host");
        p.port = value("port").parse().unwrap_or(0);
        p.security = value("security");
        p.voice_max_users = value("voice").parse().unwrap_or(0);
        p.trusted_proxy_hops = value("proxy").parse().unwrap_or(0);
        let mut endpoints = Vec::new();
        for e in value("reach").split(',').filter(|e| !e.is_empty()) {
            if e == DOMAIN_CHOICE {
                let typed = value("domain");
                if !typed.is_empty() {
                    endpoints.push(typed);
                }
            } else {
                endpoints.push(e.to_string());
            }
        }
        p.sfu_web_socket_url = endpoints.join(",");
        if p.admin_port == 0 {
            p.admin_port = self.admin_port;
        }
        p.validate().map(|()| p)
    }
}

pub fn control(f: &Field) -> String {
    if !f.options.is_empty() {
        let lines: Vec<String> = f
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let text = format!("{}{}", if o.chosen { "[x] " } else { "[ ] " }, o.label);
                if i == f.cursor { BOLD.render(&format!("› {text}")) } else { MUTED.render(&format!("  {text}")) }
            })
            .collect();
        return lines.join("\n  ");
    }
    if !f.choices.is_empty() {
        let items: Vec<String> = f
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let label = if *c == f.recommended { format!("{c} (recommended)") } else { c.to_string() };
                if i == f.choice { BOLD.render(&format!("[ {label} ]")) } else { MUTED.render(&format!("  {label}  ")) }
            })
            .collect();
        let mut control = items.join("   ");
        if f.key == "security" {
            let description = match f.choices[f.choice] {
                "strict" => "Accounts only · hidden from discovery · invite-only",
                "community" => "Accounts + local identities · discoverable · invite-only",
                _ => "Accounts only · discoverable · invite-only",
            };
            control += &format!("\n\n  {}", MUTED.render(description));
        }
        return control;
    }
    f.input.view()
}

pub fn progress_dots(step: usize, total: usize) -> String {
    if total > 20 {
        return String::new();
    }
    ACCENT.render(&"●".repeat(step)) + &MUTED.render(&"○".repeat(total.saturating_sub(step)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_keeps_secrets_and_ports() {
        let mut p = Profile::new("Alpha");
        p.admin_port = 5123;
        let edited = Wizard::from_profile(&p).profile(&[p.clone()]).unwrap();
        assert_eq!((edited.jwt_secret, edited.admin_token, edited.admin_port), (p.jwt_secret, p.admin_token, 5123));
    }

    #[test]
    fn creating_refuses_an_existing_id() {
        let existing = Profile::new("My Server");
        let mut w = Wizard::new(&[]);
        w.fields[0].input.set("my server!");
        assert!(w.profile(&[existing]).unwrap_err().contains("\"my-server\" already exists"));
        assert!(w.profile(&[]).is_ok());
    }
}
