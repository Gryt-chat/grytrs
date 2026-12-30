use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;

pub use crate::settings_index_data::INDEX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    pub title: Msg,
    pub description: Msg,
    pub destination: &'static str,
    pub page: Option<&'static str>,
    pub section: Msg,
    pub panel: bool,
    pub advanced: bool,
    pub keywords: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub value: &'static str,
    pub label: Msg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destination {
    pub value: &'static str,
    pub label: Msg,
    pub section: Option<Msg>,
    pub pages: &'static [Page],
    pub pin_bottom: bool,
}

const fn p(value: &'static str, label: Msg) -> Page {
    Page { value, label }
}

pub const DESTINATIONS: [Destination; 12] = [
    Destination { value: "profile", label: msg("Profile"), section: Some(msg("You")), pages: &[p("profile", msg("Profile")), p("card", msg("Edit my card"))], pin_bottom: false },
    Destination { value: "devices", label: msg("Your devices"), section: Some(msg("You")), pages: &[p("devices", msg("Your devices"))], pin_bottom: false },
    Destination { value: "account", label: msg("Account & security"), section: Some(msg("You")), pages: &[p("account", msg("Account")), p("security", msg("Security")), p("privacy", msg("Privacy"))], pin_bottom: false },
    Destination { value: "chat-notifications", label: msg("Chat & notifications"), section: Some(msg("App")), pages: &[p("chat", msg("Chat")), p("notifications", msg("Notifications"))], pin_bottom: false },
    Destination { value: "sound-video", label: msg("Voice & video"), section: Some(msg("App")), pages: &[p("audio", msg("Audio")), p("voice", msg("Voice")), p("camera", msg("Camera")), p("screen", msg("Screen share"))], pin_bottom: false },
    Destination { value: "appearance", label: msg("Appearance"), section: Some(msg("App")), pages: &[p("theme", msg("Theme")), p("display", msg("Display")), p("messages", msg("Messages"))], pin_bottom: false },
    Destination { value: "behaviour", label: msg("General"), section: Some(msg("App")), pages: &[p("desktop", msg("Desktop")), p("hotkeys", msg("Hotkeys")), p("advanced", msg("Advanced"))], pin_bottom: false },
    Destination { value: "developer", label: msg("Developer"), section: Some(msg("App")), pages: &[], pin_bottom: false },
    Destination { value: "extensions", label: msg("Addons"), section: Some(msg("App")), pages: &[], pin_bottom: false },
    Destination { value: "about", label: msg("About"), section: Some(msg("App")), pages: &[p("about", msg("About")), p("updates", msg("Updates"))], pin_bottom: false },
    Destination { value: "servers", label: msg("Your servers"), section: Some(msg("Servers")), pages: &[p("my-servers", msg("My servers")), p("adding-servers", msg("Adding servers")), p("identities", msg("Server identities"))], pin_bottom: false },
    Destination { value: "support", label: msg("Support Gryt"), section: None, pages: &[], pin_bottom: true },
];

pub const DEFAULT_DESTINATION: &str = "profile";
pub const TITLE: Msg = msg("Settings");
pub const SEARCH_PLACEHOLDER: Msg = msg("Search settings");
pub const NOTHING_MATCHES: Msg = msg("Nothing matches. Try the name of the control, or a word from its description.");

