use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, TcpListener};
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};

pub const CHANNEL_STABLE: &str = "stable";
pub const CHANNEL_BETA: &str = "beta";
pub const SECURITY_LEVELS: [&str; 3] = ["strict", "balanced", "community"];
pub const SHARED_STORAGE: &str = "shared";
pub const DEFAULT_PORT: u16 = 5000;
pub const ADMIN_PORT_BASE: u16 = 5090;
const ZERO_TIME: &str = "0001-01-01T00:00:00Z";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: i64,
    pub security: String,
    pub data_dir: String,
    #[serde(rename = "sfuWebSocketUrl", skip_serializing_if = "String::is_empty")]
    pub sfu_web_socket_url: String,
    pub voice_max_users: i64,
    pub trusted_proxy_hops: i64,
    pub storage_backend: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jwt_secret: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub admin_token: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub admin_port: i64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_env: BTreeMap<String, String>,
    pub created_at: String,
    pub updated_at: String,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl Profile {
    pub fn new(name: &str) -> Profile {
        let now = now_rfc3339();
        Profile {
            id: slug(name),
            name: name.trim().into(),
            host: "0.0.0.0".into(),
            port: DEFAULT_PORT as i64,
            security: "balanced".into(),
            data_dir: "/data".into(),
            storage_backend: "filesystem".into(),
            jwt_secret: new_secret(),
            admin_token: new_secret(),
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        }
    }

    pub fn address(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn health_url(&self) -> String {
        // Windows refuses to connect to a wildcard address; Go's net.Dial swaps in loopback, so do the same.
        let host = match self.host.as_str() {
            "0.0.0.0" => "127.0.0.1",
            "::" => "::1",
            other => other,
        };
        let shown = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
        format!("http://{shown}:{}/health", self.port)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("server name is required".into());
        }
        if self.id.is_empty() || self.id != slug(&self.id) {
            return Err("server id must contain letters, numbers, or hyphens".into());
        }
        if self.host.parse::<IpAddr>().is_err() && self.host != "localhost" {
            return Err(format!("host {} is not a valid IP address or localhost", go_quote(&self.host)));
        }
        if self.jwt_secret.is_empty() {
            return Err("server has no JWT secret".into());
        }
        if !(1..=65535).contains(&self.port) {
            return Err("port must be between 1 and 65535".into());
        }
        if !SECURITY_LEVELS.contains(&self.security.as_str()) {
            return Err(format!("unknown security level {}", go_quote(&self.security)));
        }
        if !(0..=100000).contains(&self.voice_max_users) {
            return Err("voice seats must be between 0 and 100000".into());
        }
        if !(0..=16).contains(&self.trusted_proxy_hops) {
            return Err("trusted proxy hops must be between 0 and 16".into());
        }
        if !["filesystem", "s3", SHARED_STORAGE].contains(&self.storage_backend.as_str()) {
            return Err("storage backend must be shared, filesystem or s3".into());
        }
        Ok(())
    }
}

pub fn go_quote(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\x07' => out += "\\a",
            '\x08' => out += "\\b",
            '\x0c' => out += "\\f",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '\x0b' => out += "\\v",
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out += &format!("\\x{:02x}", c as u32),
            c if !go_printable(c) => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

// The common non-printing characters strconv.Quote escapes: C1 controls, non-ASCII spaces, separators and format marks.
fn go_printable(c: char) -> bool {
    !matches!(c, '\u{80}'..='\u{a0}' | '\u{ad}' | '\u{1680}' | '\u{2000}'..='\u{200f}' | '\u{2028}'..='\u{202f}' | '\u{205f}'..='\u{206f}' | '\u{3000}' | '\u{feff}')
}

pub fn slug(value: &str) -> String {
    let mut out = String::new();
    for c in value.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

pub fn new_secret() -> String {
    let mut buf = [0u8; 48];
    getrandom::fill(&mut buf).expect("gryt: no entropy available");
    base64::engine::general_purpose::STANDARD.encode(buf)
}

pub fn now_rfc3339() -> String {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    let mut frac = String::new();
    if d.subsec_nanos() != 0 {
        frac = format!(".{:09}", d.subsec_nanos()).trim_end_matches('0').to_string();
    }
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}{frac}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn go_json<T: Serialize>(value: &T) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

pub fn default_root() -> Result<PathBuf, String> {
    if let Ok(custom) = std::env::var("GRYT_CONFIG_DIR") {
        if !custom.trim().is_empty() {
            return Ok(PathBuf::from(custom.trim()));
        }
    }
    dirs::config_dir()
        .map(|d| d.join("gryt"))
        .ok_or_else(|| "find user config directory: neither $XDG_CONFIG_HOME nor $HOME are defined".into())
}

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Preferences {
    #[serde(default)]
    pub channel: String,
}

impl Preferences {
    pub fn is_beta(&self) -> bool {
        self.channel == CHANNEL_BETA
    }
    pub fn image_tag(&self) -> &'static str {
        if self.is_beta() { "latest-beta" } else { "latest" }
    }
}

impl Store {
    pub fn server_dir(&self, id: &str) -> PathBuf {
        self.root.join("servers").join(slug(id))
    }

    pub fn list(&self) -> Result<Vec<Profile>, String> {
        let mut paths: Vec<PathBuf> = match fs::read_dir(self.root.join("servers")) {
            Ok(entries) => entries
                .filter_map(|e| e.ok())
                .map(|e| e.path().join("profile.json"))
                .filter(|p| p.exists())
                .collect(),
            Err(_) => Vec::new(),
        };
        paths.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        let mut profiles = Vec::new();
        for path in paths {
            let data = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let mut profile: Profile =
                serde_json::from_slice(&data).map_err(|e| format!("decode {}: {e}", path.display()))?;
            if profile.jwt_secret.is_empty() {
                profile.jwt_secret = new_secret();
                let _ = self.save(&mut profile.clone());
            }
            if profile.admin_token.is_empty() {
                profile.admin_token = new_secret();
                let _ = self.save(&mut profile.clone());
            }
            profiles.push(profile);
        }
        for i in 0..profiles.len() {
            if profiles[i].admin_port != 0 {
                continue;
            }
            profiles[i].admin_port = free_admin_port(&ports_in_use(&profiles)) as i64;
            let _ = self.save(&mut profiles[i].clone());
        }
        profiles.sort_by_key(|p| p.name.to_lowercase());
        Ok(profiles)
    }

    pub fn save(&self, profile: &mut Profile) -> Result<(), String> {
        if profile.id.is_empty() {
            profile.id = slug(&profile.name);
        }
        if profile.created_at.is_empty() || profile.created_at == ZERO_TIME {
            profile.created_at = now_rfc3339();
        }
        profile.updated_at = now_rfc3339();
        profile.validate()?;
        let dir = self.server_dir(&profile.id);
        mkdir_private(&dir).map_err(|e| format!("create server directory: {e}"))?;
        write_private(&dir.join("profile.json"), format!("{}\n", go_json(profile)).as_bytes())
            .map_err(|e| format!("write profile: {e}"))
    }

    pub fn preferences(&self) -> Preferences {
        let stable = Preferences { channel: CHANNEL_STABLE.into() };
        let Ok(data) = fs::read(self.root.join("preferences.json")) else { return stable };
        match serde_json::from_slice::<Preferences>(&data) {
            Ok(p) if p.channel.trim().is_empty() => stable,
            Ok(p) if p.channel == CHANNEL_BETA => p,
            Ok(_) | Err(_) => stable,
        }
    }

    pub fn set_channel(&self, channel: &str) -> Result<(), String> {
        let channel = if channel == CHANNEL_BETA { CHANNEL_BETA } else { CHANNEL_STABLE };
        mkdir_private(&self.root).map_err(|e| e.to_string())?;
        let prefs = Preferences { channel: channel.into() };
        write_private(&self.root.join("preferences.json"), go_json(&prefs).as_bytes()).map_err(|e| e.to_string())
    }
}

pub fn errno_text(e: &std::io::Error) -> String {
    let text = e.to_string();
    let text = text.split(" (os error").next().unwrap_or(&text);
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_lowercase().chain(chars).collect())
}

