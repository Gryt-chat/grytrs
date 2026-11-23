//! `ownDevices.ts`: the words and order of your MLS devices on a server. The list itself is
//! `Driver::own_devices`.

use crate::mls_driver::OwnDevice;

pub const TITLE: &str = "Your devices";
pub const DESCRIPTION: &str = "Each app or browser you use for encrypted DMs is a device. Every server has its own list.";
pub const NO_MLS: &str = "This server doesn't have encrypted DMs.";
pub const NOT_CONNECTED: &str = "Connect to this server to see your devices there.";
pub const FAILED: &str = "Couldn't load your devices here.";
pub const NO_SERVERS: &str = "No servers yet. Join one and it will show up here.";
pub const THIS_DEVICE: &str = "This device";
pub const UNUSED_DAYS: i64 = 30;
pub const REMOVE_UNUSED: &str = "Remove devices not used in 30 days";
pub const NONE_UNUSED: &str = "No devices have gone unused for 30 days.";

/// `RemoveUnusedDevices`' confirm: its title and text, for `n` devices across `servers`.
pub fn unused_confirm(n: usize, servers: &[String]) -> (String, String) {
    let which = if n == 1 { "device" } else { "devices" };
    (
        format!("Remove {n} unused {which}?"),
        format!("None of them has been used for 30 days, on {}. They won't get new encrypted DMs there anymore, and if one connects again it deletes the encrypted DMs it has from there.", servers.join(", ")),
    )
}

/// What a removal says after: one, several, or how many didn't go through. True is good news.
pub fn removed_text(asked: usize, failed: &[String]) -> (String, bool) {
    match (asked, failed) {
        (1, []) => ("Device removed".into(), true),
        (_, []) => (format!("Removed {asked} unused devices"), true),
        (1, [why]) => (why.clone(), false),
        (_, _) => (format!("Removed {}, {} didn't go through.", asked - failed.len(), failed.len()), false),
    }
}

/// This device first, then the rest oldest first, as the server lists them.
pub fn order(devices: &[OwnDevice]) -> Vec<OwnDevice> {
    devices.iter().filter(|d| d.this_device).chain(devices.iter().filter(|d| !d.this_device)).cloned().collect()
}

/// A device in none of your DMs with this one has no certificate here to name it.
pub fn label(device: &OwnDevice) -> &str {
    device.name.as_deref().unwrap_or("Another device")
}

/// True because the server refuses that device id from now on, and the app on it wipes that
/// server's history when it hears so.
pub fn remove_warning(name: Option<&str>, server: &str) -> String {
    let which = name.map_or_else(|| "That device".to_string(), |n| format!("\u{201c}{n}\u{201d}"));
    format!("{which} won't get new encrypted DMs on {server} anymore. The next time it connects, it deletes the encrypted DMs it has from there. To use it again, sign in and approve it like a new device.")
}

/// `newOwnDevices`: the ids now known and the devices new since. The first look is a baseline.
pub fn new_own_devices(known: Option<&[String]>, devices: &[OwnDevice]) -> (Vec<String>, Vec<OwnDevice>) {
    let ids = devices.iter().map(|d| d.device_id.clone());
    let Some(known) = known else { return (ids.collect(), Vec::new()) };
    let fresh = devices.iter().filter(|d| !d.this_device && !known.contains(&d.device_id)).cloned().collect();
    let mut all = known.to_vec();
    all.extend(ids.filter(|id| !known.contains(id)));
    (all, fresh)
}

/// `isUnusedOwnDevice`, with the server's last-seen time already read as milliseconds.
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
