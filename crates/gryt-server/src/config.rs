use std::collections::HashMap;

const DEV_CORS_ORIGINS: [&str; 2] = ["http://localhost:3666", "http://127.0.0.1:3666"];
pub(crate) const PORTED_FROM: &str = "1.13.2";
const JWT_SECRET_FILE: &str = "jwt_secret";
const PLACEHOLDER_SECRETS: [&str; 3] = ["your-secret-key-change-in-production", "change-me-in-production", "change-me-to-something-random"];
const DEFAULT_TRUSTED_CERT_ISSUERS: &str = "https://id.gryt.chat";
const DEFAULT_CORS_ORIGINS: &str = "http://127.0.0.1:15738,https://app.gryt.chat,https://beta.gryt.chat";

#[derive(Debug, Clone, PartialEq)]
pub enum Service {
    InService,
    Closed,
    Misconfigured { var: &'static str, value: String },
}

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: std::path::PathBuf,
    pub server_name: Option<String>,
    pub description: Option<String>,
    pub instance_id: Option<String>,
    pub cors_origins: Vec<String>,
    pub identity_tiers: Vec<&'static str>,
    pub require_server_key: bool,
    pub uploads_disabled: bool,
    pub theme_art: bool,
    pub sockets_per_ip: usize,
    pub production: bool,
    pub jwt_secret: String,
    pub member_secret: String,
    pub trusted_cert_issuers: Vec<String>,
    pub service: Service,
    pub refresh_token_ttl_days: i64,
    pub trusted_proxy_hops: usize,
    pub rate_limits_off: bool,
    pub server_id: String,
    pub server_version: String,
    pub mls_retention_days: i64,
    pub link_history_max_mb: usize,
    pub external_host: Option<String>,
    pub sfu_hosts: Vec<String>,
    pub sfu_ws_host: Option<String>,
    pub display_name: Option<String>,
    pub discoverable: bool,
    pub lan_join: bool,
    pub mdns: bool,
    pub sfu_secret: Option<String>,
    pub stun_hosts: Vec<String>,
    pub voice_seat_limit: Option<i64>,
    pub plan_video_max: Option<String>,
    pub giphy_key: Option<String>,
    pub max_members: Option<i64>,
    pub voice_channel_id: Option<String>,
    pub voice_channel_name: Option<String>,
    pub additional_channels: Option<String>,
    pub metrics_port: u16,
    pub metrics_host: String,
    pub message_cache_ttl_ms: Option<i64>,
    pub browser: Option<crate::browser_process::Settings>,
    // The identities the server made for its own browsers. They are never listed as members.
    pub browser_ids: Vec<String>,
    // Made anew at every start. Whoever joins with it is one of them, before they've proven who they are.
    pub browser_pass: Option<String>,
    pub browser_linger: std::time::Duration,
}

impl Config {
    // Compared as hashes, so the time it takes tells nothing.
    pub fn has_browser_pass(&self, given: Option<&str>) -> bool {
        use sha2::{Digest, Sha256};
        self.browser_pass.as_deref().zip(given).is_some_and(|(p, g)| Sha256::digest(p) == Sha256::digest(g))
    }

    pub fn is_browser(&self, gryt_user_id: &str) -> bool {
        self.browser_ids.iter().any(|id| id == gryt_user_id)
    }

    pub fn from_env() -> Self {
        Self::from_map(&std::env::vars().collect())
    }

