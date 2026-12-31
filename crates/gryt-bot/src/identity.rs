use std::io::Write as _;
use std::path::Path;

use base64::Engine as _;
use gryt_core::identity::{b64url, Identity, BOT_ISSUER};
use serde::Serialize;

use crate::Error;

/// The bot's key, and the id the server derives from it.
pub type BotIdentity = Identity;

/// The bot's private key as a JWK. Whoever has it can sign in as the bot.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct PrivateJwk {
    /// Key type, always `EC`.
    pub kty: String,
    /// The public key's x coordinate, base64url.
    pub x: String,
    /// The public key's y coordinate, base64url.
    pub y: String,
    /// Curve, always `P-256`.
    pub crv: String,
    /// The private key, base64url. Debug output hides it.
    pub d: String,
}

impl std::fmt::Debug for PrivateJwk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrivateJwk").field("kty", &self.kty).field("x", &self.x).field("y", &self.y).field("crv", &self.crv).field("d", &"<redacted>").finish()
    }
}

#[derive(Serialize)]
struct StoredIdentity<'a> {
    v: u8,
    #[serde(rename = "privateJwk")]
    private_jwk: &'a PrivateJwk,
}

fn private_jwk(identity: &Identity) -> PrivateJwk {
    let public = identity.public_jwk();
    PrivateJwk { kty: public.kty.clone(), x: public.x.clone(), y: public.y.clone(), crv: public.crv.clone(), d: b64url(&identity.secret_bytes()) }
}

/// A new identity and its private key, in memory only. Nothing is written to disk.
pub fn create_identity() -> (BotIdentity, PrivateJwk) {
    let identity = Identity::generate_bot();
    let jwk = private_jwk(&identity);
    (identity, jwk)
}

fn file_bytes(jwk: &PrivateJwk) -> String {
    serde_json::to_string_pretty(&StoredIdentity { v: 1, private_jwk: jwk }).expect("plain strings serialise")
}

fn from_file(path: &Path, raw: &str) -> Result<BotIdentity, Error> {
    let not_ours = || Error::new(format!("{} is not a Gryt bot identity file", path.display()));
    let stored: serde_json::Value = serde_json::from_str(raw).map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
    if stored["v"] != 1 || !stored["privateJwk"].is_object() {
        return Err(not_ours());
    }
    let jwk = &stored["privateJwk"];
    if jwk["kty"] != "EC" || jwk["crv"] != "P-256" {
        return Err(Error::new(format!("{}: only a P-256 key can sign ES256", path.display())));
    }
    let d = jwk["d"].as_str().ok_or_else(not_ours)?;
    let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(d).map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
    Identity::from_secret(&secret, BOT_ISSUER).map_err(|e| Error::new(format!("{}: {e}", path.display())))
}

