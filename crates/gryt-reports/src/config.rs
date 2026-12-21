use std::collections::HashMap;

use crate::json;
use crate::report::Limits;

pub struct RateLimits {
    pub min_interval_sec: i64,
    pub per_minute: i64,
    pub per_hour_per_ip: i64,
    pub per_hour_per_install: i64,
    pub per_day_per_ip: i64,
}

#[derive(Clone)]
pub struct TriageConfig {
    pub enabled: bool,
    pub provider: String,
    pub model: String,
    pub ollama_url: String,
    pub keep_alive: String,
    pub timeout_ms: i64,
    pub think: bool,
    pub draft_think: bool,
    pub num_ctx: i64,
    pub poll_ms: i64,
    pub batch: i64,
    pub max_attempts: i64,
    pub duplicate_window: i64,
}

pub struct AscConfig {
    pub key_id: String,
    pub issuer_id: String,
    pub key_path: String,
    pub app_id: String,
    pub poll_minutes: i64,
    pub api: String,
}

#[derive(Clone)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub pass: Option<String>,
    pub from: String,
    pub from_name: String,
    pub reply_to: Option<String>,
}

pub struct Digest {
    pub enabled: bool,
    pub day: i64,
    pub hour: i64,
    pub smtp: Smtp,
}

pub struct Vikunja {
    pub url: Option<String>,
    pub token: Option<String>,
    pub project_id: i64,
}

pub struct AutoBan {
    pub threshold: i64,
    pub window_hours: i64,
    pub days: i64,
}

pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: String,
    pub version: String,
    pub cors_origins: Vec<String>,
    pub app_keys: HashMap<String, String>,
    pub allow_unkeyed: bool,
    pub require_signature: bool,
    pub max_body_bytes: usize,
    pub report: Limits,
    pub limits: RateLimits,
    pub identifier_days: i64,
    pub trust_proxy: bool,
    pub trusted_proxies: Vec<String>,
    pub unknown_apps_token: Option<String>,
    pub admin_token: Option<String>,
    pub public_url: Option<String>,
    pub discord_webhook_url: Option<String>,
    pub gryt_webhook_url: Option<String>,
    pub notify_on: String,
    pub triage: TriageConfig,
    pub vikunja: Vikunja,
    pub asc: Option<AscConfig>,
    pub digest: Digest,
    pub auto_ban: AutoBan,
    pub ui_dir: String,
    pub oidc: Option<crate::oidc::OidcConfig>,
    pub started_at: i64,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub(crate) fn trimmed(name: &str) -> Option<String> {
    env(name).map(|v| json::utf8(json::trim(&json::u(&v)))).filter(|v| !v.is_empty())
}

fn int(name: &str, fallback: i64, min: i64, max: i64) -> i64 {
    let Some(raw) = env(name) else { return fallback };
    let n = json::to_number(&json::u(&raw));
    if !n.is_finite() {
        eprintln!("[config] {name}=\"{raw}\" is not a number, using {fallback}");
        return fallback;
    }
    (n.floor().min(max as f64).max(min as f64)) as i64
}

fn bool(name: &str, fallback: bool) -> bool {
    match env(name).map(|v| json::utf8(&json::lower(json::trim(&json::u(&v))))) {
        Some(v) if !v.is_empty() => matches!(v.as_str(), "1" | "true" | "yes"),
        _ => fallback,
    }
}

fn list(name: &str) -> Vec<String> {
    env(name).unwrap_or_default().split(',').map(|s| json::utf8(json::trim(&json::u(s)))).filter(|s| !s.is_empty()).collect()
}

fn app_keys(raw: &str) -> HashMap<String, String> {
    let mut keys = HashMap::new();
    for entry in raw.split(',') {
        let t = json::utf8(json::trim(&json::u(entry)));
        if t.is_empty() {
            continue;
        }
        match t.find(':') {
            Some(i) if i > 0 && i != t.len() - 1 => {
                let tr = |s: &str| json::utf8(json::trim(&json::u(s)));
                keys.insert(tr(&t[..i]), tr(&t[i + 1..]));
            }
            _ => eprintln!("[config] ignoring malformed REPORTS_APP_KEYS entry \"{t}\""),
        }
    }
    keys
}

fn unquote(name: &str) -> Option<String> {
    let v = env(name)?;
    let t = json::trim(&json::u(&v)).to_vec();
    let t = t.strip_prefix(&[u16::from(b'"')]).unwrap_or(&t).to_vec();
    Some(json::utf8(t.strip_suffix(&[u16::from(b'"')]).unwrap_or(&t))).filter(|v| !v.is_empty())
}

