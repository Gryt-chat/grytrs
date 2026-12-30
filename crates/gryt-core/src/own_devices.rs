use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::mls_driver::OwnDevice;

pub const TITLE: Msg = msg("Your devices");
pub const DESCRIPTION: Msg = msg("Each app or browser you use for encrypted DMs is a device. Every server has its own list.");
pub const NO_MLS: Msg = msg("This server doesn't have encrypted DMs.");
pub const NOT_CONNECTED: Msg = msg("Connect to this server to see your devices there.");
pub const FAILED: Msg = msg("Couldn't load your devices here.");
pub const NO_SERVERS: Msg = msg("No servers yet. Join one and it will show up here.");
pub const THIS_DEVICE: Msg = msg("This device");
pub const UNUSED_DAYS: i64 = 30;
pub const REMOVE_UNUSED: Msg = msg("Remove devices not used in 30 days");
pub const NONE_UNUSED: Msg = msg("No devices have gone unused for 30 days.");

pub fn unused_confirm(n: usize, servers: &[String]) -> (String, String) {
    (
        trn!(n, "Remove {count} unused device?", "Remove {count} unused devices?"),
        trf!("None of them has been used for 30 days, on {servers}. They won't get new encrypted DMs there anymore, and if one connects again it deletes the encrypted DMs it has from there.", servers = servers.join(", ")),
    )
}

pub fn removed_text(asked: usize, failed: &[String]) -> (String, bool) {
    match (asked, failed) {
        (1, []) => (tr("Device removed").into(), true),
        (_, []) => (trn!(asked, "Removed {count} unused device", "Removed {count} unused devices"), true),
        (1, [why]) => (why.clone(), false),
        (_, _) => (trf!("Removed {removed}, {failed} didn't go through.", removed = asked - failed.len(), failed = failed.len()), false),
    }
}

pub fn order(devices: &[OwnDevice]) -> Vec<OwnDevice> {
    devices.iter().filter(|d| d.this_device).chain(devices.iter().filter(|d| !d.this_device)).cloned().collect()
}

pub fn label(device: &OwnDevice) -> &str {
    device.name.as_deref().unwrap_or(tr("Another device"))
}

pub fn remove_warning(name: Option<&str>, server: &str) -> String {
    match name {
        Some(device) => trf!("\u{201c}{device}\u{201d} won't get new encrypted DMs on {server} anymore. The next time it connects, it deletes the encrypted DMs it has from there. To use it again, sign in and approve it like a new device.", device, server),
        None => trf!("That device won't get new encrypted DMs on {server} anymore. The next time it connects, it deletes the encrypted DMs it has from there. To use it again, sign in and approve it like a new device.", server),
    }
}

pub fn new_own_devices(known: Option<&[String]>, devices: &[OwnDevice]) -> (Vec<String>, Vec<OwnDevice>) {
    let ids = devices.iter().map(|d| d.device_id.clone());
    let Some(known) = known else { return (ids.collect(), Vec::new()) };
    let fresh = devices.iter().filter(|d| !d.this_device && !known.contains(&d.device_id)).cloned().collect();
    let mut all = known.to_vec();
    all.extend(ids.filter(|id| !known.contains(id)));
    (all, fresh)
}

pub fn is_unused(device: &OwnDevice, last_seen_ms: Option<i64>, now_ms: i64) -> bool {
    !device.this_device && last_seen_ms.is_some_and(|at| now_ms - at > UNUSED_DAYS * 24 * 60 * 60 * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, this: bool, name: Option<&str>) -> OwnDevice {
        OwnDevice { device_id: id.into(), name: name.map(String::from), added_at: None, last_seen_at: None, this_device: this }
    }

    #[test]
    fn this_device_first_and_names_as_gryt_does() {
        let ordered = order(&[device("a", false, None), device("b", true, Some("Mac")), device("c", false, Some("Phone"))]);
        assert_eq!(ordered.iter().map(|d| d.device_id.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        assert_eq!(label(&ordered[1]), "Another device");
        assert!(remove_warning(Some("Phone"), "Home").starts_with("\u{201c}Phone\u{201d} won't get new encrypted DMs on Home anymore."));
        let day = 24 * 60 * 60 * 1000;
        assert!(is_unused(&device("a", false, None), Some(0), 31 * day));
        assert!(!is_unused(&device("b", true, None), Some(0), 31 * day));
        assert!(!is_unused(&device("a", false, None), None, 31 * day));
        assert_eq!(unused_confirm(1, &["Home".into()]).0, "Remove 1 unused device?");
        let list = [device("a", true, None), device("b", false, None)];
        assert_eq!(new_own_devices(None, &list), (vec!["a".to_string(), "b".to_string()], vec![]));
        let (known, fresh) = new_own_devices(Some(&["a".to_string()]), &list);
        assert_eq!((known.len(), fresh.len(), fresh[0].device_id.as_str()), (2, 1, "b"));
        assert_eq!(removed_text(3, &["x".into()]), ("Removed 2, 1 didn't go through.".into(), false));
    }
}