pub const SECURITY_TITLE: Msg = msg("Security");
pub const ACCOUNT_TITLE: Msg = msg("Account");
pub const NOT_SIGNED_IN: Msg = msg("Not signed in");
pub const NO_ACCOUNT_CHIP: Msg = msg("No account");
pub const NO_ACCOUNT_TEXT: Msg = msg("Gryt works without an account. What one adds is a way back in: an identity that survives losing this device, and the same you on every server rather than a separate one each time.");
pub const SIGN_IN_KEEPS: Msg = msg("Signing in keeps the servers you have already joined. They move to your account the next time you connect to each one.");
pub const SIGN_IN: Msg = msg("Sign in with Gryt");
pub const SIGN_IN_PHONE: Msg = msg("Sign in with your phone");
pub const SCAN_TEXT: Msg = msg("Point your phone\u{2019}s camera at the code. Gryt opens there, and your account, servers and messages come over to this computer.");
pub const SCAN_NO_CAMERA: Msg = msg("No camera? Type {code} in Link a device.");
pub const SCAN_FAILED: Msg = msg("Couldn\u{2019}t get a code to sign in with your phone.");
pub const SCAN_LABEL: Msg = msg("Code to scan with your phone");
pub const DESKTOP_TITLE: Msg = msg("Desktop");
pub const OPEN_AT_LOGIN: Msg = msg("Open at login");
pub const OPEN_AT_LOGIN_TEXT: Msg = msg("Opens Gryt when you log in to your Mac.");
pub const START_WITH_WINDOWS: Msg = msg("Start with Windows");
pub const START_WITH_WINDOWS_TEXT: Msg = msg("Launches Gryt when you sign in to Windows.");
pub const START_MINIMIZED: Msg = msg("Start minimized on login");
pub const START_MINIMIZED_TEXT: Msg = msg("Only applies when Gryt is launched automatically on sign-in. Manual launches will still show the window.");
pub const CLOSE_TO_TRAY: Msg = msg("Minimize to tray on close");
pub const CLOSE_TO_TRAY_TEXT: Msg = msg("Closing the window hides Gryt in the system tray instead of quitting it.");
pub const HISTORY_TITLE: Msg = msg("Message history on this device");
pub const HISTORY_TEXT: Msg = msg("End-to-end encrypted DMs can only be read on the devices they reached, so their history is kept here.");
pub const HISTORY_OPENING: Msg = msg("Opening…");
pub const HISTORY_KEPT: Msg = msg("Kept on this device, encrypted with a key your computer's keychain holds.");

pub fn destinations() -> impl Iterator<Item = &'static Destination> {
    listed(cfg!(debug_assertions))
}

fn listed(dev: bool) -> impl Iterator<Item = &'static Destination> {
    DESTINATIONS.iter().filter(move |d| dev || d.value != "developer")
}

pub fn resolve(tab: &str) -> (&'static str, Option<&'static str>) {
    resolve_listed(tab, cfg!(debug_assertions))
}

fn resolve_listed(tab: &str, dev: bool) -> (&'static str, Option<&'static str>) {
    let mut parts = tab.split('/');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    let found = listed(dev)
        .find(|d| d.value == first)
        .or_else(|| listed(dev).find(|d| d.pages.iter().any(|p| p.value == first)));
    let Some(d) = found else { return (DEFAULT_DESTINATION, None) };
    if d.pages.is_empty() {
        return (d.value, None);
    }
    let wanted = if d.value == first { second } else { Some(first) };
    let page = wanted.and_then(|w| d.pages.iter().find(|p| p.value == w)).unwrap_or(&d.pages[0]);
    (d.value, Some(page.value))
}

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
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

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

pub(crate) fn fuzzy(term: &str, text: &str) -> bool {
    let n = term.chars().count();
    if n < 4 {
        return false;
    }
    let max = if n >= 8 { 2 } else { 1 };
    words(text).iter().any(|w| within(term, w, max) || (w.chars().count() > n && within(term, &w.chars().take(n).collect::<String>(), max)))
}

