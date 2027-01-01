use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;

pub fn seconds_left(deadline: Option<i64>, now: i64) -> i64 {
    deadline.map_or(0, |d| ((d - now) as f64 / 1000.0).floor().max(0.0) as i64)
}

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

pub fn new_device_end_text(reason: &str) -> &'static str {
    match reason {
        "cancelled_by_other" => tr("Your other device said no, so nothing was shared. If that was a mistake, try again."),
        "mismatch" => tr("The pictures didn't match, so nothing was shared. That's the safe answer if anything looked off. Try again for four new ones."),
        "timed_out" => tr("Your other device didn't answer in time. It might be off, out of battery or offline. Try again when it's on."),
        "expired" => tr("The code ran out before it was used, so an old one can't be approved by accident. Try again for a new one."),
        "tampered" => tr("A message from the other device didn't check out, so nothing was linked."),
        "wrong_account" => tr("You got signed in as a different account from the one on your other device. Nothing was kept."),
        "sign_in_failed" => tr("Signing in didn't finish, so nothing was kept on this device."),
        "newer_version" => tr("Your other device is on a newer version of Gryt. Update this one first."),
        "rate_limited" => tr("Too many tries. Wait a while and try again."),
        "relay_error" => tr("Couldn't reach the linking service. Check your connection."),
        "history_failed" => tr("You're linked, but this device couldn't save your message history. Link again from the other device to get it."),
        "access_denied" => tr("The sign-in was turned down, so nothing was kept. Try again."),
        "expired_token" => tr("The sign-in ran out before the other device approved it, so nothing was kept. Try again."),
        _ => tr("Linking stopped before it finished."),
    }
}

pub fn history_lines(progress: Option<&HistoryProgress>, date: impl Fn(i64) -> String) -> Vec<String> {
    let Some(p) = progress else { return Vec::new() };
    let mut lines = Vec::new();
    if !p.complete {
        lines.push(match p.total {
            None => trf!("Getting your message history: {done} so far", done = p.messages),
            Some(total) => trf!("Getting your message history: {done} of {total}", done = p.messages.min(total), total),
        });
    } else if let (Some(oldest), true) = (p.oldest, p.messages > 0) {
        lines.push(if p.truncated {
            trf!("The oldest messages didn't fit, so your history starts on {date}.", date = date(oldest))
        } else {
            trf!("Your message history goes back to {date}.", date = date(oldest))
        });
    }
    let lost = p.missing + p.refused;
    if lost > 0 {
        lines.push(trn!(lost, "{count} batch of messages couldn't be downloaded.", "{count} batches of messages couldn't be downloaded."));
    }
    lines
}

