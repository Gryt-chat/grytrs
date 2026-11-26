//! The client's `hostedServers.ts`: the servers this app hosts, behind the rail.

use crate::invites::normalize_host;

const MY_SERVERS: &str = "my-servers";

/// `hostedServerAt`: which hosted server is behind a rail entry, matched on its
/// loopback address. `server_urls` are the hosted servers' addresses, in order.
pub fn hosted_server_at(host: &str, server_urls: &[Option<&str>]) -> Option<usize> {
    if host.is_empty() {
        return None;
    }
    server_urls.iter().position(|url| url.is_some_and(|u| !u.is_empty() && normalize_host(u) == host))
}

/// `manageServerTab`: the settings tab for My servers, brought to one server's card.
pub fn manage_server_tab(id: &str) -> String {
    format!("{MY_SERVERS}/{id}")
}

/// `serverToManage`: which server a settings tab asks My servers to show, if any.
pub fn server_to_manage(tab: &str) -> Option<&str> {
    let mut parts = tab.split('/');
    let destination = parts.next()?;
    let id = parts.next().filter(|id| !id.is_empty())?;
    (destination == MY_SERVERS).then_some(id)
}

/// `AddNewServer`'s steps, `STEP_TITLE` and `stepDescription`, on a build with a server bundled.
pub const CHOOSE_TITLE: &str = "Add a server";
pub const CHOOSE_DESCRIPTION: &str = "Start one of your own, or join somebody else's.";
pub const CREATE_TITLE: &str = "Create a server";
pub const CREATE_DESCRIPTION: &str = "Run it yourself, or let us run it for you.";
pub const HOST_TITLE: &str = "Create your server";
pub const HOST_DESCRIPTION: &str = "It runs on this machine, and your friends connect to you.";
pub const DOOR_JOIN: (&str, &str) = ("Join", "You have an invite");
pub const DOOR_CREATE: (&str, &str) = ("Create", "Start your own");
pub const COMMUNITY_CHIP: &str = "Come say hi in our community server \u{1f44b}";
pub const ON_THIS_COMPUTER: (&str, &str) = ("On this computer", "Free. Online while this computer is on.");
pub const GRYT_CLOUD: (&str, &str) = ("Gryt Cloud", "Coming soon. Always online.");
pub const CLOUD_URL: &str = "https://gryt.chat/cloud";
pub const MANAGE_IN_SETTINGS: &str = "Manage in settings";

/// "Already running one." or "Already running 3.", before Manage in settings.
pub fn already_running(n: usize) -> String {
    if n == 1 { "Already running one.".into() } else { format!("Already running {n}.") }
}

/// `CreateServerPanel`.
pub const DEFAULT_NAME: &str = "My Server";
pub const NAME_MAX: usize = 64;
pub const PORT_LABEL: &str = "Port";
pub const PORT_AVAILABLE: &str = "Available";
pub const PORT_TAKEN: &str = "Something else is using this port";
pub const PORT_INVALID: &str = "Must be a number between 1 and 65535";
pub const PORT_CHECKING: &str = "Checking\u{2026}";
pub const PORT_DEBOUNCE_MS: u64 = 400;
pub const LAN_CHECKBOX: &str = "Let others on my network find it";
pub const CREATE_FAILED: &str = "Could not create the server. The startup log has the details.";
pub const DISMISS: &str = "Dismiss";
pub const CREATE: &str = "Create";
pub const CREATING: &str = "Creating\u{2026}";

/// What the port field holds: digits only, five at most, as the field's filter and `maxLength` keep it.
pub fn port_field(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_digit).take(5).collect()
}

/// `MyServersSettings` with a server bundled.
pub const MY_SERVERS_INTRO: &str = "Servers Gryt runs on this machine. They are yours: each one holds its own messages and members, and is only reachable while it is running and this machine is on.";
pub const NONE_YET: &str = "You are not running one yet.";
pub const HOST_A_SERVER: &str = "Host a server";
pub const HOST_ANOTHER: &str = "Host another server";
pub const RUNNING: &str = "Running";
pub const STARTING: &str = "Starting\u{2026}";
pub const STOPPED: &str = "Stopped";
pub const ON_YOUR_NETWORK: &str = "On your network";
pub const START: &str = "Start";
pub const STOP: &str = "Stop";
pub const OPEN: &str = "Open";
pub const AUTO_START: &str = "Start automatically with app";
pub const SERVER_LOGS: &str = "Server logs";