fn digest() -> Digest {
    let host = trimmed("GRYT_SMTP_HOST").unwrap_or_default();
    Digest {
        enabled: bool("REPORTS_DIGEST_ENABLED", !host.is_empty()),
        day: int("REPORTS_DIGEST_DAY", 1, 0, 6),
        hour: int("REPORTS_DIGEST_HOUR", 9, 0, 23),
        smtp: Smtp {
            host,
            port: int("GRYT_SMTP_PORT", 587, 1, 65535) as u16,
            user: trimmed("GRYT_SMTP_USER"),
            pass: env("GRYT_SMTP_PASS"),
            from: unquote("GRYT_SMTP_FROM").unwrap_or("hello@gryt.chat".into()),
            from_name: unquote("GRYT_SMTP_FROM_NAME").unwrap_or("Gryt".into()),
            reply_to: unquote("GRYT_SMTP_REPLY_TO"),
        },
    }
}

fn asc() -> Option<AscConfig> {
    Some(AscConfig {
        key_id: trimmed("REPORTS_ASC_KEY_ID")?,
        issuer_id: trimmed("REPORTS_ASC_ISSUER_ID")?,
        key_path: trimmed("REPORTS_ASC_KEY_PATH")?,
        app_id: trimmed("REPORTS_ASC_APP_ID")?,
        poll_minutes: int("REPORTS_ASC_POLL_MINUTES", 15, 5, 1440),
        api: asc_api(trimmed("REPORTS_ASC_API_URL"))?,
    })
}

// The signed ASC token goes wherever this points, so plain http is only for a stand-in on this machine.
fn asc_api(set: Option<String>) -> Option<String> {
    let Some(api) = set else { return Some("https://api.appstoreconnect.apple.com".into()) };
    let local = url::Url::parse(&api).ok().is_some_and(|u| {
        u.scheme() == "http"
            && match u.host() {
                Some(url::Host::Domain(d)) => d == "localhost",
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            }
    });
    if api.starts_with("https://") || local {
        return Some(api);
    }
    eprintln!("[config] REPORTS_ASC_API_URL must be https, or http on loopback. TestFlight polling is off.");
    None
}

