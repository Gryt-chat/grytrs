//! `config.ts`: everything read from the environment, once at boot.

pub struct Config {
    pub host: String,
    pub port: u16,
    /// 0 leaves the metrics port off; never publish it.
    pub metrics_port: u16,
    pub data_dir: String,
    pub version: String,
    pub trust_proxy: bool,
    pub trusted_proxies: Vec<String>,
    /// None when no key is configured: that platform is then refused, not faked.
    pub apns: Option<ApnsConfig>,
    pub fcm: Option<FcmConfig>,
    pub registrations_per_hour_per_ip: usize,
    pub pushes_per_minute_per_device: usize,
    pub pushes_per_minute_per_ip: usize,
    pub idle_days: u64,
}

pub struct ApnsConfig {
    pub key_pem: String,
    pub key_id: String,
    pub team_id: String,
    /// The app's bundle id.
    pub topic: String,
}

pub struct FcmConfig {
    pub project_id: String,
    pub client_email: String,
    pub private_key_pem: String,
}

type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

fn set(env: Env, name: &str) -> Option<String> {
    env(name).filter(|v| !v.is_empty())
}

/// `int()`: a whole number of at least 0. shortcut: values past u16/usize range are refused, where TS takes any integer.
fn int<T: TryFrom<u64>>(env: Env, name: &str, fallback: T) -> Result<T, String> {
    let Some(raw) = set(env, name) else { return Ok(fallback) };
    let n = crate::js::number(&raw);
    let whole = n.is_finite() && n.fract() == 0.0 && n >= 0.0;
    whole.then(|| T::try_from(n as u64).ok()).flatten().ok_or_else(|| format!("{name} must be a whole number, got \"{raw}\""))
}

/// A key given inline wins over a path. The error names the variable, never what's in it.
fn secret(env: Env, inline: &str, path: &str) -> Result<Option<String>, String> {
    if let Some(v) = set(env, inline) {
        return Ok(Some(v.replace("\\n", "\n")));
    }
    match set(env, path) {
        Some(p) => std::fs::read_to_string(&p).map(Some).map_err(|e| format!("{path}: {}", e.kind())),
        None => Ok(None),
    }
}

fn apns_from(env: Env) -> Result<Option<ApnsConfig>, String> {
    let Some(key_pem) = secret(env, "APNS_KEY", "APNS_KEY_PATH")? else { return Ok(None) };
    let (Some(key_id), Some(team_id)) = (set(env, "APNS_KEY_ID"), set(env, "APNS_TEAM_ID")) else {
        return Err("APNS_KEY is set, so APNS_KEY_ID and APNS_TEAM_ID are needed too".into());
    };
    Ok(Some(ApnsConfig { key_pem, key_id, team_id, topic: set(env, "APNS_TOPIC").unwrap_or("chat.gryt.app".into()) }))
}

fn fcm_from(env: Env) -> Result<Option<FcmConfig>, String> {
    let Some(raw) = secret(env, "FCM_SERVICE_ACCOUNT", "FCM_SERVICE_ACCOUNT_PATH")? else { return Ok(None) };
    // TS prints JSON.parse's message here, which quotes the file; this says only that it's broken (GRYT-2333).
    let account: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "FCM_SERVICE_ACCOUNT is not valid JSON".to_string())?;
    let field = |k: &str| account.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
    match (field("project_id"), field("client_email"), field("private_key")) {
        (Some(project_id), Some(client_email), Some(private_key_pem)) => Ok(Some(FcmConfig { project_id, client_email, private_key_pem })),
        _ => Err("FCM_SERVICE_ACCOUNT needs project_id, client_email and private_key".into()),
    }
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Self::from(&|k| std::env::var(k).ok())
    }

    pub fn from(env: Env) -> Result<Config, String> {
        Ok(Config {
            host: set(env, "HOST").unwrap_or("0.0.0.0".into()),
            port: int(env, "PORT", 8080)?,
            metrics_port: int(env, "METRICS_PORT", 0)?,
            data_dir: set(env, "DATA_DIR").unwrap_or("./data".into()),
            version: set(env, "PUSH_VERSION").unwrap_or("dev".into()),
            trust_proxy: env("TRUST_PROXY").as_deref() == Some("true"),
            trusted_proxies: env("TRUSTED_PROXIES").unwrap_or_default().split(',').map(|s| crate::js::trim(s).to_string()).filter(|s| !s.is_empty()).collect(),
            apns: apns_from(env)?,
            fcm: fcm_from(env)?,
            registrations_per_hour_per_ip: int(env, "LIMIT_REGISTRATIONS_PER_HOUR_PER_IP", 60)?,
            pushes_per_minute_per_device: int(env, "LIMIT_PUSHES_PER_MINUTE_PER_DEVICE", 20)?,
            pushes_per_minute_per_ip: int(env, "LIMIT_PUSHES_PER_MINUTE_PER_IP", 1200)?,
            idle_days: int(env, "IDLE_DAYS", 120)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_reads_like_ts() {
        let env = |k: &str| match k {
            "PORT" => Some(" 0x1F90 ".into()),
            "TRUSTED_PROXIES" => Some(" 10.0.0.1, ,::1".into()),
            "LIMIT_PUSHES_PER_MINUTE_PER_DEVICE" => Some("".into()),
            _ => None,
        };
        let c = Config::from(&env).unwrap();
        assert_eq!((c.port, c.pushes_per_minute_per_device, c.trusted_proxies.len()), (8080, 20, 2));
        assert!(Config::from(&|k| (k == "IDLE_DAYS").then(|| "1.5".into())).is_err());
        let leaky = |k: &str| (k == "FCM_SERVICE_ACCOUNT").then(|| "{\"private_key\":\"SECRET".into());
        assert!(!Config::from(&leaky).err().unwrap().contains("SECRET"));
    }
}
