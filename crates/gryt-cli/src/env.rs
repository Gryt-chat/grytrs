use std::fs;

use serde::{Deserialize, Serialize};

use crate::config::{self, Profile, SHARED_STORAGE, Store};

pub const SFU_CONTAINER: &str = "gryt-sfu";
pub const MINIO_CONTAINER: &str = "gryt-minio";
pub const MINIO_PORT: u16 = 9000;
pub const SFU_PORT: u16 = 5005;
pub const DEFAULT_STUN: &str = "stun:stun.l.google.com:19302,stun:stun1.l.google.com:19302";
pub const FILESYSTEM_BUCKET: &str = "gryt";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct SharedSecrets {
    pub minio_user: String,
    pub minio_password: String,
    pub bucket: String,
}

pub struct EnvSetting {
    pub key: String,
    pub value: String,
    pub sensitive: bool,
    pub live: bool,
}

fn restart(key: &str, value: impl Into<String>) -> EnvSetting {
    EnvSetting { key: key.into(), value: value.into(), sensitive: false, live: false }
}

fn secret(key: &str, value: impl Into<String>) -> EnvSetting {
    EnvSetting { sensitive: true, ..restart(key, value) }
}

fn live(key: &str, value: impl Into<String>) -> EnvSetting {
    EnvSetting { live: true, ..restart(key, value) }
}

pub fn internal_s3_endpoint() -> String {
    format!("http://{MINIO_CONTAINER}:{MINIO_PORT}")
}

pub fn env_settings(p: &Profile, shared: Option<&SharedSecrets>) -> Vec<EnvSetting> {
    let discoverable = if p.security == "strict" { "false" } else { "true" };
    let tiers = if p.security == "community" { "account,local" } else { "account" };
    let backend = if p.storage_backend == SHARED_STORAGE { "s3" } else { p.storage_backend.as_str() };
    let mut s = vec![
        live("SERVER_NAME", &p.name),
        restart("HOST", "0.0.0.0"),
        restart("PORT", p.port.to_string()),
        restart("DATA_DIR", &p.data_dir),
        restart("GRYT_AUTH_MODE", "required"),
        restart("GRYT_IDENTITY_TIERS", tiers),
        live("SERVER_DISCOVERABLE", discoverable),
        restart("GRYT_TRUSTED_PROXY_HOPS", p.trusted_proxy_hops.to_string()),
        restart("VOICE_MAX_USERS", p.voice_max_users.to_string()),
        restart("STORAGE_BACKEND", backend),
        secret("JWT_SECRET", &p.jwt_secret),
        restart("SFU_WS_HOST", format!("ws://{SFU_CONTAINER}:5005")),
    ];
    let public = if p.sfu_web_socket_url.is_empty() {
        format!("ws://localhost:{SFU_PORT}")
    } else {
        p.sfu_web_socket_url.clone()
    };
    s.push(restart("SFU_PUBLIC_HOST", public));
    s.push(restart("STUN_SERVERS", p.extra_env.get("STUN_SERVERS").map_or(DEFAULT_STUN, String::as_str)));
    if let (true, Some(shared)) = (p.storage_backend == SHARED_STORAGE, shared) {
        s.push(restart("S3_ENDPOINT", internal_s3_endpoint()));
        s.push(restart("S3_REGION", "auto"));
        s.push(secret("S3_ACCESS_KEY_ID", &shared.minio_user));
        s.push(secret("S3_SECRET_ACCESS_KEY", &shared.minio_password));
        s.push(restart("S3_BUCKET", &shared.bucket));
        s.push(restart("S3_FORCE_PATH_STYLE", "true"));
    }
    if p.storage_backend == "filesystem" && !p.extra_env.contains_key("S3_BUCKET") {
        s.push(restart("S3_BUCKET", FILESYSTEM_BUCKET));
    }
    s.push(restart("IMAGE_WORKER_URL", format!("http://gryt-{}-image-worker:8080", p.id)));
    for (key, value) in &p.extra_env {
        let upper = key.to_uppercase();
        let sensitive = ["SECRET", "PASSWORD", "ACCESS_KEY"].iter().any(|w| upper.contains(w))
            || upper.split('_').any(|part| part == "TOKEN" || part == "KEY");
        s.push(EnvSetting { sensitive, ..restart(key, value) });
    }
    s
}

impl Store {
    pub fn shared_dir(&self) -> std::path::PathBuf {
        self.root.join("shared")
    }

    pub fn secrets(&self) -> Result<SharedSecrets, String> {
        let path = self.shared_dir().join("secrets.json");
        if let Ok(data) = fs::read(&path) {
            if let Ok(secrets) = serde_json::from_slice::<SharedSecrets>(&data) {
                if !secrets.minio_password.is_empty() {
                    return Ok(secrets);
                }
            }
        }
        let secrets = SharedSecrets { minio_user: "gryt".into(), minio_password: config::new_secret(), bucket: "gryt".into() };
        config::mkdir_private(&self.shared_dir()).map_err(|e| e.to_string())?;
        config::write_private(&path, config::go_json(&secrets).as_bytes()).map_err(|e| e.to_string())?;
        Ok(secrets)
    }

    pub fn settings(&self, profile: &Profile) -> Result<Vec<EnvSetting>, String> {
        let shared = if profile.storage_backend == SHARED_STORAGE { Some(self.secrets()?) } else { None };
        Ok(env_settings(profile, shared.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_env_sorted_and_sensitive() {
        let mut p = Profile { id: "a".into(), storage_backend: "filesystem".into(), ..Default::default() };
        p.extra_env.insert("Z_PASSWORD".into(), "x".into());
        p.extra_env.insert("A".into(), "y".into());
        let s = env_settings(&p, None);
        let tail: Vec<_> = s.iter().rev().take(2).map(|e| (e.key.as_str(), e.sensitive)).collect();
        assert_eq!(tail, [("Z_PASSWORD", true), ("A", false)]);
        assert!(s.iter().any(|e| e.key == "S3_BUCKET" && e.value == "gryt"));
    }

    #[test]
    fn tokens_and_keys_are_sensitive() {
        let mut p = Profile { id: "a".into(), ..Default::default() };
        for key in ["GRYT_ADMIN_TOKEN", "API_KEY", "PRIVATE_KEY", "KEYCLOAK_URL", "MONKEY", "TOKENIZER"] {
            p.extra_env.insert(key.into(), "x".into());
        }
        let shown: Vec<_> = env_settings(&p, None).into_iter().filter(|e| e.sensitive).map(|e| e.key).collect();
        assert_eq!(shown, ["JWT_SECRET", "API_KEY", "GRYT_ADMIN_TOKEN", "PRIVATE_KEY"]);
    }
}
