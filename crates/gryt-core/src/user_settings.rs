//! The user settings dialog's shell: `settings.tsx`'s destinations and how a
//! saved tab resolves, `settingsSearch.ts`'s index and `settingsMatch.ts`.
//! The index is generated into `settings_index_data.rs`.

pub use crate::settings_index_data::INDEX;

/// `SettingsIndexEntry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub destination: &'static str,
    pub page: Option<&'static str>,
    pub section: &'static str,
    pub panel: bool,
    pub advanced: bool,
    pub keywords: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destination {
    pub value: &'static str,
    pub label: &'static str,
    /// The rail's heading above it. The pinned one has none.
    pub section: Option<&'static str>,
    /// A category shows one of these at a time; without them it's one page.
    pub pages: &'static [Page],
    pub pin_bottom: bool,
}

const fn p(value: &'static str, label: &'static str) -> Page {
    Page { value, label }
}

/// As the desktop dev build has them, which this port is: Desktop, My
/// servers and Developer are all there.
pub const DESTINATIONS: [Destination; 12] = [
    Destination { value: "profile", label: "Profile", section: Some("You"), pages: &[p("profile", "Profile"), p("card", "Edit my card")], pin_bottom: false },
    Destination { value: "devices", label: "Your devices", section: Some("You"), pages: &[p("devices", "Your devices")], pin_bottom: false },
    Destination { value: "account", label: "Account & security", section: Some("You"), pages: &[p("account", "Account"), p("security", "Security"), p("privacy", "Privacy")], pin_bottom: false },
    Destination { value: "chat-notifications", label: "Chat & notifications", section: Some("App"), pages: &[p("chat", "Chat"), p("notifications", "Notifications")], pin_bottom: false },
    Destination { value: "sound-video", label: "Voice & video", section: Some("App"), pages: &[p("audio", "Audio"), p("voice", "Voice"), p("camera", "Camera"), p("screen", "Screen share")], pin_bottom: false },
    Destination { value: "appearance", label: "Appearance", section: Some("App"), pages: &[p("theme", "Theme"), p("display", "Display"), p("messages", "Messages")], pin_bottom: false },
    Destination { value: "behaviour", label: "General", section: Some("App"), pages: &[p("desktop", "Desktop"), p("hotkeys", "Hotkeys"), p("advanced", "Advanced")], pin_bottom: false },
    Destination { value: "developer", label: "Developer", section: Some("App"), pages: &[], pin_bottom: false },
    Destination { value: "extensions", label: "Addons", section: Some("App"), pages: &[], pin_bottom: false },
    Destination { value: "about", label: "About", section: Some("App"), pages: &[p("about", "About"), p("updates", "Updates")], pin_bottom: false },
    Destination { value: "servers", label: "Your servers", section: Some("Servers"), pages: &[p("my-servers", "My servers"), p("adding-servers", "Adding servers"), p("identities", "Server identities")], pin_bottom: false },
    Destination { value: "support", label: "Support Gryt", section: None, pages: &[], pin_bottom: true },
];

pub const DEFAULT_DESTINATION: &str = "profile";
pub const TITLE: &str = "Settings";
pub const SEARCH_PLACEHOLDER: &str = "Search settings";
pub const NOTHING_MATCHES: &str = "Nothing matches. Try the name of the control, or a word from its description.";

/// Where a saved tab points, as a destination and a page in it. A bare
/// destination resolves, and so does a bare page name like "audio".
pub const SECURITY_TITLE: &str = "Security";
/// `AccountSettings` while signed out, which is all the port can be: it has no Keycloak sign-in.
pub const ACCOUNT_TITLE: &str = "Account";
pub const NOT_SIGNED_IN: &str = "Not signed in";
pub const NO_ACCOUNT_CHIP: &str = "No account";
pub const NO_ACCOUNT_TEXT: &str = "Gryt works without an account. What one adds is a way back in: an identity that survives losing this device, and the same you on every server rather than a separate one each time.";
pub const SIGN_IN_KEEPS: &str = "Signing in keeps the servers you have already joined. They move to your account the next time you connect to each one.";
pub const SIGN_IN: &str = "Sign in with Gryt";
pub const SIGN_IN_PHONE: &str = "Sign in with your phone";
pub const SIGN_IN_MISSING: &str = "Signing in to a Gryt account isn't in this app yet. Sign in with your phone works.";
/// `DesktopSettings`. Start with Windows only shows in a packaged Gryt, and Hardware
/// acceleration has nothing to turn off under GPUI, so the page is the tray switch.
pub const DESKTOP_TITLE: &str = "Desktop";
pub const CLOSE_TO_TRAY: &str = "Minimize to tray on close";
pub const CLOSE_TO_TRAY_TEXT: &str = "Closing the window hides Gryt in the system tray instead of quitting it.";
pub const KEY_WARNINGS: (&str, &str) = (
    "Message key warnings",
    "Warns when a server holds a message key this device didn't publish, which happens when you sign in on another device. Turn it off if your direct messages don't need to be private from the server.",
);
pub const KEY_WARNINGS_SWITCH: &str = "Warn me about message keys";
/// `WARNINGS_OFF_KEY`: per device, like the key the warning is about.
pub const KEY_WARNINGS_OFF_KEY: &str = "gryt_dm_key_warnings_off";

