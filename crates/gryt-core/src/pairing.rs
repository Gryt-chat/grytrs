//! What the device-linking screens say: `newDeviceWords`, `approverWords`,
//! `deviceCap`, `linkedDevices`' line and grouping, `useSecondsLeft`, and the
//! copy of `HandoverRequestDialog`, `SignInApproval` and `ApproveThisDevice`.
//! Dates come in already formatted, so this stays off the clock.

/* ── Both sides ─────────────────────────────────────────────────────── */

/// `useSecondsLeft`: whole seconds until `deadline`, zero once it's passed.
pub fn seconds_left(deadline: Option<i64>, now: i64) -> i64 {
    deadline.map_or(0, |d| ((d - now) as f64 / 1000.0).floor().max(0.0) as i64)
}

/// `HistoryProgress` from `@gryt/core`, as far as the words read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryProgress {
    pub messages: u64,
    pub total: Option<u64>,
    pub complete: bool,
    pub oldest: Option<i64>,
    pub truncated: bool,
    pub missing: u64,
    pub refused: u64,
}

/* ── The new device ─────────────────────────────────────────────────── */

pub fn new_device_end_text(reason: &str) -> &'static str {
    match reason {
        "cancelled_by_other" => "Your other device said no, so nothing was shared. If that was a mistake, try again.",
        "mismatch" => "The pictures didn't match, so nothing was shared. That's the safe answer if anything looked off. Try again for four new ones.",
        "timed_out" => "Your other device didn't answer in time. It might be off, out of battery or offline. Try again when it's on.",
        "expired" => "The code ran out before it was used, so an old one can't be approved by accident. Try again for a new one.",
        "tampered" => "A message from the other device didn't check out, so nothing was linked.",
        "wrong_account" => "You got signed in as a different account from the one on your other device. Nothing was kept.",
        "sign_in_failed" => "Signing in didn't finish, so nothing was kept on this device.",
        "newer_version" => "Your other device is on a newer version of Gryt. Update this one first.",
        "rate_limited" => "Too many tries. Wait a while and try again.",
        "relay_error" => "Couldn't reach the linking service. Check your connection.",
        "history_failed" => "You're linked, but this device couldn't save your message history. Link again from the other device to get it.",
        "access_denied" => "The sign-in was turned down, so nothing was kept. Try again.",
        "expired_token" => "The sign-in ran out before the other device approved it, so nothing was kept. Try again.",
        _ => "Linking stopped before it finished.",
    }
}

/// `historyLines`. `date` is `toLocaleDateString` with a short month, so
/// "Nov 9, 2026" in en-US.
pub fn history_lines(progress: Option<&HistoryProgress>, date: impl Fn(i64) -> String) -> Vec<String> {
    let Some(p) = progress else { return Vec::new() };
    let mut lines = Vec::new();
    if !p.complete {
        lines.push(match p.total {
            None => format!("Getting your message history: {} so far", p.messages),
            Some(total) => format!("Getting your message history: {} of {total}", p.messages.min(total)),
        });
    } else if let (Some(oldest), true) = (p.oldest, p.messages > 0) {
        lines.push(if p.truncated {
            format!("The oldest messages didn't fit, so your history starts on {}.", date(oldest))
        } else {
            format!("Your message history goes back to {}.", date(oldest))
        });
    }
    let lost = p.missing + p.refused;
    if lost > 0 {
        lines.push(format!("{lost} {} of messages couldn't be downloaded.", if lost == 1 { "batch" } else { "batches" }));
    }
    lines
}

/* ── The approving device ───────────────────────────────────────────── */

