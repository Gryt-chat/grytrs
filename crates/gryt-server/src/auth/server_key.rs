use std::path::Path;

use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};

use super::jws::{Claims, b64url, import_p256};

const FILE: &str = "server-identity-key.json";
const PROOF_TTL_SECS: i64 = 60;
const MAX_VOUCH_CHAIN: usize = 16;
const VOUCH_TTL_SECS: i64 = 180 * 86_400;

pub struct ServerKey {
    signing: SigningKey,
    pub public_jwk: Claims,
    pub key_id: String,
    pub vouches: Vec<Value>,
}

impl ServerKey {
    pub fn load(data_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        let path = data_dir.join(FILE);
        let (mut public_jwk, signing, vouches) = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let stored: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                let public = stored["publicJwk"].as_object().cloned().ok_or("publicJwk is not an object")?;
                let d = stored["privateJwk"]["d"].as_str().and_then(|d| super::jws::b64url_decode(d)).ok_or("privateJwk has no d")?;
                let signing = SigningKey::from_slice(&d).map_err(|e| e.to_string())?;
                let vouches = match &stored["vouches"] {
                    Value::Array(a) => a[a.len().saturating_sub(MAX_VOUCH_CHAIN)..].to_vec(),
                    _ => Vec::new(),
                };
                (public, signing, vouches)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let (signing, public, private) = generate();
                write_private(&path, &serde_json::to_string_pretty(&json!({ "publicJwk": public, "privateJwk": private })).unwrap())?;
                (public, signing, Vec::new())
            }
            Err(e) => return Err(e.to_string()),
        };
        if public_jwk.get("kty").and_then(Value::as_str) != Some("EC") || public_jwk.get("crv").and_then(Value::as_str) != Some("P-256") {
            return Err("publicJwk is not a P-256 key".into());
        }
        import_p256(&public_jwk)?;
        public_jwk.insert("use".into(), "sig".into());
        public_jwk.insert("alg".into(), "ES256".into());
        let key_id = super::identity::thumbprint(&public_jwk);
        public_jwk.insert("kid".into(), key_id.clone().into());
        Ok(Self { signing, public_jwk, key_id, vouches })
    }

    pub fn proof(&self, client_nonce: &str, host: Option<&str>, now: i64) -> String {
        let header = json!({ "alg": "ES256", "kid": self.key_id, "jwk": self.public_jwk });
        let mut claims = json!({ "nonce": client_nonce });
        if let Some(h) = host {
            claims["host"] = h.into();
        }
        claims["iss"] = self.key_id.clone().into();
        claims["iat"] = now.into();
        claims["exp"] = (now + PROOF_TTL_SECS).into();
        let input = format!("{}.{}", b64url(header.to_string().as_bytes()), b64url(claims.to_string().as_bytes()));
        let sig: Signature = self.signing.sign(input.as_bytes());
        format!("{input}.{}", b64url(&sig.to_bytes()))
    }
}

pub fn rotate(data_dir: &Path, now: i64) -> Result<(String, String), String> {
    let current = ServerKey::load(data_dir)?;
    let (_, mut public, private) = generate();
    public.insert("use".into(), "sig".into());
    public.insert("alg".into(), "ES256".into());
    let next_id = super::identity::thumbprint(&public);
    public.insert("kid".into(), next_id.clone().into());
    let header = json!({ "alg": "ES256", "kid": current.key_id, "jwk": current.public_jwk });
    let claims = json!({ "prev": current.key_id, "next": next_id, "jwk": public, "iss": current.key_id, "sub": next_id, "iat": now, "exp": now + VOUCH_TTL_SECS });
    let input = format!("{}.{}", b64url(header.to_string().as_bytes()), b64url(claims.to_string().as_bytes()));
    let sig: Signature = current.signing.sign(input.as_bytes());
    let mut vouches = current.vouches;
    vouches.push(format!("{input}.{}", b64url(&sig.to_bytes())).into());
    let vouches = vouches[vouches.len().saturating_sub(MAX_VOUCH_CHAIN)..].to_vec();
    let stored = json!({ "publicJwk": public, "privateJwk": private, "vouches": vouches });
    write_private(&data_dir.join(FILE), &serde_json::to_string_pretty(&stored).unwrap())?;
    Ok((current.key_id, next_id))
}

fn generate() -> (SigningKey, Claims, Value) {
    let signing = SigningKey::random(&mut rand_core::OsRng);
    let point = signing.verifying_key().to_encoded_point(false);
    let (x, y) = (b64url(point.x().unwrap()), b64url(point.y().unwrap()));
    let public = json!({ "kty": "EC", "x": x, "y": y, "crv": "P-256" });
    let private = json!({ "kty": "EC", "x": x, "y": y, "crv": "P-256", "d": b64url(&signing.to_bytes()) });
    (signing, public.as_object().unwrap().clone(), private)
}

pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write as _;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| e.to_string())
}