pub fn approver_end_text(reason: &str) -> String {
    let known = match reason {
        "cancelled" => tr("Nothing was linked."),
        "cancelled_by_other" => tr("It was cancelled on the new device."),
        "mismatch" => tr("You said the emoji didn't match, so nothing was sent. Someone may have been in the middle of the connection."),
        "timed_out" => tr("It wasn't approved in time, so nothing was sent."),
        "expired" => tr("That code ran out. The new device shows a fresh one."),
        "already_claimed" => tr("Somebody else already entered this code. If that wasn't you, cancel on the new device."),
        "unknown_code" => tr("No device is showing that code. Check it, or wait for the new device to show a fresh one."),
        "wrong_relay" => tr("That code is for a different linking service from the one this device uses."),
        "not_pairing" => tr("That isn't a Gryt linking code."),
        "newer_version" => tr("The new device is on a newer version of Gryt. Update this one first."),
        "tampered" => tr("A message from the new device didn't check out, so nothing was sent."),
        "rate_limited" => tr("Too many tries. Wait a while and try again."),
        "relay_error" => tr("Couldn't reach the linking service. Check your connection."),
        "code_used" => tr("That sign-in was already answered. Start again from the new device."),
        "code_expired" => tr("The new device's sign-in ran out before you approved it. Start again from the new device."),
        "required_actions" => tr("Your account has something to finish first, like verifying your email. Do that in your account settings, then try again."),
        "stale_token" => tr("This device's sign-in is too old to approve with. Sign in again, then try again."),
        "access_denied" => tr("The sign-in service turned the new device down. Start again from the new device."),
        "expired_token" => tr("The new device's sign-in ran out before you approved it. Start again from the new device."),
        "approve:network" => tr("Couldn't reach the sign-in server to approve the new device."),
        "approve:user_locked" => tr("Your account is locked for now after too many sign-in attempts."),
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    if let Some(why) = reason.strip_prefix("approve:") {
        return trf!("The sign-in service turned this down ({why}). Start again from the new device.", why);
    }
    tr("Linking stopped before it finished.").into()
}

pub fn sending_history_text(progress: Option<&HistoryProgress>) -> String {
    match progress {
        None => tr("Sending your message history\u{2026}").into(),
        Some(p) => match p.total {
            None => trf!("Sending your message history: {done} so far", done = p.messages),
            Some(total) => trf!("Sending your message history: {done} of {total}", done = p.messages.min(total), total),
        },
    }
}

pub fn sent_history_text(progress: Option<&HistoryProgress>) -> Option<String> {
    let p = progress.filter(|p| p.messages > 0)?;
    Some(trn!(p.messages, "{count} message of history came across.", "{count} messages of history came across."))
}

pub const MAX_DEVICES_PER_SERVER: u32 = 5;

pub fn servers_at_device_cap<T>(servers: &[T], count: impl Fn(&T) -> Option<u32>) -> Vec<&T> {
    servers.iter().filter(|s| count(s).is_some_and(|n| n >= MAX_DEVICES_PER_SERVER)).collect()
}

pub fn device_cap_line(server_name: &str) -> String {
    trf!("{server} already has {count} of your devices, so the new one won't get your DMs there. Remove one first.", server = server_name, count = MAX_DEVICES_PER_SERVER)
}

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

pub fn linked_device_line(name: Option<&str>, when: Option<&str>) -> String {
    match (name, when) {
        (None, None) => tr("New device linked. Not you? Remove it.").into(),
        (Some(device), None) => trf!("New device linked: {device}. Not you? Remove it.", device),
        (None, Some(when)) => trf!("New device linked, {when}. Not you? Remove it.", when),
        (Some(device), Some(when)) => trf!("New device linked: {device}, {when}. Not you? Remove it.", device, when),
    }
}

pub fn linked_device_toast_text(name: Option<&str>, servers: usize) -> String {
    let mut text = linked_device_line(name, None);
    if servers > 1 {
        text.push(' ');
        text.push_str(&trn!(servers, "It's on {count} of your servers.", "It's on {count} of your servers."));
    }
    text
}

pub const LINKED_TOAST_MS: i64 = 30_000;
pub const LINKED_CLOSE: Msg = msg("Close");
pub const LINKED_YOUR_DEVICES: Msg = msg("Your devices");

pub const WORDS_LABEL: Msg = msg("Your 24 words");
pub const WORDS_PLACEHOLDER: &str = "word word word \u{2026}";
pub const WORDS_USE: Msg = msg("Use these words");
pub const CANCEL: Msg = msg("Cancel");
pub const BACK: Msg = msg("Back");
pub const SHOW_CODE: Msg = msg("Show the code");
pub const RESTORED: Msg = msg("Your key is on this device now. Reloading\u{2026}");
pub const WORDS_FAILED: Msg = msg("Those words didn't work.");
pub const TRY_AGAIN: Msg = msg("That didn't go through. Try again in a moment.");

pub const KEPT_TITLE: Msg = msg("This device now holds your account key");
pub const KEPT_BODY: Msg = msg("Gryt now uses one encryption key for all your devices. The next time you use one of your other devices, approve it from this one.");
pub const KEPT_APPROVE: Msg = msg("Approve a device");

pub const CODE_TITLE: Msg = msg("Where is Gryt open?");
pub const ON_COMPUTER: Msg = msg("Computer");
pub const ON_PHONE: Msg = msg("Phone");
pub const CODE_PATH: [Msg; 3] = [msg("Settings"), msg("Your devices"), msg("Link a device")];
pub const SCAN: Msg = msg("Scan with the camera");
pub const CODE_WAITING: Msg = msg("Waiting");
pub const OTHER_WAYS: Msg = msg("Other ways");
pub const SIGN_IN_NEW_CODE: Msg = msg("Get a new code");
pub const SIGN_IN_LOST: Msg = msg("I\u{2019}ve lost every device");

pub fn sign_in_reset_note(date: &str) -> String {
    trf!("This device gets in on {date}, unless one of your devices stops it.", date)
}

pub const WARNING_TITLE: Msg = msg("Someone is trying to sign in as you");

pub fn warning_body(date: &str) -> String {
    trf!(
        "A device without your key said it lost every other device. It gets into your account on {date} unless you stop it. If that wasn\u{2019}t you, stop it and change your password.", date
    )
}

pub const WARNING_STOP: Msg = msg("It wasn\u{2019}t me, stop it");
pub const WARNING_ME: Msg = msg("It was me");
pub const WARNING_STOPPED: Msg = msg("Stopped. Change your password if that wasn't you.");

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

}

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