pub fn resolve(tab: &str) -> (&'static str, Option<&'static str>) {
    let mut parts = tab.split('/');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    let found = DESTINATIONS
        .iter()
        .find(|d| d.value == first)
        .or_else(|| DESTINATIONS.iter().find(|d| d.pages.iter().any(|p| p.value == first)));
    let Some(d) = found else { return (DEFAULT_DESTINATION, None) };
    if d.pages.is_empty() {
        return (d.value, None);
    }
    let wanted = if d.value == first { second } else { Some(first) };
    let page = wanted.and_then(|w| d.pages.iter().find(|p| p.value == w)).unwrap_or(&d.pages[0]);
    (d.value, Some(page.value))
}

/// `settingAnchorId`: lowercased, runs of anything else to one dash, the part
/// before any colon.
pub fn anchor_id(title: &str) -> String {
    let base = title.split(':').next().unwrap_or("").trim().to_lowercase();
    let mut out = String::new();
    let mut dash = false;
    for c in base.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Levenshtein distance, giving up once a row passes `max`.
fn within(a: &str, b: &str, max: usize) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > max {
        return false;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let v = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            row.push(v);
        }
        if row.iter().copied().min().unwrap_or(0) > max {
            return false;
        }
        prev = row;
    }
    prev[b.len()] <= max
}

/// A typo in a word, or in the start of one still being typed.
fn fuzzy(term: &str, text: &str) -> bool {
    let n = term.chars().count();
    if n < 4 {
        return false;
    }
    let max = if n >= 8 { 2 } else { 1 };
    words(text).iter().any(|w| within(term, w, max) || (w.chars().count() > n && within(term, &w.chars().take(n).collect::<String>(), max)))
}

fn term_score(term: &str, e: &Entry) -> u32 {
    let keywords = e.keywords.join(" ").to_lowercase();
    let title = e.title.to_lowercase();
    let section = e.section.to_lowercase();
    if title.contains(term) {
        8
    } else if keywords.contains(term) {
        6
    } else if section.contains(term) {
        4
    } else if e.description.to_lowercase().contains(term) {
        2
    } else if fuzzy(term, &title) {
        5
    } else if fuzzy(term, &keywords) {
        3
    } else if fuzzy(term, &section) {
        1
    } else {
        0
    }
}

/// `matchSettings`: every word has to hit, best first, ties in index order.
pub fn search(query: &str) -> Vec<&'static Entry> {
    let terms = words(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(&'static Entry, u32)> = INDEX
        .iter()
        .filter_map(|e| {
            let mut score = 0;
            for t in &terms {
                let s = term_score(t, e);
                if s == 0 {
                    return None;
                }
                score += s;
            }
            Some((e, score))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1));
    scored.into_iter().map(|(e, _)| e).collect()
}

/// The picker's value: `destination/page` for a category, the destination
/// alone for a single page.
pub fn picker_value(active: &str, page: Option<&str>) -> String {
    match page {
        Some(p) => format!("{active}/{p}"),
        None => active.to_string(),
    }
}

/// The picker's label for a value: the page's own name, or the destination's.
pub fn picker_label(active: &str, page: Option<&str>) -> &'static str {
    let Some(d) = DESTINATIONS.iter().find(|d| d.value == active) else { return "" };
    page.and_then(|p| d.pages.iter().find(|x| x.value == p)).map(|p| p.label).unwrap_or(d.label)
}

/* ── Pages ────────────────────────────────────────────────────────── */

pub const DEVICES_TITLE: &str = "Your devices";
pub const ADD_DEVICE: &str = "Add a device";
pub const ADD_DEVICE_TEXT: &str = "Set up a phone, tablet or computer with your key and your servers. The new device shows a code; scan it with this device, or type it here.";
pub const LINK_DEVICE: &str = "Link a device";