pub fn approver_end_text(reason: &str) -> String {
    let known = match reason {
        "cancelled" => "Nothing was linked.",
        "cancelled_by_other" => "It was cancelled on the new device.",
        "mismatch" => "You said the emoji didn't match, so nothing was sent. Someone may have been in the middle of the connection.",
        "timed_out" => "It wasn't approved in time, so nothing was sent.",
        "expired" => "That code ran out. The new device shows a fresh one.",
        "already_claimed" => "Somebody else already entered this code. If that wasn't you, cancel on the new device.",
        "unknown_code" => "No device is showing that code. Check it, or wait for the new device to show a fresh one.",
        "wrong_relay" => "That code is for a different linking service from the one this device uses.",
        "not_pairing" => "That isn't a Gryt linking code.",
        "newer_version" => "The new device is on a newer version of Gryt. Update this one first.",
        "tampered" => "A message from the new device didn't check out, so nothing was sent.",
        "rate_limited" => "Too many tries. Wait a while and try again.",
        "relay_error" => "Couldn't reach the linking service. Check your connection.",
        "code_used" => "That sign-in was already answered. Start again from the new device.",
        "code_expired" => "The new device's sign-in ran out before you approved it. Start again from the new device.",
        "required_actions" => "Your account has something to finish first, like verifying your email. Do that in your account settings, then try again.",
        "stale_token" => "This device's sign-in is too old to approve with. Sign in again, then try again.",
        "access_denied" => "The sign-in service turned the new device down. Start again from the new device.",
        "expired_token" => "The new device's sign-in ran out before you approved it. Start again from the new device.",
        "approve:network" => "Couldn't reach the sign-in server to approve the new device.",
        "approve:user_locked" => "Your account is locked for now after too many sign-in attempts.",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    if let Some(why) = reason.strip_prefix("approve:") {
        return format!("The sign-in service turned this down ({why}). Start again from the new device.");
    }
    "Linking stopped before it finished.".into()
}

pub fn sending_history_text(progress: Option<&HistoryProgress>) -> String {
    match progress {
        None => "Sending your message history\u{2026}".into(),
        Some(p) => match p.total {
            None => format!("Sending your message history: {} so far", p.messages),
            Some(total) => format!("Sending your message history: {} of {total}", p.messages.min(total)),
        },
    }
}

/// `None` when no history went, so the done screen says nothing about it.
pub fn sent_history_text(progress: Option<&HistoryProgress>) -> Option<String> {
    let p = progress.filter(|p| p.messages > 0)?;
    Some(format!("{} {} of history came across.", p.messages, if p.messages == 1 { "message" } else { "messages" }))
}

/// The server's `too_many_devices` limit for one person's MLS devices.
pub const MAX_DEVICES_PER_SERVER: u32 = 5;

pub fn servers_at_device_cap<T>(servers: &[T], count: impl Fn(&T) -> Option<u32>) -> Vec<&T> {
    servers.iter().filter(|s| count(s).is_some_and(|n| n >= MAX_DEVICES_PER_SERVER)).collect()
}

pub fn device_cap_line(server_name: &str) -> String {
    format!("{server_name} already has {MAX_DEVICES_PER_SERVER} of your devices, so the new one won't get your DMs there. Remove one first.")
}

/* ── "New device linked" ────────────────────────────────────────────── */

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LinkedDeviceNotice {
    pub host: String,
    pub device_id: String,
    pub name: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedDeviceGroup {
    pub key: String,
    pub name: Option<String>,
    pub at: i64,
    pub notices: Vec<LinkedDeviceNotice>,
}

/// One install shows up on every server within moments.
pub const SAME_DEVICE_MS: i64 = 2 * 60 * 1000;

pub fn group_linked_device_notices(all: &[LinkedDeviceNotice]) -> Vec<LinkedDeviceGroup> {
    let mut sorted = all.to_vec();
    sorted.sort_by_key(|n| n.at);
    let mut groups: Vec<LinkedDeviceGroup> = Vec::new();
    for n in sorted {
        let found = groups.iter_mut().find(|g| {
            g.name == n.name && (n.at - g.at).abs() <= SAME_DEVICE_MS && !g.notices.iter().any(|y| y.host == n.host)
        });
        match found {
            Some(g) => g.notices.push(n),
            None => groups.push(LinkedDeviceGroup { key: n.device_id.clone(), name: n.name.clone(), at: n.at, notices: vec![n] }),
        }
    }
    groups
}

/// `linkedDeviceLine`. `when` is `toLocaleString` with a short month and the
/// time, "Nov 9, 3:05 PM" in en-US, or `None` for the toast.
pub fn linked_device_line(name: Option<&str>, when: Option<&str>) -> String {
    let name = name.map(|n| format!(": {n}")).unwrap_or_default();
    match when {
        None => format!("New device linked{name}. Not you? Remove it."),
        Some(when) => format!("New device linked{name}, {when}. Not you? Remove it."),
    }
}

/// The toast's text: the line, and how many servers it's on past one.
pub fn linked_device_toast_text(name: Option<&str>, servers: usize) -> String {
    let mut text = linked_device_line(name, None);
    if servers > 1 {
        text.push_str(&format!(" It's on {servers} of your servers."));
    }
    text
}

pub const LINKED_TOAST_MS: i64 = 30_000;
pub const LINKED_CLOSE: &str = "Close";
pub const LINKED_YOUR_DEVICES: &str = "Your devices";

/* ── HandoverRequestDialog ──────────────────────────────────────────── */

pub fn handover_title(device: &str) -> String {
    format!("Is this your {device}?")
}

pub fn handover_body(host: &str) -> String {
    format!("It wants {host} to use the same key as your other servers. Only approve it if it\u{2019}s a device you\u{2019}re holding right now.")
}

pub const HANDOVER_ASK: &str = "Does it show this code?";
pub const HANDOVER_YES: &str = "Yes, approve";
pub const HANDOVER_NO: &str = "No, that\u{2019}s not mine";

pub fn handover_done(device: &str) -> String {
    format!("{device} now uses the same key as your other servers.")
}

pub const HANDOVER_FAILED: &str = "That didn't go through. Ask again from the other device.";

/* ── Words, shared by the two dialogs that take them ────────────────── */

pub const WORDS_LABEL: &str = "Your 24 words";
pub const WORDS_PLACEHOLDER: &str = "word word word \u{2026}";
pub const WORDS_USE: &str = "Use these words";
pub const CANCEL: &str = "Cancel";
pub const SHOW_CODE: &str = "Show the code";
pub const RESTORED: &str = "Your key is on this device now. Reloading\u{2026}";
pub const WORDS_FAILED: &str = "Those words didn't work.";
pub const TRY_AGAIN: &str = "That didn't go through. Try again in a moment.";

/* ── showKeptKey ────────────────────────────────────────────────────── */

pub const KEPT_TITLE: &str = "This device now holds your account key";
pub const KEPT_BODY: &str = "Gryt now uses one encryption key for all your devices. The next time you use one of your other devices, approve it from this one.";
pub const KEPT_APPROVE: &str = "Approve a device";

/* ── SignInApproval ─────────────────────────────────────────────────── */

pub const SIGN_IN_TITLE: &str = "Approve this device";
pub const SIGN_IN_INTRO: &str = "Gryt now uses one encryption key for all your devices. Your other devices may already show a prompt. If not:";
pub const SIGN_IN_STEPS: [&str; 3] = [
    "Open Gryt on one of your other devices.",
    "Go to Settings \u{203a} Your devices \u{203a} Link a device.",
    "Type the code below, and check the pictures match.",
];
pub const SIGN_IN_NOTE: &str = "Nothing on this device is deleted. Servers and calls work while you wait. Only your DMs wait for this.";
pub const SIGN_IN_WORDS: &str = "No other device? Use your 24 words";
pub const SIGN_IN_LATER: &str = "Later";
pub const SIGN_IN_WAITING: &str = "Waiting for your other device\u{2026}";
pub const SIGN_IN_NEW_CODE: &str = "Get a new code";
pub const SIGN_IN_QR: &str = "Approving from your phone? Show a QR code";
pub const SIGN_IN_LOST: &str = "I\u{2019}ve lost every device";

pub fn sign_in_reset_note(date: &str) -> String {
    format!("This device gets in on {date}, unless one of your devices stops it.")
}

pub const WARNING_TITLE: &str = "Someone is trying to sign in as you";

pub fn warning_body(date: &str) -> String {
    format!(
        "A device without your key said it lost every other device. It gets into your account on {date} unless you stop it. If that wasn\u{2019}t you, stop it and change your password."
    )
}

pub const WARNING_STOP: &str = "It wasn\u{2019}t me, stop it";
pub const WARNING_ME: &str = "It was me";
pub const WARNING_STOPPED: &str = "Stopped. Change your password if that wasn't you.";

/* ── ApproveThisDevice ──────────────────────────────────────────────── */

pub const THIS_TITLE: &str = "Approve this device";
pub const THIS_BODY: &str = "You\u{2019}re signed in. To open your private messages here too, approve it once from a device you already use. Servers and channels work right away; only DMs wait for this.";
pub const THIS_NO_PHONE: &str = "My phone isn\u{2019}t here";
pub const THIS_LOST: &str = "Lost everything?";
pub const THIS_LATER: &str = "Not now";
pub const THIS_FRESH: &str = "Only if you\u{2019}ve lost every device and your 24 words. This device\u{2019}s key takes over in 30 days. Your devices can stop it until then, so a thief with your password can\u{2019}t do this quietly. Old messages won\u{2019}t come over, and people you message will be asked to check it\u{2019}s you.";
pub const THIS_RESET: &str = "Reset my key";
pub const THIS_DENIED: &str = "Your other device said no, so nothing changed. If that was a mistake, approve from another device below.";

/// `ownHandover[host]`: this device asking another of yours for the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnHandover {
    pub holder: Option<String>,
    pub seen_at: Option<i64>,
    pub code: String,
    pub at: Option<i64>,
    pub denied: bool,
}

/// The panel's first line. `seen` is the formatted `seenAt`.
pub fn waiting_for(holder: Option<&str>, seen: Option<&str>) -> String {
    let who = holder.filter(|h| !h.is_empty()).unwrap_or("your other device");
    match seen {
        Some(date) => format!("Waiting for {who}, last used {date}"),
        None => format!("Waiting for {who}"),
    }
}

/// Around the code, which is drawn in mono between the two halves.
pub const WAITING_CHECK: (&str, &str) =
    ("Open Gryt there and check it shows ", ", then approve. This server then uses the same key as your other servers.");

pub fn takes_over(date: &str) -> String {
    format!("If nobody answers, this device takes over by itself on {date}.")
}

pub fn reset_requested(date: &str) -> String {
    format!("Your key resets on {date}, unless one of your devices stops it.")
}

pub const RESET_PARTIAL: &str = "Some servers didn't take the request. Try again in a moment.";

#[cfg(test)]
mod tests {
    use super::*;

    fn d(ms: i64) -> String {
        format!("day{ms}")
    }

    #[test]
    fn seconds_left_floors_and_stops_at_zero() {
        assert_eq!(seconds_left(None, 0), 0);
        assert_eq!(seconds_left(Some(10_999), 1_000), 9);
        assert_eq!(seconds_left(Some(1_000), 5_000), 0);
    }

    #[test]
    fn history_lines_follow_progress() {
        assert!(history_lines(None, d).is_empty());
        let mut p = HistoryProgress { messages: 12, ..Default::default() };
        assert_eq!(history_lines(Some(&p), d), ["Getting your message history: 12 so far"]);
        p.total = Some(10);
        assert_eq!(history_lines(Some(&p), d), ["Getting your message history: 10 of 10"]);
        p.complete = true;
        p.oldest = Some(5);
        assert_eq!(history_lines(Some(&p), d), ["Your message history goes back to day5."]);
        p.truncated = true;
        p.missing = 1;
        assert_eq!(
            history_lines(Some(&p), d),
            ["The oldest messages didn't fit, so your history starts on day5.", "1 batch of messages couldn't be downloaded."]
        );
        p.refused = 2;
        assert_eq!(history_lines(Some(&p), d)[1], "3 batches of messages couldn't be downloaded.");
    }

    #[test]
    fn approver_text_falls_back() {
        assert_eq!(approver_end_text("cancelled"), "Nothing was linked.");
        assert_eq!(
            approver_end_text("approve:weird"),
            "The sign-in service turned this down (weird). Start again from the new device."
        );
        assert_eq!(approver_end_text("nope"), "Linking stopped before it finished.");
        assert_eq!(new_device_end_text("cancelled"), "Linking stopped before it finished.");
    }

    #[test]
    fn history_sent_says_nothing_for_none() {
        assert_eq!(sent_history_text(None), None);
        let p = HistoryProgress { messages: 1, ..Default::default() };
        assert_eq!(sent_history_text(Some(&p)).as_deref(), Some("1 message of history came across."));
        assert_eq!(sending_history_text(None), "Sending your message history\u{2026}");
    }

    #[test]
    fn device_cap_counts_known_only() {
        let servers = [Some(5), None, Some(4), Some(6)];
        assert_eq!(servers_at_device_cap(&servers, |s| *s).len(), 2);
    }

    fn notice(host: &str, id: &str, name: Option<&str>, at: i64) -> LinkedDeviceNotice {
        LinkedDeviceNotice { host: host.into(), device_id: id.into(), name: name.map(Into::into), at }
    }

    #[test]
    fn notices_group_by_name_time_and_host() {
        let all = [
            notice("b", "2", Some("Pixel"), 60_000),
            notice("a", "1", Some("Pixel"), 0),
            notice("a", "3", Some("Pixel"), 90_000),
            notice("c", "4", Some("Pixel"), 500_000),
        ];
        let groups = group_linked_device_notices(&all);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].key, "1");
        assert_eq!(groups[0].notices.len(), 2);
    }

    #[test]
    fn linked_line_and_toast() {
        assert_eq!(linked_device_line(None, None), "New device linked. Not you? Remove it.");
        assert_eq!(
            linked_device_line(Some("Pixel"), Some("Nov 9, 3:05 PM")),
            "New device linked: Pixel, Nov 9, 3:05 PM. Not you? Remove it."
        );
        assert_eq!(
            linked_device_toast_text(Some("Pixel"), 3),
            "New device linked: Pixel. Not you? Remove it. It's on 3 of your servers."
        );
    }

    #[test]
    fn waiting_for_falls_back_on_a_blank_holder() {
        assert_eq!(waiting_for(Some(""), None), "Waiting for your other device");
        assert_eq!(waiting_for(Some("Pixel"), Some("11/2/2026")), "Waiting for Pixel, last used 11/2/2026");
    }
}