    pub fn from_map(env: &HashMap<String, String>) -> Self {
        let get = |k: &str| env.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let production = get("NODE_ENV").is_some_and(|v| v.eq_ignore_ascii_case("production"));
        let mut cors_origins: Vec<String> = get("CORS_ORIGIN")
            .unwrap_or(DEFAULT_CORS_ORIGINS)
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if !production {
            cors_origins.extend(DEV_CORS_ORIGINS.map(String::from));
        }
        Self {
            host: get("HOST").unwrap_or("127.0.0.1").to_string(),
            external_host: get("EXTERNAL_HOST").map(String::from),
            sfu_hosts: get("SFU_PUBLIC_HOST").or(get("SFU_WS_HOST")).unwrap_or("").split(',').map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect(),
            sfu_ws_host: get("SFU_WS_HOST").map(String::from),
            display_name: get("SERVER_DISPLAY_NAME").or(get("SERVER_NAME")).map(String::from),
            discoverable: get("SERVER_DISCOVERABLE").is_none_or(|v| v.to_lowercase() != "false"),
            lan_join: get("GRYT_LAN_JOIN").is_none_or(|v| v.to_lowercase() != "false"),
            mdns: get("GRYT_MDNS").is_none_or(|v| v.to_lowercase() != "false"),
            sfu_secret: get("SERVER_PASSWORD").map(str::trim).filter(|s| !s.is_empty()).map(String::from),
            stun_hosts: if env.get("DISABLE_STUN").is_some_and(|v| v.to_lowercase() == "true") {
                Vec::new()
            } else {
                get("STUN_SERVERS").unwrap_or("").split(',').filter(|h| !h.is_empty()).map(String::from).collect()
            },
            voice_seat_limit: crate::js::parse_int(get("VOICE_MAX_USERS").unwrap_or("0")).filter(|n| *n > 0),
            plan_video_max: get("GRYT_PLAN_VIDEO_MAX").map(String::from),
            giphy_key: get("GRYT_GIPHY_KEY").map(String::from),
            max_members: crate::js::parse_int(get("MAX_MEMBERS").unwrap_or("100")),
            voice_channel_id: get("VOICE_CHANNEL_ID").map(String::from),
            voice_channel_name: get("VOICE_CHANNEL_NAME").map(String::from),
            link_history_max_mb: get("GRYT_LINK_HISTORY_MAX_MB").and_then(|v| v.parse().ok()).unwrap_or(1024),
            additional_channels: get("ADDITIONAL_CHANNELS").map(String::from),
            data_dir: get("DATA_DIR").unwrap_or("./data").into(),
            port: get("PORT").and_then(|p| p.parse().ok()).unwrap_or(5000),
            server_name: get("SERVER_NAME").map(String::from),
            description: get("SERVER_DESCRIPTION").map(String::from),
            instance_id: get("SERVER_INSTANCE_ID").map(String::from),
            sockets_per_ip: get("GRYT_SOCKETS_PER_IP").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(64),
            cors_origins,
            identity_tiers: identity_tiers(get("GRYT_IDENTITY_TIERS").unwrap_or("")),
            require_server_key: get("GRYT_REQUIRE_SERVER_KEY") != Some("false"),
            theme_art: !env.get("DISABLE_THEME_ART").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")),
            uploads_disabled: ["DISABLE_UPLOADS", "DISABLE_S3"]
                .iter()
                .any(|k| get(k).is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))),
            production,
            member_secret: get("JWT_SECRET").unwrap_or("").to_string(),
            jwt_secret: get("JWT_SECRET").unwrap_or("").to_string(),
            trusted_cert_issuers: list(get("GRYT_TRUSTED_CERT_ISSUERS").unwrap_or(""), |s| s.trim_end_matches('/').trim())
                .unwrap_or_else(|| vec![DEFAULT_TRUSTED_CERT_ISSUERS.into()]),
            service: service(env),
            server_id: server_id(env),
            server_version: get("SERVER_VERSION").unwrap_or(PORTED_FROM).into(),
            mls_retention_days: env
                .get("MLS_RETENTION_DAYS")
                .map(|v| crate::js::trim(v))
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|v| v.parse().ok())
                .filter(|d| (1..=30).contains(d))
                .unwrap_or(30),
            refresh_token_ttl_days: get("REFRESH_TOKEN_TTL_DAYS").and_then(crate::js::parse_int).filter(|d| *d != 0).unwrap_or(7),
            rate_limits_off: match get("GRYT_DISABLE_RATE_LIMITS") {
                Some("true") => true,
                Some("false") => false,
                _ => std::env::args().any(|a| a == "--dev"),
            },
            trusted_proxy_hops: get("GRYT_TRUSTED_PROXY_HOPS").and_then(crate::js::parse_int).filter(|h| *h > 0).unwrap_or(0) as usize,
            metrics_port: match get("METRICS_PORT").map(str::parse::<u16>) {
                None => 9091,
                Some(Ok(p)) => p,
                Some(Err(_)) => 0,
            },
            metrics_host: get("METRICS_HOST").unwrap_or("127.0.0.1").to_string(),
            message_cache_ttl_ms: get("MESSAGE_CACHE_TTL_MS").map_or(Some(30_000), crate::js::parse_int),
            browser: crate::browser_process::Settings::from(get),
            browser_ids: vec![],
            browser_pass: None,
            browser_linger: std::time::Duration::from_secs(get("GRYT_BROWSER_LINGER_SECONDS").and_then(|v| v.parse().ok()).unwrap_or(15)),
        }
    }

    pub fn startup_error(&self) -> Option<&'static str> {
        if !self.production {
            return None;
        }
        if self.jwt_secret.is_empty() {
            return Some("FATAL: JWT_SECRET is not set. Set a strong secret via JWT_SECRET env var before running in production.");
        }
        PLACEHOLDER_SECRETS.contains(&self.jwt_secret.as_str()).then_some(
            "FATAL: JWT_SECRET is the placeholder from an example file. Set a strong secret via JWT_SECRET env var before running in production.",
        )
    }

    pub fn load_jwt_secret(&mut self) -> Result<(), String> {
        if self.jwt_secret.is_empty() {
            self.jwt_secret = stored_secret(&self.data_dir)?;
            self.member_secret = self.jwt_secret.clone();
        }
        Ok(())
    }
}