pub const IDENTITIES_TITLE: &str = "Server identities";
pub const IDENTITIES_TEXT: &str = "Gryt remembers each server's identity key the first time you join, so it can tell that a server which moved to a new address is still the same one \u{2014} and notice when something else answers in its place.";
pub const KNOWN_SERVERS: &str = "Known servers";
pub const NO_IDENTITIES: &str = "No server identities remembered yet";
pub const BLOCKED: &str = "Blocked";
pub const KEY_MISMATCH_TEXT: &str = "A different server answered at this address than the one you joined before.";
pub const PROOF_WITHDRAWN_TEXT: &str = "This server proved its identity before, and then stopped.";
pub const GOT_INSTEAD: &str = "Got instead";
pub const NO_IDENTITY_OFFERED: &str = "No identity was offered at all, so there is no fingerprint to compare.";
pub const REBUILT_ALERT: &str = "If you rebuilt or replaced this server yourself, check its startup log \u{2014} it prints its identity key on boot. Unblock only if that matches the fingerprint above.";
pub const DOWNGRADED_ALERT: &str = "If you downgraded this server to an older version, that would explain it. Otherwise treat it as suspicious.";
pub const UNBLOCK: &str = "Unblock";
pub const UNBLOCK_TEXT: &str = "Gryt will forget the identity it expected here and trust whatever answers next time, the same as joining a server for the first time. Only do this if you know why the identity changed.";
pub const FORGET_SERVER: &str = "Forget this server";
pub const FORGET_SERVER_TEXT: &str = "Gryt will stop recognising this server's identity. The next time you connect it will be treated as a server you have never joined, and whatever answers will be trusted.";
pub const SERVER_FORGOTTEN: &str = "Server forgotten";
pub const FINGERPRINT_COPIED: &str = "Fingerprint copied";
pub const CLICK_TO_COPY: &str = "Click to copy";

/// `Blocked {date}` on a blocked row's chip.
pub fn blocked_on(date: &str) -> String {
    format!("Blocked {date}")
}

/// "Expected", and when it was first seen if the pin is still there.
pub fn expected(first_seen: Option<&str>) -> String {
    match first_seen {
        Some(d) => format!("Expected, first seen {d}"),
        None => "Expected".into(),
    }
}

pub fn trusted_since(date: &str) -> String {
    format!("Trusted since {date}")
}

pub fn unblock_title(host: &str) -> String {
    format!("Unblock {host}?")
}

pub fn forget_title(host: &str) -> String {
    format!("Forget {host}?")
}

pub fn unblocked(host: &str) -> String {
    format!("{host} unblocked")
}

pub const CHAT_TITLE: &str = "Chat";
pub const BLUR_PROFANITY: &str = "Blur profanity";
pub const BLUR_PROFANITY_TEXT: &str = "Blurs profane words when the server has profanity filtering set to flag. Click a blurred word to reveal it.";
pub const AUTO_EMBEDS: &str = "Load link embeds automatically";
pub const AUTO_EMBEDS_TEXT: &str = "Players from YouTube, Spotify, Twitch and the like, and pictures and videos linked from other sites, load from those sites, which can see that you opened them. Off, they wait for you to press Load. On an up-to-date server, pictures on link previews come through the server and show either way.";
pub const TRUSTED_SITES: &str = "Sites you chose to always load from:";
pub const FORGET: &str = "Forget";

pub const PRIVACY_TITLE: &str = "Privacy";
pub const WHO_MESSAGES: &str = "Who can send me messages";
pub const WHO_MESSAGES_TEXT: &str = "Friends are people you've added on that server. Until you add your first one there, anybody you've written to one-to-one counts. Nobody also stops friend requests. This counts for every server, and you can right-click a server to give it its own answer. A server finds out the next time you connect to it. Your app checks every message too, so a server that ignores this still can't get them to you.";
pub const WHO_CALLS: &str = "Who can call me";
pub const WHO_CALLS_TEXT: &str = "Somebody who can't message you can't call you either. Your app checks every ring too, and one it wouldn't let through never rings.";
pub const MESSAGE_CHOICES: [(&str, &str); 3] = [("Anyone on the server", "everyone"), ("Friends", "friends"), ("Nobody", "nobody")];
pub const CALL_CHOICES: [(&str, &str); 3] = [("Anyone who can message me", "everyone"), ("Friends", "friends"), ("Nobody", "nobody")];