/// `EmbeddedServerLogs`.
pub const LOG_SOURCES: [(&str, &str); 4] = [("all", "All"), ("server", "Server"), ("sfu", "SFU"), ("worker", "Worker")];
pub const LOG_LEVELS: [(&str, &str); 4] = [("debug", "Debug"), ("info", "Info"), ("warn", "Warnings"), ("error", "Errors")];
pub const CLEAR: &str = "Clear";
pub const LOGS_EMPTY: &str = "Nothing yet. Start the server and its output shows up here.";
pub const LOGS_FILTERED: &str = "Nothing at this level from this source.";
/// The chip on each line, `SOURCE_LABEL`.
pub fn source_label(source: &str) -> &'static str {
    match source {
        "sfu" => "SFU",
        "worker" => "Media worker",
        _ => "Server",
    }
}

/// `HostedServerCard`'s Delete, addresses and ports.
pub const DELETE: &str = "Delete";
pub const DELETE_CONFIRM: &str = "Delete for good";
pub fn delete_title(name: &str) -> String {
    format!("Delete {name}?")
}
pub const DELETE_DESCRIPTION: &str = "This deletes the server and everything on it \u{2014} its messages, its members, its uploads and its identity key. There is no other copy.";
pub const DELETE_REJOIN: &str = "Anybody who joined cannot rejoin a replacement, even with the same name and port.";
pub const ADDRESSES_TITLE: &str = "Advertised addresses";
pub const NO_EXTERNAL_ADDRESS: &str = "no external address";
pub const ADDRESSES_AUTO: &str = ". Gryt adds usable addresses from this machine automatically.";
pub const ADDRESSES_NOTE: &str = "If people can chat but nobody can hear anyone, this is the first thing to check: voice connects directly to these addresses, so an address that is wrong, or a UDP port that is not forwarded, breaks audio and nothing else. It can only be tested from outside your network.";
pub const ADDRESSES_LABEL: &str = "Public IPs or hostnames";
pub const ADDRESSES_PLACEHOLDER: &str = "203.0.113.10, voice.example.com";
pub const SAVE: &str = "Save";
pub const ADDRESSES_STOP_FIRST: &str = "Stop the server before changing these addresses.";
pub const ADDRESSES_FAILED: &str = "Use IPv4 addresses or fully qualified hostnames without ports. Not 0.0.0.0 or 127.0.0.1 \u{2014} those mean \"this machine\" to whoever reads them, so a client sent one looks for the server on its own computer.";
pub const PORTS_TITLE: &str = "Open these ports";
pub const PORTS_NOTE: &str = "Open these on this machine, and forward them on your router as well if anyone is joining from outside your network. The UDP one is the one people miss: it is a different protocol from the other two, and everything except voice works without it.";
pub const PORT_FIELDS: [&str; 3] = ["TCP, the server", "TCP, voice signalling", "UDP, voice and video"];
pub const PORTS_STOP_FIRST: &str = "Stop the server before changing its ports.";
pub const PORTS_SAVED: &str = "Saved. Remember to forward the new port, if you had forwarded the old one.";
pub const PORTS_SHARED: &str = "Voice signalling is shared by every server this app hosts, so changing those two changes them for all of them.";
pub const PORTS_GONE: &str = "That server no longer exists";

/// `addresses.split(",").map(trim).filter(Boolean)`.
pub fn split_addresses(typed: &str) -> Vec<String> {
    typed.split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect()
}

/// `Number(typed)` for a port field: empty is 0, and anything that is not a whole number is out of range.
pub fn port_value(typed: &str) -> i64 {
    let t = typed.trim();
    if t.is_empty() { 0 } else { t.parse::<u32>().map_or(-1, i64::from) }
}

#[cfg(test)]
mod card_tests {
    use super::*;

    #[test]
    fn typed_values_read_as_the_card_reads_them() {
        assert_eq!(split_addresses(" a.example.com, ,203.0.113.1 "), ["a.example.com", "203.0.113.1"]);
        assert_eq!((port_value(""), port_value(" 5000 "), port_value("50x"), port_value("-3")), (0, 5000, -1, -1));
    }
}