pub const LINK_TITLE: Msg = msg("Link this device");
pub const LINK_COMPARING_TITLE: Msg = msg("Check the pictures match");
pub const LINK_WARN: Msg = msg("You\u{2019}ve already used Gryt on this device. Linking swaps its identity for the one on your other device. Servers you joined here as a guest will see you as someone new.");
pub const LINK_ANYWAY: Msg = msg("Link anyway");
pub const LINK_OTHER_IDENTITY: Msg = msg("The device you\u{2019}re linking from has a different identity. This Mac shares its current one with your phone through iCloud Keychain. If you link anyway, this Mac and your phone will be different identities from then on.");
pub const LINK_GETTING: Msg = msg("Getting a code\u{2026}");
pub const LINK_COPY_CODE: Msg = msg("Copy code");
pub const LINK_CODE_COPIED: Msg = msg("Copied");
pub const LINK_RENEWED: Msg = msg("The last one wasn\u{2019}t approved in time, so this is a new code.");
pub const LINK_WAITING: Msg = msg("Waiting for your other device\u{2026}");
pub const LINK_COMPARE: Msg = msg("If your other device shows the same four, choose They match here and Approve there.");
pub const LINK_MATCH: Msg = msg("They match");
pub const LINK_MISMATCH: Msg = msg("They don\u{2019}t match");
pub const RESTART: Msg = msg("Restart Gryt");
pub const DONE: Msg = msg("Done");
pub const TRY_AGAIN_BUTTON: Msg = msg("Try again");
pub const CLOSE: Msg = msg("Close");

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

