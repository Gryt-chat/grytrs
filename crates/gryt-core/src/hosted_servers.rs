use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::invites::normalize_host;

const MY_SERVERS: &str = "my-servers";

pub fn hosted_server_at(host: &str, server_urls: &[Option<&str>]) -> Option<usize> {
    if host.is_empty() {
        return None;
    }
    server_urls.iter().position(|url| url.is_some_and(|u| !u.is_empty() && normalize_host(u) == host))
}

pub fn manage_server_tab(id: &str) -> String {
    format!("{MY_SERVERS}/{id}")
}

pub fn server_to_manage(tab: &str) -> Option<&str> {
    let mut parts = tab.split('/');
    let destination = parts.next()?;
    let id = parts.next().filter(|id| !id.is_empty())?;
    (destination == MY_SERVERS).then_some(id)
}

pub const CHOOSE_TITLE: Msg = msg("Add a server");
pub const CHOOSE_DESCRIPTION: Msg = msg("Start one of your own, or join somebody else's.");
pub const CREATE_TITLE: Msg = msg("Create a server");
pub const CREATE_DESCRIPTION: Msg = msg("Run it yourself, or let us run it for you.");
pub const HOST_TITLE: Msg = msg("Create your server");
pub const HOST_DESCRIPTION: Msg = msg("It runs on this machine, and your friends connect to you.");
pub const DOOR_JOIN: (Msg, Msg) = (msg("Join"), msg("You have an invite"));
pub const DOOR_CREATE: (Msg, Msg) = (msg("Create"), msg("Start your own"));
pub const COMMUNITY_CHIP: Msg = msg("Come say hi in our community server \u{1f44b}");
pub const ON_THIS_COMPUTER: (Msg, Msg) = (msg("On this computer"), msg("Free. Online while this computer is on."));
pub const GRYT_CLOUD: (Msg, Msg) = (msg("Gryt Cloud"), msg("Coming soon. Always online."));
pub const CLOUD_URL: &str = "https://gryt.chat/cloud";
pub const MANAGE_IN_SETTINGS: Msg = msg("Manage in settings");

pub fn already_running(n: usize) -> String {
    trn!(n, "Already running one.", "Already running {count}.")
}

pub const DEFAULT_NAME: Msg = msg("My Server");
pub const NAME_MAX: usize = 64;
pub const PORT_LABEL: Msg = msg("Port");
pub const PORT_AVAILABLE: Msg = msg("Available");
pub const PORT_TAKEN: Msg = msg("Something else is using this port");
pub const PORT_INVALID: Msg = msg("Must be a number between 1 and 65535");
pub const PORT_CHECKING: Msg = msg("Checking\u{2026}");
pub const PORT_DEBOUNCE_MS: u64 = 400;
pub const LAN_CHECKBOX: Msg = msg("Let others on my network find it");
pub const CREATE_FAILED: Msg = msg("Could not create the server. The startup log has the details.");
pub const DOWNLOAD_FAILED: Msg = msg("Couldn't download the server. Try again.");
pub const HOST_SILENT: Msg = msg("The server program didn't start. Try again.");
pub const KEEPS_RUNNING: Msg = msg("Your server keeps running when you quit Gryt. Stop it in My servers.");
pub const NAME_FIRST: Msg = msg("Give the server a name first.");
pub const PORT_FIRST: Msg = msg("Pick a free port first.");

pub fn needs_room(mb: u64) -> String {
    trf!("The server needs {mb} MB of free space.", mb)
}

pub fn downloads(mb: u64) -> String {
    trf!("Downloads {mb} MB", mb)
}

pub fn downloading(percent: u64) -> String {
    trf!("Downloading\u{2026} {percent}%", percent)
}

pub const PROGRAM_TITLE: Msg = msg("Server program");
pub const UPDATE: Msg = msg("Update");
pub const UPDATE_NOW: Msg = msg("Update now");
pub const UPDATING: Msg = msg("Updating\u{2026}");
pub const SIGN_IN: Msg = msg("Start at sign-in");
pub const REMOVE_PROGRAM: Msg = msg("Remove server program");

pub fn version_line(version: Option<&str>) -> String {
    version.map_or_else(|| tr("Not on this computer").into(), |v| trf!("Version {version}", version = v))
}

pub fn update_line(version: &str) -> String {
    trf!("{version} is out.", version)
}

pub fn waits_line(in_calls: u64) -> String {
    match in_calls {
        0 => tr("The update finishes in a moment.").into(),
        n => trn!(n, "The update waits for the call to end. One person drops for a moment if you update now.", "The update waits for the call to end. {count} people drop for a moment if you update now."),
    }
}

pub fn removed(data: &str) -> String {
    trf!("Server program removed. Your servers are still in {folder}", folder = data)
}

pub fn not_removed(dir: &str) -> String {
    trf!("Couldn't remove everything in {folder}", folder = dir)
}