/// `parsePairingCode`: typed text back to the 8-character Crockford code, or
/// `None`. Case, spaces, dashes, O, I and L are forgiven.
pub fn parse_pairing_code(text: &str) -> Option<String> {
    const ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let clean: String = text
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    (clean.chars().count() == 8 && clean.chars().all(|c| ALPHABET.contains(c))).then_some(clean)
}

#[cfg(test)]
mod code_tests {
    #[test]
    fn codes_forgive_what_parse_pairing_code_does() {
        use super::parse_pairing_code as p;
        assert_eq!(p("7kqm-x4td").as_deref(), Some("7KQMX4TD"));
        assert_eq!(p("OIL0 1234").as_deref(), Some("01101234"));
        assert_eq!(p("7KQM-X4T"), None);
        assert_eq!(p("7KQM-X4TU"), None);
    }
}

/* ── LinkDeviceDialog ───────────────────────────────────────────────── */

pub const LINK_TITLE: &str = "Link this device";
pub const LINK_SHOWING_TITLE: &str = "Approve this computer from your phone";
pub const LINK_COMPARING_TITLE: &str = "Check the pictures match";
pub const LINK_WARN: &str = "You\u{2019}ve already used Gryt on this device. Linking swaps its identity for the one on your other device. Servers you joined here as a guest will see you as someone new.";
pub const LINK_ANYWAY: &str = "Link anyway";
pub const LINK_GETTING: &str = "Getting a code\u{2026}";
pub const LINK_SHOWING: &str = "Point your phone\u{2019}s camera at this. Gryt opens there and asks \u{201c}Is this your computer?\u{201d}. Check the pictures match, tap Approve, and you\u{2019}re done.";
pub const LINK_OR_TYPE: &str = "Or on your other device, open Link a device and type";
pub const LINK_RENEWED: &str = "The last one wasn\u{2019}t approved in time, so this is a new code.";
pub const LINK_WAITING: &str = "Waiting for your other device\u{2026}";
pub const LINK_COMPARE: &str = "Approve on your other device if it shows the same four.";
pub const LINK_MISMATCH: &str = "They don\u{2019}t match";
pub const RESTART: &str = "Restart Gryt";
pub const DONE: &str = "Done";
pub const TRY_AGAIN_BUTTON: &str = "Try again";
pub const CLOSE: &str = "Close";