fn triage() -> TriageConfig {
    let key = trimmed("ANTHROPIC_API_KEY").or_else(|| trimmed("ANTHROPIC_AUTH_TOKEN"));
    let ollama_url = trimmed("REPORTS_OLLAMA_URL").unwrap_or_default();
    let provider = trimmed("REPORTS_TRIAGE_PROVIDER").unwrap_or(if ollama_url.is_empty() { "anthropic" } else { "ollama" }.into());
    let configured = if provider == "ollama" { !ollama_url.is_empty() } else { key.is_some() };
    let enabled = bool("REPORTS_TRIAGE_ENABLED", configured);
    if enabled && !configured {
        eprintln!("[config] Triage is on with provider \"{provider}\" but nothing is configured for it. Reports will queue as pending until there is.");
    }
    let think = bool("REPORTS_TRIAGE_THINK", false);
    TriageConfig {
        enabled,
        model: trimmed("REPORTS_TRIAGE_MODEL").unwrap_or(if provider == "ollama" { "qwen3:8b" } else { "claude-opus-5" }.into()),
        provider,
        ollama_url: if ollama_url.is_empty() { "http://127.0.0.1:11434".into() } else { ollama_url },
        keep_alive: trimmed("REPORTS_OLLAMA_KEEP_ALIVE").unwrap_or("5m".into()),
        timeout_ms: int("REPORTS_TRIAGE_TIMEOUT_MS", 120_000, 5_000, 900_000),
        think,
        draft_think: bool("REPORTS_DRAFT_THINK", think),
        num_ctx: int("REPORTS_OLLAMA_NUM_CTX", 16_384, 2048, 262_144),
        poll_ms: int("REPORTS_TRIAGE_POLL_MS", 15_000, 1000, 3_600_000),
        batch: int("REPORTS_TRIAGE_BATCH", 5, 1, 50),
        max_attempts: int("REPORTS_TRIAGE_MAX_ATTEMPTS", 3, 1, 20),
        duplicate_window: int("REPORTS_TRIAGE_DUPLICATE_WINDOW", 25, 0, 200),
    }
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        let app_keys = app_keys(&env("REPORTS_APP_KEYS").unwrap_or_default());
        let allow_unkeyed = bool("REPORTS_ALLOW_UNKEYED", false);
        if app_keys.is_empty() && !allow_unkeyed {
            return Err("No REPORTS_APP_KEYS configured. This service exposes a public POST endpoint, so it refuses to start without one. Set REPORTS_APP_KEYS (\"mobile:<key>,desktop:<key>\") or REPORTS_ALLOW_UNKEYED=true if you really mean to take reports from anyone.".into());
        }
        if trimmed("REPORTS_ADMIN_TOKEN").is_none() {
            eprintln!("[config] No REPORTS_ADMIN_TOKEN set — the admin inbox is off.");
        }
        let public_url = trimmed("REPORTS_PUBLIC_URL").map(|v| v.strip_suffix('/').map(str::to_string).unwrap_or(v)).filter(|v| !v.is_empty());
        let oidc = crate::oidc::OidcConfig::from_env(public_url.as_deref())?;
        let lim = |n, f, lo, hi| int(n, f, lo, hi) as usize;
        Ok(Config {
            host: env("HOST").unwrap_or("0.0.0.0".into()),
            port: int("PORT", 8080, 1, 65535) as u16,
            data_dir: env("DATA_DIR").unwrap_or("./data".into()),
            version: trimmed("REPORTS_VERSION").map(|v| v.strip_prefix('v').map(str::to_string).unwrap_or(v)).filter(|v| !v.is_empty()).unwrap_or("dev".into()),
            cors_origins: list("REPORTS_CORS_ORIGINS"),
            app_keys,
            allow_unkeyed,
            require_signature: bool("REPORTS_REQUIRE_SIGNATURE", false),
            max_body_bytes: lim("REPORTS_MAX_BODY_BYTES", 256 * 1024, 4096, 4 * 1024 * 1024),
            report: Limits {
                max_message_chars: lim("REPORTS_MAX_MESSAGE_CHARS", 8000, 200, 100_000),
                max_log_lines: lim("REPORTS_MAX_LOG_LINES", 1000, 0, 2000),
                max_log_line_chars: lim("REPORTS_MAX_LOG_LINE_CHARS", 500, 80, 4000),
                max_extra_chars: lim("REPORTS_MAX_EXTRA_CHARS", 8000, 0, 100_000),
            },
            limits: RateLimits {
                min_interval_sec: int("REPORTS_MIN_INTERVAL_SEC", 10, 0, 3600),
                per_minute: int("REPORTS_LIMIT_PER_MINUTE", 3, 1, 1000),
                per_hour_per_ip: int("REPORTS_LIMIT_PER_HOUR_PER_IP", 10, 1, 10_000),
                per_hour_per_install: int("REPORTS_LIMIT_PER_HOUR_PER_INSTALL", 10, 1, 10_000),
                per_day_per_ip: int("REPORTS_LIMIT_PER_DAY_PER_IP", 40, 1, 100_000),
            },
            identifier_days: int("REPORTS_RETAIN_IDENTIFIER_DAYS", 2, 0, 3650),
            trust_proxy: bool("REPORTS_TRUST_PROXY", true),
            trusted_proxies: list("REPORTS_TRUSTED_PROXIES"),
            unknown_apps_token: trimmed("REPORTS_UNKNOWN_APPS_TOKEN"),
            admin_token: trimmed("REPORTS_ADMIN_TOKEN"),
            public_url,
            discord_webhook_url: trimmed("REPORTS_DISCORD_WEBHOOK_URL"),
            gryt_webhook_url: trimmed("REPORTS_GRYT_WEBHOOK_URL"),
            notify_on: env("REPORTS_NOTIFY_ON").unwrap_or("triage".into()),
            triage: triage(),
            asc: asc(),
            digest: digest(),
            vikunja: Vikunja { url: trimmed("REPORTS_VIKUNJA_URL").map(|v| v.strip_suffix('/').map(str::to_string).unwrap_or(v)), token: trimmed("REPORTS_VIKUNJA_TOKEN"), project_id: int("REPORTS_VIKUNJA_PROJECT", 2, 1, 1_000_000) },
            auto_ban: AutoBan { threshold: int("REPORTS_AUTO_BAN_NOISE", 3, 0, 100), window_hours: int("REPORTS_AUTO_BAN_WINDOW_H", 24, 1, 8760), days: int("REPORTS_AUTO_BAN_DAYS", 7, 1, 3650) },
            ui_dir: env("REPORTS_UI_DIR").unwrap_or("./dist-ui".into()),
            oidc,
            started_at: crate::time::now_ms(),
        })
    }
}

#[cfg(test)]
mod asc_api_tests {
    use super::asc_api;

    #[test]
    fn the_asc_url_is_https_or_loopback_http() {
        assert_eq!(asc_api(None).as_deref(), Some("https://api.appstoreconnect.apple.com"));
        for ok in ["https://asc.example", "http://127.0.0.1:9/asc", "http://[::1]:9", "http://localhost:9"] {
            assert_eq!(asc_api(Some(ok.into())).as_deref(), Some(ok));
        }
        for bad in ["http://asc.example", "http://asc.example.localhost.attacker.example", "ftp://127.0.0.1"] {
            assert!(asc_api(Some(bad.into())).is_none(), "{bad}");
        }
    }
}