pub const MY_SERVERS_TITLE: &str = "My servers";
/// `MyServersSettings` on a build with no server bundled, which this is.
pub const NO_BUNDLED_SERVER: &str = "This build does not have a server bundled with it, so there is nothing to run here. Joining somebody else\u{2019}s works as normal.";

pub const ABOUT_TITLE: &str = "About";
pub const COPYRIGHT: &str = "\u{a9} 2022\u{2013}2026 Sivert Gullberg Hansen";
pub const LICENSED_UNDER: &str = "Licensed under ";
pub const LICENSE: &str = "PolyForm Noncommercial 1.0.0";
pub const LICENSE_URL: &str = "https://github.com/Gryt-chat/grytrs/blob/main/LICENSE";
pub const TERMS_OF_USE: &str = "Terms of use";
pub const TERMS_OF_USE_URL: &str = "https://gryt.chat/terms";
pub const PRIVACY_POLICY: &str = "Privacy policy";
pub const PRIVACY_POLICY_URL: &str = "https://gryt.chat/privacy";
pub const GITHUB: &str = "GitHub";
pub const GIVE_FEEDBACK: &str = "Give feedback";
pub const REPORT_BUG: &str = "Report a bug";
pub const SHOW_ME_AROUND: &str = "Show me around";

pub const SUPPORT_TITLE: &str = "Support Gryt";
pub const SUPPORT_TEXT: &str = "Gryt is free for personal use, and its code is public. Stars, sponsors and donations help keep it going.";
pub const GITHUB_URL: &str = "https://github.com/Gryt-chat/gryt";
pub const SPONSORS_URL: &str = "https://github.com/sponsors/Gryt-chat";
pub const SPONSORS_PAGE_URL: &str = "https://gryt.chat/sponsors";
pub const KOFI_URL: &str = "https://ko-fi.com/sivert";
pub const STAR: &str = "Star on GitHub";
pub const STAR_TEXT: &str = "A star helps others discover Gryt and shows that people find it useful.";
pub const SPONSOR: &str = "Sponsor on GitHub";
pub const SPONSOR_TEXT: &str = "Monthly or one-off, through GitHub Sponsors. What it pays for and who has sponsored is on gryt.chat.";
pub const SPONSOR_BUTTON: &str = "Sponsor Gryt";
pub const PAYS_FOR: &str = "What it pays for";
pub const KOFI: &str = "Donate on Ko-fi";
pub const KOFI_TEXT: &str = "Donations go directly toward hosting, development, and keeping Gryt free for everyone.";

/// `ToggleSetting`'s label beside the switch.
pub fn enable_label(title: &str) -> String {
    format!("Enable {title}")
}

/// `Fingerprint`: a key id in groups of eight, the way SSH shows them.
pub fn fingerprint(key_id: &str) -> String {
    key_id.chars().collect::<Vec<_>>().chunks(8).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// Where a search hit lands: its destination, and its page when it has one.
pub fn hit_tab(e: &Entry) -> String {
    match e.page {
        Some(page) => format!("{}/{page}", e.destination),
        None => e.destination.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_resolve_like_settings_tsx() {
        assert_eq!(resolve(""), ("profile", None));
        assert_eq!(resolve("sound-video"), ("sound-video", Some("audio")));
        assert_eq!(resolve("audio"), ("sound-video", Some("audio")));
        assert_eq!(resolve("security"), ("account", Some("security")));
        assert_eq!(resolve("account/privacy"), ("account", Some("privacy")));
        assert_eq!(resolve("account/nope"), ("account", Some("account")));
        assert_eq!(resolve("support"), ("support", None));
        assert_eq!(resolve("developer"), ("developer", None));
    }

    #[test]
    fn fingerprints_group_by_eight() {
        assert_eq!(fingerprint("abcdefghijk"), "abcdefgh ijk");
        assert_eq!(fingerprint(""), "");
    }

    #[test]
    fn the_picker_names_the_page() {
        assert_eq!(picker_value("account", Some("security")), "account/security");
        assert_eq!(picker_label("account", Some("security")), "Security");
        assert_eq!(picker_label("support", None), "Support Gryt");
    }

    #[test]
    fn anchors_match_the_index() {
        assert_eq!(anchor_id("Push to talk key: F1"), "push-to-talk-key");
        // A whole panel has an id of its own; a control's is its anchor.
        for e in INDEX.iter().filter(|e| !e.panel) {
            assert_eq!(anchor_id(e.title), e.id, "{}", e.title);
        }
    }
}
