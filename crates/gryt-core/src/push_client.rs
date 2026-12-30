use std::collections::BTreeMap;

use rand_core::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::dm_preview;
use crate::http::{self, Body};
use crate::identity::b64url;
use crate::push_rules::{open_preview, DmKeys, Preview, PushState};
use crate::server_pins::base64url_decode;

pub const PUSH_RELAY: &str = "https://push.gryt.chat";
const DM_KEYS_KEPT: usize = 2;
const RESPONSE_CAP: usize = 64 * 1024;

pub struct Relay<'a> {
    pub url: &'a str,
    pub android: bool,
    pub sandbox: bool,
}

pub struct DmRegistration {
    pub mls_device_id: String,
    pub dm_preview_key: String,
    pub dm_preview_sig: String,
}

pub struct Registration<'a> {
    pub access_token: &'a str,
    pub install_id: &'a str,
    pub muted: &'a [String],
    pub loud: &'a [String],
    pub everyone: bool,
    pub dm_text: bool,
    pub device: Option<(&'a str, &'a [u8; 32])>,
}

pub fn tag_of(capability: &str) -> String {
    Sha256::digest(capability.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn new_preview_key(rng: &mut impl RngCore) -> String {
    let mut bytes = [0u8; 32];
    rng.fill_bytes(&mut bytes);
    b64url(&bytes)
}

pub fn new_install_id(rng: &mut impl RngCore) -> String {
    let mut b = [0u8; 16];
    rng.fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b.iter().map(|b| format!("{b:02x}")).collect()
}

impl PushState {
    pub fn has_capability(&self, host: &str) -> bool {
        self.caps.get(host).is_some_and(|c| !c.is_empty())
    }

    pub fn extension_keys(&self) -> BTreeMap<String, String> {
        let mut by_tag = BTreeMap::new();
        for (host, cap) in &self.caps {
            let tag = tag_of(cap);
            if let Some(key) = self.keys.get(host) {
                by_tag.insert(tag.clone(), key.clone());
            }
            if let Some(dm) = self.dm.get(host) {
                by_tag.insert(format!("dm:{tag}"), json!({ "d": dm.device, "k": dm.keys }).to_string());
            }
        }
        by_tag
    }

    pub fn preview_key_for(&mut self, host: &str, rng: &mut impl RngCore) -> Option<String> {
        if !self.has_capability(host) {
            return None;
        }
        Some(self.keys.entry(host.to_string()).or_insert_with(|| new_preview_key(rng)).clone())
    }

    pub fn dm_preview_registration(&mut self, host: &str, device_id: &str, sign_key: &[u8; 32], rng: &mut impl RngCore) -> Option<DmRegistration> {
        if !self.has_capability(host) {
            return None;
        }
        let pair = dm_preview::generate_key_pair(rng);
        let mut keys = vec![b64url(&pair.private_key)];
        if let Some(held) = self.dm.get(host).filter(|held| held.device == device_id) {
            keys.extend(held.keys.iter().cloned());
        }
        keys.truncate(DM_KEYS_KEPT);
        self.dm.insert(host.to_string(), DmKeys { device: device_id.to_string(), keys });
        Some(DmRegistration {
            mls_device_id: device_id.to_string(),
            dm_preview_key: b64url(&pair.public_key),
            dm_preview_sig: dm_preview::sign_key(sign_key, device_id, &pair.public_key),
        })
    }

    pub fn forget_dm_preview(&mut self, host: &str) {
        self.dm.remove(host);
    }

    fn host_with_tag(&self, tag: &str) -> Option<&str> {
        self.caps.iter().find(|(_, cap)| tag_of(cap) == tag).map(|(host, _)| host.as_str())
    }

    pub fn host_for_tag(&self, tag: &str) -> Option<&str> {
        self.host_with_tag(tag)
    }

    pub fn key_for_tag(&self, tag: &str) -> Option<&str> {
        self.keys.get(self.host_with_tag(tag)?).map(String::as_str)
    }

    pub fn open_push_preview(&self, tag: &str, blob: &str) -> Option<Preview> {
        let host = self.host_with_tag(tag)?;
        let head: String = blob.chars().take(4).collect();
        match base64url_decode(&head)?.first() {
            Some(1) => open_preview(blob, tag, self.keys.get(host)?),
            Some(2) => {
                let dm = self.dm.get(host)?;
                dm.keys.iter().find_map(|k| {
                    let key: [u8; 32] = base64url_decode(k)?.try_into().ok()?;
                    dm_preview::open(&key, &dm.device, blob)
                })
                .map(|p| Preview { dm: true, ..p.into() })
            }
            _ => None,
        }
    }
}

async fn drop_at_relay(relay_url: &str, capability: &str) -> bool {
    http::send("DELETE", &format!("{relay_url}/v1/push"), RESPONSE_CAP, Some(capability), None).await.is_ok_and(|r| r.status < 500)
}

pub async fn capability_for(state: &mut PushState, relay: &Relay<'_>, host: &str, token: &str, now: i64, rng: &mut impl RngCore) -> Option<String> {
    let same = state.token.as_deref() == Some(token);
    let empty = PushState::default();
    let current = if same { &*state } else { &empty };
    let opens_ok = !relay.android || current.opens.contains(host);
    if current.capability_is_fresh(host, now) && opens_ok {
        return current.caps.get(host).cloned();
    }
    if let Some(stale) = current.caps.get(host).filter(|c| !c.is_empty()) {
        drop_at_relay(relay.url, stale).await;
    }
    let body = json!({
        "platform": if relay.android { "android" } else { "ios" },
        "token": token,
        "env": if relay.sandbox { "sandbox" } else { "production" },
        "opens": relay.android,
    })
    .to_string();
    let res = http::send("POST", &format!("{}/v1/devices", relay.url), RESPONSE_CAP, None, Some(&Body::json(body.as_bytes()))).await.ok()?;
    if !(200..300).contains(&res.status) {
        return None;
    }
    let capability = serde_json::from_slice::<Value>(&res.body).ok()?.get("capability")?.as_str()?.to_string();
    // trap: every host's dm keys are dropped here on purpose, matching the phone app until GRYT-2492.
    let mut next = PushState { token: Some(token.to_string()), ..Default::default() };
    if same {
        next.caps = std::mem::take(&mut state.caps);
        next.issued = std::mem::take(&mut state.issued);
        next.keys = std::mem::take(&mut state.keys);
        if relay.android {
            next.opens = std::mem::take(&mut state.opens);
        }
    }
    next.caps.insert(host.to_string(), capability.clone());
    next.issued.insert(host.to_string(), now as f64);
    next.keys.insert(host.to_string(), new_preview_key(rng));
    if relay.android {
        next.opens.insert(host.to_string());
    }
    *state = next;
    Some(capability)
}

pub async fn forget_capability(state: &mut PushState, relay_url: &str, host: &str) -> Option<String> {
    let cap = state.caps.get(host).filter(|c| !c.is_empty())?.clone();
    forget(state, host);
    drop_at_relay(relay_url, &cap).await;
    Some(cap)
}

fn forget(state: &mut PushState, host: &str) {
    state.caps.remove(host);
    state.issued.remove(host);
    state.keys.remove(host);
    state.opens.remove(host);
    state.dm.remove(host);
}

// Every server's capability. One the relay didn't answer about stays, so the next try can drop it.
pub async fn leave(state: &mut PushState, relay_url: &str) {
    for (host, cap) in state.caps.clone() {
        if drop_at_relay(relay_url, &cap).await {
            forget(state, &host);
        }
    }
}

fn through_key(list: &[String]) -> Vec<String> {
    let key = list.join("\n");
    if key.is_empty() { Vec::new() } else { key.split('\n').map(String::from).collect() }
}

pub async fn register(state: &mut PushState, relay: &Relay<'_>, host: &str, token: &str, now: i64, r: &Registration<'_>, rng: &mut impl RngCore) -> Option<Value> {
    let capability = capability_for(state, relay, host, token, now, rng).await.filter(|c| !c.is_empty())?;
    let preview_key = state.preview_key_for(host, rng);
    if !r.dm_text {
        state.forget_dm_preview(host);
    }
    let dm = r.device.filter(|_| r.dm_text).and_then(|(id, key)| state.dm_preview_registration(host, id, key, rng));
    let mut payload = json!({
        "accessToken": r.access_token,
        "installId": r.install_id,
        "capability": capability,
        "muted": through_key(r.muted),
        "all": through_key(r.loud),
        "everyone": r.everyone,
    });
    if let Some(key) = preview_key {
        payload["previewKey"] = key.into();
    }
    if let Some(dm) = dm {
        payload["mlsDeviceId"] = dm.mls_device_id.into();
        payload["dmPreviewKey"] = dm.dm_preview_key.into();
        payload["dmPreviewSig"] = dm.dm_preview_sig.into();
    }
    Some(payload)
}

pub async fn unregister(state: &mut PushState, relay_url: &str, host: &str, access_token: &str, install_id: &str) -> Option<Value> {
    forget_capability(state, relay_url, host).await?;
    Some(json!({ "accessToken": access_token, "installId": install_id }))
}

#[tokio::test]
async fn leaving_forgets_every_server_the_relay_answered_about() {
    use std::io::{Read, Write};
    let mut state = PushState { caps: [("one".to_string(), "c1".to_string()), ("two".to_string(), "c2".to_string())].into(), ..Default::default() };
    leave(&mut state, "http://127.0.0.1:1").await;
    assert_eq!(state.caps.len(), 2, "with no answer they stay, for the next try");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let relay = format!("http://{}", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        [(); 2].map(|()| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        })
    });
    leave(&mut state, &relay).await;
    assert!(state.caps.is_empty());
    let [one, two] = served.join().unwrap();
    assert!(one.starts_with("DELETE /v1/push") && one.contains("c1") && two.contains("c2"), "{one}{two}");
}