/// Reads the key file at `path`, creating it if it's missing. Errors if it exists but isn't a Gryt bot identity.
pub fn load_identity(path: impl AsRef<Path>) -> Result<BotIdentity, Error> {
    let path = path.as_ref();
    match std::fs::read_to_string(path) {
        Ok(raw) => return from_file(path, &raw),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Error::new(format!("{}: {e}", path.display()))),
        Err(_) => {}
    }

    let (identity, jwk) = create_identity();
    let io = |e: std::io::Error| Error::new(format!("{}: {e}", path.display()));
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let staged = path.with_extension(format!("{}.tmp", identity.subject()));
    let mut file = open.open(&staged).map_err(io)?;
    let written = file.write_all(file_bytes(&jwk).as_bytes()).and_then(|_| file.sync_all());
    drop(file);
    let published = written.and_then(|_| std::fs::hard_link(&staged, path));
    std::fs::remove_file(&staged).map_err(io)?;
    match published {
        Ok(()) => Ok(identity),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => from_file(path, &std::fs::read_to_string(path).map_err(io)?),
        Err(e) => Err(io(e)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn debug_hides_the_private_key() {
        let (_, jwk) = super::create_identity();
        let shown = format!("{jwk:?}");
        assert!(!shown.contains(&jwk.d) && shown.contains("<redacted>"));
    }

    use super::*;
    use gryt_core::identity::jws_parts;
    use serde_json::Value;

    fn dir() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("gryt-bot-identity-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn claims(token: &str) -> (Value, Value) {
        let (h, p, _) = jws_parts(token).unwrap();
        (serde_json::from_str(&h).unwrap(), serde_json::from_str(&p).unwrap())
    }

    #[test]
    fn concurrent_first_launch_uses_one_complete_identity() {
        let path = dir().join("bot.json");
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8).map(|_| scope.spawn(|| {
                barrier.wait();
                load_identity(&path).unwrap().subject().to_string()
            })).collect();
            let ids: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
            let saved = load_identity(&path).unwrap();
            assert!(ids.iter().all(|id| id == saved.subject()));
        });
    }

    #[test]
    fn is_the_same_bot_on_the_second_run() {
        let path = dir().join("stable.json");
        let first = load_identity(&path).unwrap();
        let second = load_identity(&path).unwrap();
        assert_eq!(first.subject(), second.subject());
        assert!(first.subject().starts_with("BOT_"), "lands in the bot namespace");
    }

    #[test]
    fn is_a_different_bot_with_a_different_key_file() {
        let d = dir();
        let a = load_identity(d.join("a.json")).unwrap();
        let b = load_identity(d.join("b.json")).unwrap();
        assert_ne!(a.subject(), b.subject());
    }

    #[cfg(unix)]
    #[test]
    fn writes_the_key_so_only_its_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir().join("perms.json");
        load_identity(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn never_writes_the_private_key_into_a_certificate() {
        let (identity, _) = create_identity();
        let (_, c) = claims(&identity.certificate().unwrap());
        assert!(c["jwk"].is_object(), "carries a key");
        assert!(c["jwk"].get("d").is_none());
        assert_eq!(c["jwk"]["kty"], "EC");
        assert_eq!(c["jwk"]["crv"], "P-256");
    }

    #[test]
    fn signs_a_certificate_that_says_it_vouches_for_itself() {
        let (identity, _) = create_identity();
        let (h, c) = claims(&identity.certificate().unwrap());
        assert_eq!(h["alg"], "ES256");
        assert_eq!(c["iss"], "gryt:bot");
        assert_eq!(c["sub"], identity.subject());
    }

    #[test]
    fn binds_an_assertion_to_one_server_and_one_challenge() {
        let (identity, _) = create_identity();
        let (_, c) = claims(&identity.assertion("chat.example.com", "nonce-123").unwrap());
        assert_eq!(c["aud"], "chat.example.com");
        assert_eq!(c["nonce"], "nonce-123");
        assert_eq!(c["sub"], identity.subject());
    }

    #[test]
    fn refuses_a_file_that_is_not_one_of_ours() {
        let d = dir();
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("junk.json");
        std::fs::write(&path, r#"{"hello":"world"}"#).unwrap();
        let err = load_identity(&path).err().unwrap();
        assert!(err.message.contains("not a Gryt bot identity file"), "{err}");
    }

    #[test]
    fn stores_a_version_so_a_later_format_change_is_recognised() {
        let path = dir().join("versioned.json");
        load_identity(&path).unwrap();
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored["v"], 1);
    }

    const TS_FILE: &str = include_str!("../tests/fixtures/ts-identity.json");

    #[test]
    fn reads_a_file_the_typescript_sdk_wrote_as_the_same_bot() {
        let identity = from_file(Path::new("ts-identity.json"), TS_FILE).unwrap();
        assert_eq!(identity.subject(), "BOT_kSHsYhWoaT6YEoEeJn2FRfQtrP5bwNF5NkylDSm87Fc");
    }

    #[test]
    fn writes_the_same_bytes_the_typescript_sdk_does() {
        let identity = from_file(Path::new("ts-identity.json"), TS_FILE).unwrap();
        assert_eq!(file_bytes(&private_jwk(&identity)), TS_FILE);
    }
}