/// `gryt://link?p=…`, what the QR code carries.
pub fn link_url(qr: &str) -> String {
    let mut out = String::from("gryt://link?p=");
    for b in qr.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn seconds_left_text(seconds: i64) -> String {
    if seconds > 0 { format!("{seconds} seconds left to approve.") } else { "Time's up.".into() }
}

pub fn signing_in_as(username: &str) -> String {
    format!("Signing in as {username}\u{2026}")
}

pub fn joining(servers: usize) -> String {
    let what = if servers == 1 { "server".to_string() } else { format!("{servers} servers") };
    format!("Joining your {what}\u{2026}")
}

pub fn linked_to(from: &str, still_adding: bool) -> String {
    let mut s = format!("This device is linked to {from}.");
    if still_adding {
        s.push_str(" Your other device is adding it to your conversations. You can use Gryt while that finishes.");
    }
    s
}

/* ── ApproveDeviceDialog ────────────────────────────────────────────── */

pub const APPROVE_TITLE: &str = "Link a new device";
pub const APPROVE_CONFIRM_TITLE: &str = "Link this device?";
pub const CODE_INTRO: &str = "On the new device, choose Link with another device. Type the code it shows under the QR code.";
pub const CODE_LABEL: &str = "Code";
pub const CODE_PLACEHOLDER: &str = "XXXX-XXXX";
pub const CODE_WRONG: &str = "That's 8 letters and numbers, like 7KQM-X4TD.";
pub const CONTINUE: &str = "Continue";
pub const FINDING: &str = "Finding the new device\u{2026}";
pub const WAITING_NEW: &str = "Waiting for the new device\u{2026}";
pub const DENY: &str = "Deny";
pub const BROWSER: &str = "Your sign-in server can\u{2019}t approve this from inside Gryt, so it opened in your browser. Choose Yes there, then come back here.";

/// The device line: name in bold, then app and platform.
pub fn device_parts(name: &str, app: Option<&str>, platform: Option<&str>) -> (String, String) {
    let name = if name.is_empty() { "A device".to_string() } else { name.to_string() };
    let mut rest = String::new();
    if let Some(app) = app.filter(|a| !a.is_empty()) {
        rest.push_str(&format!(", {app}"));
    }
    if let Some(platform) = platform.filter(|p| !p.is_empty()) {
        rest.push_str(&format!(" on {platform}"));
    }
    (name, rest)
}

pub fn near(location: Option<&str>, yours: Option<&str>) -> String {
    let mut s = match location.filter(|l| !l.is_empty()) {
        Some(l) => format!("Near {l}."),
        None => "Its location is unknown.".into(),
    };
    if let Some(y) = yours.filter(|y| !y.is_empty()) {
        s.push_str(&format!(" You're near {y}."));
    }
    s
}

pub fn approve_warning(signed_in: bool) -> String {
    format!(
        "This device gets your messages, your keys and {}. Only approve a device that\u{2019}s in front of you, and only if it shows the same emoji. Gryt never asks you to type or scan a code from somebody else\u{2019}s device or a website.",
        if signed_in { "your account" } else { "your servers" }
    )
}

pub fn approve_button(seconds: i64) -> String {
    if seconds > 0 { format!("Approve ({seconds})") } else { "Time's up".into() }
}

pub fn signing_in_device(name: &str) -> String {
    format!("Signing in {name}\u{2026}")
}

pub fn waiting_sign_in(name: &str) -> String {
    format!("Waiting for {name} to sign in\u{2026}")
}

pub fn waiting_ready(name: &str) -> String {
    format!("Waiting for {name} to join your servers\u{2026}")
}

pub fn adding(name: &str, done: u32, total: u32) -> String {
    format!("Adding {name} to your conversations: {done} of {total}.")
}

pub fn approver_done(name: &str, sent: Option<&str>, failed: usize) -> String {
    let mut s = format!("{name} is linked.");
    if let Some(sent) = sent {
        s.push_str(&format!(" {sent}"));
    }
    if failed > 0 {
        let (these, those) = if failed == 1 { ("one conversation".to_string(), "that one") } else { (format!("{failed} conversations"), "those") };
        s.push_str(&format!(" It couldn't be added to {these} yet. It joins {those} the next time someone sends a message there."));
    }
    s
}

pub fn nothing_sent(failure: &str) -> String {
    format!("Nothing was sent. {failure}")
}

#[cfg(test)]
mod dialog_tests {
    use super::*;

    #[test]
    fn link_url_encodes_like_encode_uri_component() {
        assert_eq!(link_url("a b/c+d=_~"), "gryt://link?p=a%20b%2Fc%2Bd%3D_~");
    }

    #[test]
    fn approver_done_counts_failures() {
        assert_eq!(approver_done("Pixel", None, 0), "Pixel is linked.");
        assert!(approver_done("Pixel", Some("3 messages of history came across."), 2)
            .ends_with("It couldn't be added to 2 conversations yet. It joins those the next time someone sends a message there."));
    }

    #[test]
    fn device_parts_and_near() {
        assert_eq!(device_parts("", Some("Gryt"), Some("Android")), ("A device".into(), ", Gryt on Android".into()));
        assert_eq!(near(None, Some("Oslo")), "Its location is unknown. You're near Oslo.");
        assert_eq!(joining(1), "Joining your server\u{2026}");
        assert_eq!(joining(3), "Joining your 3 servers\u{2026}");
    }
}
