use crate::trf;
use crate::lang::{Msg, msg, tr};
use serde_json::Value;

use crate::invites::encode_uri_component;

pub const PASSKEY_TYPE: &str = "webauthn-passwordless";
pub const ADD_ACTION: &str = "webauthn-register-passwordless";

pub const TITLE: Msg = msg("Passkeys");
pub const TEXT: Msg = msg("Passkeys let you sign in without a password using your fingerprint, face, or device PIN.");
pub const EMPTY: Msg = msg("No passkeys registered yet");
pub const UNNAMED: Msg = msg("Unnamed passkey");
pub const ADD: Msg = msg("Add passkey");
pub const ADDING: &str = "Redirecting...";
pub const RETRY: Msg = msg("Retry");
pub const RENAME: Msg = msg("Rename");
pub const REMOVE_TIP: Msg = msg("Remove passkey");
pub const REMOVE_TITLE: Msg = msg("Remove passkey?");
pub const REMOVE_TEXT: Msg = msg("This passkey will be removed from your account. You won't be able to use it to sign in anymore.");
pub const REMOVE: Msg = msg("Remove");
pub const ADDED: Msg = msg("Passkey added");
pub const REMOVED: Msg = msg("Passkey removed");
pub const RENAMED: Msg = msg("Passkey renamed");
pub const NOT_SIGNED_IN: Msg = msg("Not authenticated");

#[derive(Debug, Clone, PartialEq)]
pub struct Passkey {
    pub id: String,
    pub label: String,
    pub created_ms: i64,
}

impl Passkey {
    pub fn name(&self) -> &str {
        if self.label.is_empty() { tr(UNNAMED) } else { &self.label }
    }

    pub fn added(&self) -> String {
        trf!("Added {date}", date = crate::oidc::registered(self.created_ms.div_euclid(1000)))
    }
}

pub const CREDENTIALS: &str = "/credentials";

pub fn credential_path(id: &str) -> String {
    format!("{CREDENTIALS}/{}", encode_uri_component(id))
}

pub fn label_path(id: &str) -> String {
    format!("{}/label", credential_path(id))
}

pub fn url(issuer: &str, path: &str) -> String {
    format!("{}{path}", crate::oidc::account_url(issuer))
}

pub fn parse(body: &Value) -> Result<Vec<Passkey>, String> {
    let containers = body.as_array().ok_or(tr("The account API answered with something that isn't a list."))?;
    Ok(containers
        .iter()
        .flat_map(|c| c["userCredentialMetadatas"].as_array().into_iter().flatten())
        .map(|m| &m["credential"])
        .filter(|c| c["type"] == PASSKEY_TYPE)
        .filter_map(|c| {
            Some(Passkey {
                id: c["id"].as_str()?.to_string(),
                label: c["userLabel"].as_str().unwrap_or_default().to_string(),
                created_ms: c["createdDate"].as_i64().unwrap_or_default(),
            })
        })
        .collect())
}

pub fn failed(method: &str, path: &str, status: u16) -> String {
    format!("Account API {method} {path} failed ({status})")
}

pub fn new_label(old: &str, typed: &str) -> Option<String> {
    let t = typed.trim();
    (!t.is_empty() && t != old).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_passkeys_come_out_of_the_credential_list() {
        let body: Value = serde_json::from_str(
            r#"[
              {"type":"password","userCredentialMetadatas":[{"credential":{"id":"p1","type":"password","userLabel":"","createdDate":1}}]},
              {"type":"webauthn-passwordless","category":"passwordless","userCredentialMetadatas":[
                {"credential":{"id":"k1","type":"webauthn-passwordless","userLabel":"MacBook","createdDate":1765324800000,"credentialData":"{}"}},
                {"credential":{"id":"k2","type":"webauthn-passwordless","createdDate":1765324800000}}
              ]},
              {"type":"otp","userCredentialMetadatas":[]},
              {"type":"webauthn","userCredentialMetadatas":[{"credential":{"id":"w1","type":"webauthn","userLabel":"Key","createdDate":1}}]}
            ]"#,
        )
        .unwrap();
        let keys = parse(&body).unwrap();
        assert_eq!(keys.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), ["k1", "k2"]);
        assert_eq!(keys[0].name(), "MacBook");
        assert_eq!(keys[1].name(), tr(UNNAMED));
        assert_eq!(keys[0].added(), "Added Dec 10, 2025");
        assert!(parse(&serde_json::json!({"error": "x"})).is_err());
        assert_eq!(parse(&serde_json::json!([{"type": "password"}])).unwrap(), []);
    }

    #[test]
    fn urls_and_labels() {
        let issuer = "https://auth.example/realms/gryt/";
        assert_eq!(url(issuer, CREDENTIALS), "https://auth.example/realms/gryt/account/credentials");
        assert_eq!(credential_path("a b/c"), "/credentials/a%20b%2Fc");
        assert_eq!(url(issuer, &label_path("k1")), "https://auth.example/realms/gryt/account/credentials/k1/label");
        assert_eq!(new_label("Old", "  New "), Some("New".into()));
        assert_eq!(new_label("Old", " Old "), None);
        assert_eq!(new_label("Old", "   "), None);
        assert_eq!(failed("DELETE", "/credentials/k1", 404), "Account API DELETE /credentials/k1 failed (404)");
    }
}
