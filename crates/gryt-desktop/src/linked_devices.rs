//! "New device linked" (`linkedDevices.ts`): when one of your devices turns up on a server,
//! this one says so, once per device id. Both lists are kept in `gryt-rs`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use gryt_core::mls_driver::OwnDevice;
use gryt_core::pairing::LinkedDeviceNotice;

fn path(name: &str) -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join(name))
}

fn read(name: &str) -> Option<Vec<u8>> {
    path(name).and_then(|p| std::fs::read(p).ok())
}

fn save(name: &str, bytes: serde_json::Result<Vec<u8>>) {
    if let (Some(p), Ok(b)) = (path(name), bytes) {
        crate::mls_desktop::write(&p, &b);
    }
}

/// Device ids already known, per server scope.
static KNOWN: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(|| Mutex::new(read("known-own-devices.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));
static NOTICES: LazyLock<Mutex<Vec<LinkedDeviceNotice>>> = LazyLock::new(|| Mutex::new(read("linked-device-notices.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));

pub fn all() -> Vec<LinkedDeviceNotice> {
    NOTICES.lock().expect("notices").clone()
}

pub fn dismiss(ids: &[String]) {
    let mut n = NOTICES.lock().expect("notices");
    n.retain(|x| !ids.contains(&x.device_id));
    save("linked-device-notices.json", serde_json::to_vec(&*n));
    crate::wake();
}

/// `holdLinkedDeviceNotices`: while this device approves a link, its new device shows up before
/// it's known here, so the checks wait and run again once it's over.
pub static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// `expectOwnDevice`: a device this one linked itself is known already. With no baseline yet,
/// the next look takes one, and that includes it.
pub fn expect(scope: &str, device_id: &str) {
    let mut known = KNOWN.lock().expect("known");
    let Some(ids) = known.get_mut(scope) else { return };
    if !ids.iter().any(|d| d == device_id) {
        ids.push(device_id.into());
        save("known-own-devices.json", serde_json::to_vec(&*known));
    }
}

/// `noteOwnDevices`: compares a server's list with what was known and returns the new ones.
pub fn note(host: &str, scope: &str, devices: &[OwnDevice]) -> Vec<LinkedDeviceNotice> {
    let fresh = {
        let mut known = KNOWN.lock().expect("known");
        let (ids, fresh) = gryt_core::own_devices::new_own_devices(known.get(scope).map(Vec::as_slice), devices);
        known.insert(scope.into(), ids);
        save("known-own-devices.json", serde_json::to_vec(&*known));
        fresh
    };
    if fresh.is_empty() {
        return Vec::new();
    }
    let now = crate::now_ms();
    let added: Vec<LinkedDeviceNotice> = fresh
        .into_iter()
        .map(|d| LinkedDeviceNotice { host: host.into(), at: d.added_at.as_deref().and_then(gryt_core::protocol::iso_to_ms).unwrap_or(now), device_id: d.device_id, name: d.name })
        .collect();
    let mut n = NOTICES.lock().expect("notices");
    n.retain(|x| !added.iter().any(|a| a.device_id == x.device_id));
    n.extend(added.iter().cloned());
    save("linked-device-notices.json", serde_json::to_vec(&*n));
    added
}

/// How many servers the install a notice belongs to turned up on, for its toast.
pub fn servers_for(device_id: &str) -> usize {
    gryt_core::pairing::group_linked_device_notices(&all()).into_iter().find(|g| g.notices.iter().any(|n| n.device_id == device_id)).map_or(1, |g| g.notices.len())
}