fn stored_secret(dir: &std::path::Path) -> Result<String, String> {
    let path = dir.join(JWT_SECRET_FILE);
    match std::fs::read_to_string(&path) {
        Ok(s) if s.trim().len() >= 32 => return Ok(s.trim().to_string()),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut b = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    let secret: String = b.iter().map(|x| format!("{x:02x}")).collect();
    crate::auth::server_key::write_private(&path, &secret)?;
    Ok(secret)
}

fn server_id(env: &HashMap<String, String>) -> String {
    let name = env.get("SERVER_NAME").filter(|v| !v.is_empty()).map_or("unknown_server", String::as_str);
    let mut out = String::new();
    let mut in_space = false;
    for c in name.chars() {
        let space = crate::js::trim(c.encode_utf8(&mut [0; 4])).is_empty();
        if !space {
            out.push(c);
        } else if !in_space {
            out.push('_');
        }
        in_space = space;
    }
    let port = env.get("PORT").map_or("5000", String::as_str);
    let instance = env.get("SERVER_INSTANCE_ID").filter(|v| !v.is_empty()).map_or("default", String::as_str);
    format!("{}_{port}_{instance}", out.to_lowercase())
}

fn service(env: &HashMap<String, String>) -> Service {
    let (var, raw) = match (env.get("GRYT_SERVER_ENABLED"), env.get("GRYT_AUTH_MODE")) {
        (Some(v), _) => ("GRYT_SERVER_ENABLED", v),
        (None, Some(v)) => ("GRYT_AUTH_MODE", v),
        (None, None) => return Service::InService,
    };
    let value = crate::js::trim(raw).to_lowercase();
    match value.as_str() {
        "" | "true" | "on" | "yes" | "1" | "enabled" | "required" => Service::InService,
        "false" | "off" | "no" | "0" | "disabled" => Service::Closed,
        _ => Service::Misconfigured { var, value },
    }
}

fn list(raw: &str, norm: fn(&str) -> &str) -> Option<Vec<String>> {
    let v: Vec<String> = raw.split(',').map(norm).filter(|s| !s.is_empty()).map(String::from).collect();
    (!v.is_empty()).then_some(v)
}

fn identity_tiers(raw: &str) -> Vec<&'static str> {
    let mut tiers = Vec::new();
    for t in raw.split(',').map(|s| s.trim().to_ascii_lowercase()) {
        let tier = match t.as_str() {
            "account" => "account",
            "local" => "local",
            _ => continue,
        };
        if !tiers.contains(&tier) {
            tiers.push(tier);
        }
    }
    if tiers.is_empty() { vec!["account"] } else { tiers }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(pairs: &[(&str, &str)]) -> Config {
        Config::from_map(&pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn version_is_the_ported_release_unless_set() {
        assert_eq!(cfg(&[]).server_version, PORTED_FROM);
        assert_eq!(cfg(&[("SERVER_VERSION", "")]).server_version, PORTED_FROM);
        assert_eq!(cfg(&[("SERVER_VERSION", "9.9.9")]).server_version, "9.9.9");
    }

    #[test]
    fn defaults_match_the_ts_server() {
        let c = cfg(&[]);
        assert_eq!((c.host.as_str(), c.port), ("127.0.0.1", 5000));
        assert_eq!(c.identity_tiers, ["account"]);
        assert!(c.cors_origins.contains(&"https://app.gryt.chat".to_string()));
        assert!(c.cors_origins.contains(&"http://localhost:3666".to_string()));
        assert!(!c.uploads_disabled);
    }

    #[test]
    fn metrics_stay_on_this_machine_unless_told_otherwise() {
        assert_eq!(cfg(&[]).metrics_host, "127.0.0.1");
        assert_eq!(cfg(&[("METRICS_HOST", "0.0.0.0")]).metrics_host, "0.0.0.0");
    }

    #[test]
    fn production_drops_the_dev_origins() {
        let c = cfg(&[("NODE_ENV", "Production"), ("CORS_ORIGIN", " https://a.test ,,")]);
        assert_eq!(c.cors_origins, ["https://a.test"]);
    }

    #[test]
    fn lan_joins_stay_on_unless_turned_off() {
        assert!(cfg(&[]).lan_join);
        assert!(!cfg(&[("GRYT_LAN_JOIN", "False")]).lan_join);
    }

    #[test]
    fn mdns_stays_on_unless_turned_off() {
        assert!(cfg(&[]).mdns);
        assert!(!cfg(&[("GRYT_MDNS", "FALSE")]).mdns);
    }

    #[test]
    fn tiers_dedupe_and_never_widen_on_junk() {
        assert_eq!(cfg(&[("GRYT_IDENTITY_TIERS", "Local, account,local")]).identity_tiers, ["local", "account"]);
        assert_eq!(cfg(&[("GRYT_IDENTITY_TIERS", "bot,anyone")]).identity_tiers, ["account"]);
    }

    #[test]
    fn issuers_lose_trailing_slashes_and_a_missing_secret_stops_production() {
        assert_eq!(cfg(&[]).trusted_cert_issuers, ["https://id.gryt.chat"]);
        assert_eq!(cfg(&[("GRYT_TRUSTED_CERT_ISSUERS", "https://a.test//, ,https://b.test")]).trusted_cert_issuers, ["https://a.test", "https://b.test"]);
        assert!(cfg(&[]).startup_error().is_none());
        assert!(cfg(&[("NODE_ENV", "production")]).startup_error().is_some());
        assert!(cfg(&[("NODE_ENV", "production"), ("JWT_SECRET", "s")]).startup_error().is_none());
        assert!(cfg(&[("NODE_ENV", "production"), ("JWT_SECRET", "change-me-in-production")]).startup_error().is_some());
        assert!(cfg(&[("JWT_SECRET", "change-me-in-production")]).startup_error().is_none());
    }

    #[test]
    fn without_a_jwt_secret_one_is_made_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("gryt-server-jwt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = dir.to_string_lossy().to_string();
        let mut first = cfg(&[("DATA_DIR", &data)]);
        first.load_jwt_secret().unwrap();
        assert_eq!(first.jwt_secret.len(), 64);
        assert_eq!(first.member_secret, first.jwt_secret);
        let mut again = cfg(&[("DATA_DIR", &data)]);
        again.load_jwt_secret().unwrap();
        assert_eq!(again.jwt_secret, first.jwt_secret);
        let mut set = cfg(&[("DATA_DIR", &data), ("JWT_SECRET", "s")]);
        set.load_jwt_secret().unwrap();
        assert_eq!(set.jwt_secret, "s");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_service_name_wins_even_when_empty() {
        assert_eq!(cfg(&[]).service, Service::InService);
        assert_eq!(cfg(&[("GRYT_AUTH_MODE", " Disabled ")]).service, Service::Closed);
        assert_eq!(cfg(&[("GRYT_SERVER_ENABLED", ""), ("GRYT_AUTH_MODE", "off")]).service, Service::InService);
        let bad = Service::Misconfigured { var: "GRYT_SERVER_ENABLED", value: "nope".into() };
        assert_eq!(cfg(&[("GRYT_SERVER_ENABLED", "NOPE")]).service, bad);
    }

    #[test]
    fn server_id_is_name_port_and_instance() {
        assert_eq!(cfg(&[]).server_id, "unknown_server_5000_default");
        assert_eq!(cfg(&[("SERVER_NAME", " My  Server\t"), ("PORT", "05001"), ("SERVER_INSTANCE_ID", "b")]).server_id, "_my_server__05001_b");
    }

    #[test]
    fn either_flag_turns_uploads_off() {
        assert!(cfg(&[("DISABLE_S3", " TRUE ")]).uploads_disabled);
        assert!(!cfg(&[("DISABLE_UPLOADS", "1")]).uploads_disabled);
    }
}