pub const DISMISS: Msg = msg("Dismiss");
pub const CREATE: Msg = msg("Create");
pub const CREATING: Msg = msg("Creating\u{2026}");
pub const WINDOWS_NETWORK: Msg = msg("If Windows asks whether Gryt can use the network, allow it. Otherwise nobody else can join.");

pub fn port_field(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_digit).take(5).collect()
}

pub const MY_SERVERS_INTRO: Msg = msg("Servers Gryt runs on this machine. They are yours: each one holds its own messages and members, and is only reachable while it is running and this machine is on.");
pub const NONE_YET: Msg = msg("You are not running one yet.");
pub const HOST_A_SERVER: Msg = msg("Host a server");
pub const HOST_ANOTHER: Msg = msg("Host another server");
pub const RUNNING: Msg = msg("Running");
pub const STARTING: Msg = msg("Starting\u{2026}");
pub const STOPPED: Msg = msg("Stopped");
pub const ON_YOUR_NETWORK: Msg = msg("On your network");
pub const START: Msg = msg("Start");
pub const STOP: Msg = msg("Stop");
pub const OPEN: Msg = msg("Open");
pub const AUTO_START: Msg = msg("Start automatically with app");
pub const SERVER_LOGS: Msg = msg("Server logs");

pub const LOG_SOURCES: [(&str, Msg); 4] = [("all", msg("All")), ("server", msg("Server")), ("sfu", msg("SFU")), ("worker", msg("Worker"))];
pub const LOG_LEVELS: [(&str, Msg); 4] = [("debug", msg("Debug")), ("info", msg("Info")), ("warn", msg("Warnings")), ("error", msg("Errors"))];
pub const CLEAR: Msg = msg("Clear");
pub const LOGS_EMPTY: Msg = msg("Nothing yet. Start the server and its output shows up here.");
pub const LOGS_FILTERED: Msg = msg("Nothing at this level from this source.");
pub fn source_label(source: &str) -> &'static str {
    match source {
        "sfu" => "SFU",
        "worker" => tr("Media worker"),
        _ => tr("Server"),
    }
}

pub const DELETE: Msg = msg("Delete");
pub const DELETE_CONFIRM: Msg = msg("Delete for good");
pub fn delete_title(name: &str) -> String {
    trf!("Delete {name}?", name)
}
pub const DELETE_DESCRIPTION: Msg = msg("This deletes the server and everything on it \u{2014} its messages, its members, its uploads and its identity key. There is no other copy.");
pub const DELETE_REJOIN: Msg = msg("Anybody who joined cannot rejoin a replacement, even with the same name and port.");
pub const ADDRESSES_TITLE: Msg = msg("Advertised addresses");
pub const ADVERTISES: Msg = msg("Voice currently advertises {addresses}. Gryt adds usable addresses from this machine automatically.");
pub const ADVERTISES_NONE: Msg = msg("Voice currently advertises no external address. Gryt adds usable addresses from this machine automatically.");
pub const ADDRESSES_NOTE: Msg = msg("If people can chat but nobody can hear anyone, this is the first thing to check: voice connects directly to these addresses, so an address that is wrong, or a UDP port that is not forwarded, breaks audio and nothing else. It can only be tested from outside your network.");
pub const ADDRESSES_LABEL: Msg = msg("Public IPs or hostnames");
pub const ADDRESSES_PLACEHOLDER: &str = "203.0.113.10, voice.example.com";
pub const SAVE: Msg = msg("Save");
pub const ADDRESSES_STOP_FIRST: Msg = msg("Stop the server before changing these addresses.");
pub const ADDRESSES_FAILED: Msg = msg("Use IPv4 addresses or fully qualified hostnames without ports. Not 0.0.0.0 or 127.0.0.1 \u{2014} those mean \"this machine\" to whoever reads them, so a client sent one looks for the server on its own computer.");
pub const PORTS_TITLE: Msg = msg("Open these ports");
pub const PORTS_NOTE: Msg = msg("Open these on this machine, and forward them on your router as well if anyone is joining from outside your network. The UDP one is the one people miss: it is a different protocol from the other two, and everything except voice works without it.");
pub const PORT_FIELDS: [Msg; 3] = [msg("TCP, the server"), msg("TCP, voice signalling"), msg("UDP, voice and video")];
pub const PORTS_STOP_FIRST: Msg = msg("Stop the server before changing its ports.");
pub const PORTS_SAVED: Msg = msg("Saved. Remember to forward the new port, if you had forwarded the old one.");
pub const PORTS_SHARED: Msg = msg("Voice signalling is shared by every server this app hosts, so changing those two changes them for all of them.");
pub const PORTS_GONE: Msg = msg("That server no longer exists");

pub fn split_addresses(typed: &str) -> Vec<String> {
    typed.split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect()
}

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