fn term_score(term: &str, e: &Entry) -> u32 {
    let keywords = e.keywords.join(" ").to_lowercase();
    let both = |m: Msg| if tr(m) == m.english() { tr(m).to_lowercase() } else { format!("{}\n{}", m.english(), tr(m)).to_lowercase() };
    let title = both(e.title);
    let section = both(e.section);
    if title.contains(term) {
        8
    } else if keywords.contains(term) {
        6
    } else if section.contains(term) {
        4
    } else if both(e.description).contains(term) {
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

pub fn picker_value(active: &str, page: Option<&str>) -> String {
    match page {
        Some(p) => format!("{active}/{p}"),
        None => active.to_string(),
    }
}

pub fn picker_label(active: &str, page: Option<&str>) -> &'static str {
    let Some(d) = DESTINATIONS.iter().find(|d| d.value == active) else { return "" };
    page.and_then(|p| d.pages.iter().find(|x| x.value == p)).map_or(tr(d.label), |p| tr(p.label))
}

pub const DEVICES_TITLE: Msg = msg("Your devices");
pub const LINK_DEVICE: Msg = msg("Link a device");
pub const LINK_DEVICE_TEXT: Msg = msg("Set up a phone, tablet or computer with your key and your servers. The new device shows a code: scan it with your phone, or type it here.");
pub const NEW_DEVICE: Msg = msg("This is the new device");
pub const LINK_THIS: Msg = msg("Link this device");
pub const LINK_THIS_TEXT: Msg = msg("This device doesn't have your message key yet. Show a code here and scan it with your phone, or type it on a device you already use.");
pub const ANOTHER_DEVICE: Msg = msg("Add another device instead");

pub const MESSAGE_KEY_TITLE: Msg = msg("Your message key");
pub const MESSAGE_KEY_TEXT: Msg = msg("Your messages are encrypted with a key that lives on your devices. A new device gets it when you approve it from one you already use, or from your 24 words.");
pub const WORDS_TITLE: Msg = msg("Your 24 words");
pub const WORDS_TEXT: Msg = msg("Your message key, written out as 24 words.");
pub const SHOW_WORDS: Msg = msg("Show my 24 words");
pub const WORDS_WARNING: Msg = msg("Anyone with these words can read your direct messages and become you. Make sure nobody can see your screen.");
pub const SHOW_THEM: Msg = msg("Show them");
pub const WORDS_NOTE: Msg = msg("Save these in a password manager, or as a file. If you lose every device, they\u{2019}re the only way to get your messages back.");
pub const COPY_WORDS: Msg = msg("Copy words");
pub const BRING_TEXT: Msg = msg("Set this device up from your 24 words? Your messages come over when you link it to a device you already use.");
pub const BRING: Msg = msg("Bring my messages from another device");
pub const NEW_KEY: Msg = msg("Start again with a new key");
pub const RESET_PHRASE: &str = "start again";
pub const RESET_LABEL: Msg = msg("Type \u{201c}start again\u{201d} to confirm");
pub const RESET_MISMATCH: Msg = msg("Type \"start again\" to confirm.");
pub const RESET_WARNING: Msg = msg("This makes a new message key. Everything already sealed with the old one stays unreadable \u{2014} on this device and every other. Nobody can undo it, including us. That is the same property that stops us reading your messages in the first place.");
pub const SAVE_WORDS_FIRST: Msg = msg("Save your 24 words first");
pub const SAVE_WORDS: Msg = msg("{save} if you want to keep them.");
pub const START_AGAIN: Msg = msg("Start again");
pub const RESET_DONE: Msg = msg("New message key set. Older conversations stay unreadable. Gryt has to restart before it can send or read encrypted messages again.");
pub const RESET_FAILED: Msg = msg("Could not reset the message key.");
pub const RESTART_NOW: Msg = msg("Restart now");

pub fn reset_guests(count: usize) -> (String, &'static str) {
    if count == 0 {
        return (
            tr("It also replaces your identity on any server you joined without an account.").into(),
            tr("This device has no record of those, which does not mean there are none \u{2014} a device set up from a 24-word phrase never has one. You would arrive at any such server as a stranger, and any roles or ownership there are gone with no way back."),
        );
    }
    (
        trn!(count, "It also replaces your identity on {count} server you joined without an account.", "It also replaces your identity on {count} servers you joined without an account."),
        tr("You would arrive there as a stranger, and any roles or ownership you had are gone with no way back."),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsStep {
    Hidden,
    Confirming,
    Shown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsAction {
    Show,
    Confirm,
    Hide,
}

// The words are read only on Confirm from Confirming, and only where this device holds the key.
pub fn next_words(step: WordsStep, action: WordsAction, key_here: bool) -> WordsStep {
    match (action, step) {
        _ if !key_here => WordsStep::Hidden,
        (WordsAction::Hide, _) => WordsStep::Hidden,
        (WordsAction::Show, WordsStep::Shown) => WordsStep::Shown,
        (WordsAction::Show, _) => WordsStep::Confirming,
        (WordsAction::Confirm, WordsStep::Confirming) => WordsStep::Shown,
        (WordsAction::Confirm, s) => s,
    }
}

pub const IDENTITIES_TITLE: Msg = msg("Server identities");
pub const IDENTITIES_TEXT: Msg = msg("Gryt remembers each server's identity key the first time you join, so it can tell that a server which moved to a new address is still the same one \u{2014} and notice when something else answers in its place.");
pub const KNOWN_SERVERS: Msg = msg("Known servers");
pub const NO_IDENTITIES: Msg = msg("No server identities remembered yet");
pub const BLOCKED: Msg = msg("Blocked");
pub const KEY_MISMATCH_TEXT: Msg = msg("A different server answered at this address than the one you joined before.");
pub const PROOF_WITHDRAWN_TEXT: Msg = msg("This server proved its identity before, and then stopped.");
pub const GOT_INSTEAD: Msg = msg("Got instead");
pub const NO_IDENTITY_OFFERED: Msg = msg("No identity was offered at all, so there is no fingerprint to compare.");
pub const REBUILT_ALERT: Msg = msg("If you rebuilt or replaced this server yourself, check its startup log \u{2014} it prints its identity key on boot. Unblock only if that matches the fingerprint above.");
pub const DOWNGRADED_ALERT: Msg = msg("If you downgraded this server to an older version, that would explain it. Otherwise treat it as suspicious.");
pub const UNBLOCK: Msg = msg("Unblock");
pub const UNBLOCK_TEXT: Msg = msg("Gryt will forget the identity it expected here and trust whatever answers next time, the same as joining a server for the first time. Only do this if you know why the identity changed.");
pub const FORGET_SERVER: Msg = msg("Forget this server");
pub const FORGET_SERVER_TEXT: Msg = msg("Gryt will stop recognising this server's identity. The next time you connect it will be treated as a server you have never joined, and whatever answers will be trusted.");
pub const SERVER_FORGOTTEN: Msg = msg("Server forgotten");
pub const FINGERPRINT_COPIED: Msg = msg("Fingerprint copied");
pub const CLICK_TO_COPY: Msg = msg("Click to copy");

pub fn blocked_on(date: &str) -> String {
    trf!("Blocked {date}", date)
}

pub fn expected(first_seen: Option<&str>) -> String {
    match first_seen {
        Some(d) => trf!("Expected, first seen {date}", date = d),
        None => tr("Expected").into(),
    }
}

pub fn trusted_since(date: &str) -> String {
    trf!("Trusted since {date}", date)
}

pub fn unblock_title(host: &str) -> String {
    trf!("Unblock {host}?", host)
}

pub fn forget_title(host: &str) -> String {
    trf!("Forget {host}?", host)
}

pub fn unblocked(host: &str) -> String {
    format!("{host} unblocked")
}

pub const CHAT_TITLE: Msg = msg("Chat");
pub const BLUR_PROFANITY: Msg = msg("Blur profanity");
pub const BLUR_PROFANITY_TEXT: Msg = msg("Blurs profane words when the server has profanity filtering set to flag. Click a blurred word to reveal it.");
pub const AUTO_EMBEDS: Msg = msg("Load link embeds automatically");
pub const AUTO_EMBEDS_TEXT: Msg = msg("Players from YouTube, Spotify, Twitch and the like, and pictures and videos linked from other sites, load from those sites, which can see that you opened them. Off, they wait for you to press Load. On an up-to-date server, pictures on link previews come through the server and show either way.");
pub const DM_THEMES: Msg = msg("Show conversation themes");
pub const DM_THEMES_TEXT: Msg = msg("Turn it off to see every conversation in your own colours.");
pub const TRUSTED_SITES: Msg = msg("Sites that load without asking:");
pub const FORGET: Msg = msg("Forget");

pub const PRIVACY_TITLE: Msg = msg("Privacy");
pub const WHO_MESSAGES: Msg = msg("Who can send me messages");
pub const WHO_MESSAGES_TEXT: Msg = msg("Friends are people you've added on that server. Until you add your first one there, anybody you've written to one-to-one counts. Nobody also stops friend requests. This counts for every server, and you can right-click a server to give it its own answer. A server finds out the next time you connect to it. Your app checks every message too, so a server that ignores this still can't get them to you.");
pub const WHO_CALLS: Msg = msg("Who can call me");
pub const WHO_CALLS_TEXT: Msg = msg("Somebody who can't message you can't call you either. Your app checks every ring too, and one it wouldn't let through never rings.");
pub const MESSAGE_CHOICES: [(Msg, &str); 3] = [(msg("Anyone on the server"), "everyone"), (msg("Friends"), "friends"), (msg("Nobody"), "nobody")];
pub const CALL_CHOICES: [(Msg, &str); 3] = [(msg("Anyone who can message me"), "everyone"), (msg("Friends"), "friends"), (msg("Nobody"), "nobody")];

pub const MY_SERVERS_TITLE: Msg = msg("My servers");
pub const NO_BUNDLED_SERVER: Msg = msg("This build does not have a server bundled with it, so there is nothing to run here. Joining somebody else\u{2019}s works as normal.");

pub const ABOUT_TITLE: Msg = msg("About");
pub const COPYRIGHT: Msg = msg("\u{a9} 2022\u{2013}2026 Sivert Gullberg Hansen");
pub const LICENSED_UNDER: Msg = msg("Licensed under {license}");
pub const LICENSE: &str = "PolyForm Noncommercial 1.0.0";
pub const LICENSE_URL: &str = "https://github.com/Gryt-chat/grytrs/blob/main/LICENSE";
pub const TERMS_OF_USE: Msg = msg("Terms of use");
pub const TERMS_OF_USE_URL: &str = "https://gryt.chat/terms";
pub const PRIVACY_POLICY: Msg = msg("Privacy policy");
pub const PRIVACY_POLICY_URL: &str = "https://gryt.chat/privacy";
pub const GITHUB: &str = "GitHub";
pub const GIVE_FEEDBACK: Msg = msg("Give feedback");
pub const REPORT_BUG: Msg = msg("Report a bug");
pub const GET_A_TOUR: Msg = msg("Get a tour");

pub const SUPPORT_TITLE: Msg = msg("Support Gryt");
pub const SUPPORT_TEXT: Msg = msg("Gryt is free for personal use, and its code is public. Stars, sponsors and donations help keep it going.");
pub const GITHUB_URL: &str = "https://github.com/Gryt-chat/gryt";
pub const SPONSORS_URL: &str = "https://github.com/sponsors/Gryt-chat";
pub const SPONSOR_PAGE_URL: &str = "https://gryt.chat/sponsor";
pub const SPONSORS_PAGE_URL: &str = "https://gryt.chat/sponsors";
pub const KOFI_URL: &str = "https://ko-fi.com/sivert";
pub const STAR: Msg = msg("Star on GitHub");
pub const STAR_TEXT: Msg = msg("A star helps others discover Gryt and shows that people find it useful.");
pub const SPONSOR: Msg = msg("Sponsor on GitHub");
pub const SPONSOR_TEXT: Msg = msg("Monthly or one-off, through GitHub Sponsors. What it pays for and who has sponsored is on gryt.chat.");
pub const SPONSOR_BUTTON: Msg = msg("Sponsor Gryt");
pub const PAYS_FOR: Msg = msg("What it pays for");
pub const SHOW_SPONSORS: Msg = msg("Show sponsors");
pub const KOFI: Msg = msg("Donate on Ko-fi");
pub const KOFI_TEXT: Msg = msg("Donations go directly toward hosting, development, and keeping Gryt free for everyone.");

pub fn enable_label(title: &str) -> String {
    trf!("Enable {title}", title)
}

pub fn fingerprint(key_id: &str) -> String {
    key_id.chars().collect::<Vec<_>>().chunks(8).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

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
    fn the_developer_page_is_only_listed_in_dev_builds() {
        assert_eq!(resolve_listed("developer", false), ("profile", None));
        assert!(listed(false).all(|d| d.value != "developer"));
        assert!(listed(true).any(|d| d.value == "developer"));
    }

    #[test]
    fn the_words_need_a_confirm_step_and_the_key() {
        use WordsAction::*;
        use WordsStep::*;
        assert_eq!(next_words(Hidden, Show, true), Confirming);
        assert_eq!(next_words(Hidden, Confirm, true), Hidden);
        assert_eq!(next_words(Confirming, Confirm, true), Shown);
        assert_eq!(next_words(Confirming, Confirm, false), Hidden);
        assert_eq!(next_words(Shown, Hide, true), Hidden);
    }

    #[test]
    fn the_reset_warning_counts_guest_servers() {
        assert!(reset_guests(0).0.contains("any server"));
        assert!(reset_guests(1).0.contains("on 1 server you"));
        assert!(reset_guests(3).0.contains("on 3 servers you"));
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
        for e in INDEX.iter().filter(|e| !e.panel) {
            assert_eq!(anchor_id(e.title.english()), e.id);
        }
    }
}