pub fn qr_from_link(text: &str) -> String {
    let t = text.trim();
    let Some(rest) = t.get(..14).filter(|h| h.eq_ignore_ascii_case("gryt://link?p=")).and_then(|_| t.get(14..)) else { return t.to_string() };
    let enc = rest.split(['&', '#']).next().unwrap_or_default().as_bytes();
    let mut out = Vec::with_capacity(enc.len());
    let mut i = 0;
    while i < enc.len() {
        if enc[i] == b'%' {
            match enc.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(b) => out.push(b),
                None => return t.to_string(),
            }
            i += 3;
        } else {
            out.push(enc[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| t.to_string())
}

pub fn seconds_left_text(seconds: i64) -> String {
    if seconds > 0 { trn!(seconds, "{count} second left to approve.", "{count} seconds left to approve.") } else { tr("Time's up.").into() }
}

pub fn signing_in_as(username: &str) -> String {
    trf!("Signing in as {name}\u{2026}", name = username)
}

pub fn joining(servers: usize) -> String {
    trn!(servers, "Joining your server\u{2026}", "Joining your {count} servers\u{2026}")
}

pub fn linked_to(from: &str, still_adding: bool) -> String {
    let mut s = trf!("This device is linked to {device}.", device = from);
    if still_adding {
        s.push_str(&format!(" {}", tr("Your other device is adding it to your conversations. You can use Gryt while that finishes.")));
    }
    s
}

pub const APPROVE_TITLE: Msg = msg("Link a new device");
pub const APPROVE_CONFIRM_TITLE: Msg = msg("Link this device?");
pub const CODE_INTRO: Msg = msg("On the new device, choose Link with another device. Type the code it shows under the QR code.");
pub const CODE_LABEL: Msg = msg("Code");
pub const CODE_PLACEHOLDER: &str = "XXXX-XXXX";
pub const CODE_WRONG: Msg = msg("That's 8 letters and numbers, like 7KQM-X4TD.");
pub const CONTINUE: Msg = msg("Continue");
pub const FINDING: Msg = msg("Finding the new device\u{2026}");
pub const WAITING_NEW: Msg = msg("Waiting for the new device\u{2026}");
pub const DENY: Msg = msg("Deny");
pub const BROWSER: Msg = msg("Your sign-in server can\u{2019}t approve this from inside Gryt, so it opened in your browser. Choose Yes there, then come back here.");

pub fn device_parts(name: &str, app: Option<&str>, platform: Option<&str>) -> (String, Vec<std::ops::Range<usize>>) {
    let device = if name.is_empty() { tr("A device") } else { name };
    match (app.filter(|a| !a.is_empty()), platform.filter(|p| !p.is_empty())) {
        (Some(app), Some(platform)) => crate::spans!("{device}, {app} on {platform}", device, app, platform),
        (Some(app), None) => crate::spans!("{device}, {app}", device, app),
        (None, Some(platform)) => crate::spans!("{device} on {platform}", device, platform),
        (None, None) => (device.to_string(), vec![0..device.len()]),
    }
}

pub fn near(location: Option<&str>, yours: Option<&str>) -> String {
    let mut s = match location.filter(|l| !l.is_empty()) {
        Some(l) => trf!("Near {place}.", place = l),
        None => tr("Its location is unknown.").into(),
    };
    if let Some(y) = yours.filter(|y| !y.is_empty()) {
        s.push(' ');
        s.push_str(&trf!("You're near {place}.", place = y));
    }
    s
}

pub fn approve_warning(signed_in: bool) -> String {
    if signed_in {
        tr("This device gets your messages, your keys and your account. Only approve a device that\u{2019}s in front of you, and only if it shows the same emoji. Gryt never asks you to type or scan a code from somebody else\u{2019}s device or a website.")
    } else {
        tr("This device gets your messages, your keys and your servers. Only approve a device that\u{2019}s in front of you, and only if it shows the same emoji. Gryt never asks you to type or scan a code from somebody else\u{2019}s device or a website.")
    }
    .into()
}

pub fn approve_button(seconds: i64) -> String {
    if seconds > 0 { trf!("Approve ({seconds})", seconds) } else { tr("Time's up").into() }
}

pub fn signing_in_device(name: &str) -> String {
    trf!("Signing in {name}\u{2026}", name)
}

pub fn waiting_sign_in(name: &str) -> String {
    trf!("Waiting for {name} to sign in\u{2026}", name)
}

pub fn waiting_ready(name: &str) -> String {
    trf!("Waiting for {name} to join your servers\u{2026}", name)
}

pub fn adding(name: &str, done: u32, total: u32) -> String {
    trf!("Adding {name} to your conversations: {done} of {total}.", name, done, total)
}

pub fn approver_done(name: &str, sent: Option<&str>, failed: usize) -> String {
    let mut s = trf!("{name} is linked.", name);
    if let Some(sent) = sent {
        s.push_str(&format!(" {sent}"));
    }
    if failed > 0 {
        s.push(' ');
        s.push_str(&trn!(
            failed,
            "It couldn't be added to one conversation yet. It joins that one the next time someone sends a message there.",
            "It couldn't be added to {count} conversations yet. It joins those the next time someone sends a message there."
        ));
    }
    s
}

pub fn nothing_sent(failure: &str) -> String {
    trf!("Nothing was sent. {why}", why = failure)
}

#[cfg(test)]
mod dialog_tests {
    use super::*;

    #[test]
    fn link_url_encodes_like_encode_uri_component() {
        assert_eq!(link_url("a b/c+d=_~"), "gryt://link?p=a%20b%2Fc%2Bd%3D_~");
    }

    #[test]
    fn qr_from_link_undoes_link_url_and_passes_the_rest() {
        assert_eq!(qr_from_link(&link_url("*GRYT*1*ab cd")), "*GRYT*1*ab cd");
        assert_eq!(qr_from_link(" GRYT://LINK?p=a%2Fb&x=1 "), "a/b");
        assert_eq!(qr_from_link(" *GRYT*1*x "), "*GRYT*1*x");
        assert_eq!(qr_from_link("gryt://link?p=%zz"), "gryt://link?p=%zz");
    }

    #[test]
    fn approver_done_counts_failures() {
        assert_eq!(approver_done("Pixel", None, 0), "Pixel is linked.");
        assert!(approver_done("Pixel", Some("3 messages of history came across."), 2)
            .ends_with("It couldn't be added to 2 conversations yet. It joins those the next time someone sends a message there."));
    }

    #[test]
    fn device_parts_and_near() {
        let (text, at) = device_parts("", Some("Gryt"), Some("Android"));
        assert_eq!((text.as_str(), at[0].clone()), ("A device, Gryt on Android", 0..8));
        assert_eq!(near(None, Some("Oslo")), "Its location is unknown. You're near Oslo.");
        assert_eq!(joining(1), "Joining your server\u{2026}");
        assert_eq!(joining(3), "Joining your 3 servers\u{2026}");
    }
}