pub fn mkdir_private(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

// Writes a fresh 0600 file beside the target and renames it over, so a crash never leaves half a profile.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = path.with_file_name(format!(".{name}.{}-{seq}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = options.open(&temp).and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all())).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn ports_in_use(profiles: &[Profile]) -> Vec<i64> {
    let mut ports = Vec::new();
    for p in profiles {
        ports.push(p.port);
        if p.admin_port > 0 {
            ports.push(p.admin_port);
        }
    }
    ports
}

pub fn free_port(taken: &[i64]) -> u16 {
    free_port_from(DEFAULT_PORT, taken)
}

pub fn free_admin_port(taken: &[i64]) -> u16 {
    free_port_from(ADMIN_PORT_BASE, taken)
}

fn free_port_from(start: u16, taken: &[i64]) -> u16 {
    (start..start + 200)
        .find(|&port| !taken.contains(&(port as i64)) && TcpListener::bind(("0.0.0.0", port)).is_ok())
        .unwrap_or(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_matches_go() {
        assert_eq!(slug("  My Server! 2 "), "my-server-2");
        assert_eq!(slug("--a__b--"), "a-b");
        assert_eq!(slug("Blåbær"), "bl-b-r");
    }

    #[test]
    fn quotes_like_strconv() {
        assert_eq!(go_quote("a\"b\\c\n\x01ø"), "\"a\\\"b\\\\c\\n\\x01ø\"");
        assert_eq!(go_quote("a\u{2028}b\u{feff}\u{a0}\u{85}"), "\"a\\u2028b\\ufeff\\u00a0\\u0085\"");
    }

    #[test]
    fn json_escapes_like_go() {
        assert_eq!(go_json(&"a<b>&"), "\"a\\u003cb\\u003e\\u0026\"");
    }

    #[test]
    fn health_url_dials_loopback_for_wildcards() {
        let at = |host: &str| Profile { host: host.into(), port: 5000, ..Default::default() }.health_url();
        assert_eq!(at("0.0.0.0"), "http://127.0.0.1:5000/health");
        assert_eq!(at("::"), "http://[::1]:5000/health");
        assert_eq!(at("192.168.1.2"), "http://192.168.1.2:5000/health");
        assert_eq!(at("fe80::1"), "http://[fe80::1]:5000/health");
    }

    #[test]
    fn timestamp_shape() {
        let t = now_rfc3339();
        assert!(t.ends_with('Z') && t.len() >= 20 && &t[4..5] == "-" && &t[10..11] == "T", "{t}");
    }

    #[cfg(unix)]
    #[test]
    fn write_private_swaps_the_file_in_whole() {
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("gryt-cli-atomic-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profile.json");
        fs::write(&path, "old").unwrap();
        let mut reader = fs::File::open(&path).unwrap();
        write_private(&path, b"new").unwrap();
        let mut seen = String::new();
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "old", "a reader saw the file rewritten in place");
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "a temp file was left behind");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_private_tightens_an_existing_file() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("gryt-cli-private-{}", std::process::id()));
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"new").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        let _ = fs::remove_file(&path);
    }
}
