//! `ServerOverviewTab.tsx`: the server's name, picture and description, and
//! the switches under them.
//!
//! Every field saves on blur rather than on a Save button, and only where it
//! differs from what the server last said. A switch that the server refuses
//! flips back.

/// `MAX_ICON_SIZE_BYTES`.
pub const MAX_ICON_BYTES: u64 = 25 * 1024 * 1024;

pub const HEADING_EDITABLE: &str = "Update the server display name and icon.";
pub const HEADING_READONLY: &str =
    "You can see these settings, but your role cannot change them.";

/// `manage_server` is owner-only by default, so an owner who grants it
/// should get a form that works.
pub const NEEDS: &str = "manage_server";

pub const SERVER: &str = "Server";
pub const DISPLAY_NAME: &str = "Display name";
pub const DISPLAY_NAME_PLACEHOLDER: &str = "My Gryt Server";
pub const DESCRIPTION: &str = "Description";
pub const DESCRIPTION_PLACEHOLDER: &str = "A place to hang out";
pub const SAVING: &str = "Saving\u{2026}";

/// `iconHint`: what the picture says it will do if you click it.
pub fn icon_hint(uploading: bool, clearing: bool, can_edit: bool) -> &'static str {
    if uploading {
        "Uploading..."
    } else if clearing {
        "Clearing..."
    } else if can_edit {
        "Click to change icon"
    } else {
        "Server icon"
    }
}

/// `parseMbToBytes`. Blank, unparseable, zero and negative all read as "no
/// limit" rather than as zero bytes.
pub fn mb_to_bytes(typed: &str) -> Option<u64> {
    let raw = typed.trim();
    if raw.is_empty() {
        return None;
    }
    let n: f64 = raw.parse().ok()?;
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    Some((n * 1024.0 * 1024.0).floor() as u64)
}

/// What the field shows for a limit the server has set.
pub fn bytes_to_mb(bytes: Option<u64>) -> String {
    match bytes {
        None | Some(0) => String::new(),
        Some(b) => {
            let mb = b as f64 / (1024.0 * 1024.0);
            if (mb - mb.round()).abs() < 0.001 {
                format!("{}", mb.round() as u64)
            } else {
                format!("{mb:.1}")
            }
        }
    }
}

// ── The three normalisers ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JoinPolicy {
    /// Anything unrecognised reads as this, matching the server's own
    /// `normaliseJoinPolicy`. A newer value must leave a server harder to
    /// get into, not easier.
    #[default]
    Invite,
    Request,
    Open,
}

impl JoinPolicy {
    pub fn parse(v: &str) -> JoinPolicy {
        match v {
            "open" => JoinPolicy::Open,
            "request" => JoinPolicy::Request,
            _ => JoinPolicy::Invite,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            JoinPolicy::Invite => "invite",
            JoinPolicy::Request => "request",
            JoinPolicy::Open => "open",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            JoinPolicy::Invite => "With an invite",
            JoinPolicy::Request => "After you let them in",
            JoinPolicy::Open => "Anyone, no invite",
        }
    }
}

pub const JOIN_POLICIES: [JoinPolicy; 3] =
    [JoinPolicy::Invite, JoinPolicy::Request, JoinPolicy::Open];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sensitivity {
    Low,
    #[default]
    Normal,
    High,
}

impl Sensitivity {
    /// Anything else reads as `normal`, as it does on the server.
    pub fn parse(v: &str) -> Sensitivity {
        match v {
            "low" => Sensitivity::Low,
            "high" => Sensitivity::High,
            _ => Sensitivity::Normal,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Sensitivity::Low => "low",
            Sensitivity::Normal => "normal",
            Sensitivity::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sensitivity::Low => "Low: only obvious floods",
            Sensitivity::Normal => "Normal",
            Sensitivity::High => "High: trips sooner, can catch real people",
        }
    }
}

pub const SENSITIVITIES: [Sensitivity; 3] =
    [Sensitivity::Low, Sensitivity::Normal, Sensitivity::High];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profanity {
    Off,
    Flag,
    #[default]
    Censor,
    Block,
}

impl Profanity {
    pub fn parse(v: &str) -> Profanity {
        match v {
            "off" => Profanity::Off,
            "flag" => Profanity::Flag,
            "block" => Profanity::Block,
            _ => Profanity::Censor,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Profanity::Off => "off",
            Profanity::Flag => "flag",
            Profanity::Censor => "censor",
            Profanity::Block => "block",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Profanity::Off => "Off \u{2014} no filtering",
            Profanity::Flag => "Flag \u{2014} blur profanity (clients can reveal)",
            Profanity::Censor => "Censor \u{2014} replace profanity",
            Profanity::Block => "Block \u{2014} reject message entirely",
        }
    }
}

pub const PROFANITIES: [Profanity; 4] =
    [Profanity::Off, Profanity::Flag, Profanity::Censor, Profanity::Block];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CensorStyle {
    Grawlix,
    Asterisks,
    #[default]
    Emoji,
    Block,
    Hearts,
}

impl CensorStyle {
    pub fn parse(v: &str) -> CensorStyle {
        match v {
            "grawlix" => CensorStyle::Grawlix,
            "asterisks" => CensorStyle::Asterisks,
            "block" => CensorStyle::Block,
            "hearts" => CensorStyle::Hearts,
            _ => CensorStyle::Emoji,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CensorStyle::Grawlix => "grawlix",
            CensorStyle::Asterisks => "asterisks",
            CensorStyle::Emoji => "emoji",
            CensorStyle::Block => "block",
            CensorStyle::Hearts => "hearts",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CensorStyle::Grawlix => "Symbols \u{2014} $#@!%&*",
            CensorStyle::Asterisks => "Asterisks \u{2014} ****",
            CensorStyle::Emoji => "Swear emoji \u{2014} \u{1f92c}\u{1f92c}",
            CensorStyle::Block => "Black bars \u{2014} \u{2588}\u{2588}\u{2588}\u{2588}",
            CensorStyle::Hearts => "Hearts \u{2014} \u{2665}\u{2665}\u{2665}\u{2665}",
        }
    }
}

pub const CENSOR_STYLES: [CensorStyle; 5] = [
    CensorStyle::Grawlix,
    CensorStyle::Asterisks,
    CensorStyle::Emoji,
    CensorStyle::Block,
    CensorStyle::Hearts,
];

/// The replacement-style picker only appears while the mode replaces
/// anything.
pub fn shows_censor_style(mode: Profanity) -> bool {
    mode == Profanity::Censor
}

// ── The sections ────────────────────────────────────────────────────────────

pub const UPLOADS: &str = "Uploads";
pub const UPLOADS_SANDBOXED: &str =
    "New pictures and videos are checked and written out again in a sandbox before anyone sees them.";
pub const UPLOADS_BARE: &str =
    "This server can\u{2019}t check uploads in a sandbox, so it shrinks pictures itself and can\u{2019}t take videos. Hosting from the Gryt desktop app, or with Docker, does both.";
pub const VIDEO_SWITCH: &str = "Let members use video avatars and banners";
pub const VIDEO_YES: &str =
    "Each video becomes a silent clip of up to ten seconds, at the size of the card.";
pub const VIDEO_NO: &str = "Not available here: it needs the same sandbox.";

pub const EXTERNAL_EMOJI: &str = "Emoji from other servers";
pub const EXTERNAL_EMOJI_SWITCH: &str =
    "Let members use custom emoji from their other servers";
pub const EXTERNAL_EMOJI_NOTE: &str =
    "Each one loads from the server it belongs to, so that server sees who reads it, and this server can\u{2019}t check what the picture shows.";

pub const LIMITS: &str = "Limits (optional)";
pub const LIMITS_NOTE: &str =
    "Leave blank for defaults. These affect uploads and voice bandwidth.";
pub const AVATAR_MAX: &str = "Max avatar upload (MB)";
pub const UPLOAD_MAX: &str = "Max file upload (MB)";
pub const EMOJI_MAX: &str = "Max emoji upload (MB)";

pub const PROFANITY: &str = "Profanity filter";
pub const PROFANITY_NOTE: &str =
    "Controls how profane messages are handled on this server.";

pub const SPAM: &str = "Spam filter";
pub const SPAM_NOTE: &str = "Times out anyone who floods chat: the same message over and over, bursts of links or mentions, or DMs to lots of people at once. It never touches the owner, moderators or approved bots. Every timeout goes in the audit log, and repeat offenders get longer ones each time: a minute, then ten, then an hour, then a day.";
pub const SPAM_SWITCH: &str = "Time out spammers automatically";

pub const SYSTEM_CHANNEL: &str = "System messages channel";
pub const SYSTEM_CHANNEL_NOTE: &str = "Choose which text channel receives system messages like \u{201c}user joined\u{201d} and \u{201c}user left\u{201d}.";
/// The value that means "let the server pick".
pub const SYSTEM_CHANNEL_AUTO: &str = "__auto__";
pub const SYSTEM_CHANNEL_AUTO_LABEL: &str = "Auto (first text channel)";

pub const WHO_CAN_JOIN: &str = "Who can join";
pub const WHO_CAN_JOIN_NOTE: &str = "Bans still apply whichever of these you pick, but they hold only as well as the identity behind them \u{2014} somebody without a Gryt account can make a new one, so lean on invites if that matters.";
pub const REQUESTS_NOTE: &str = "People who ask show up under Requests. Nobody gets in until somebody there approves them.";

pub const LAN: &str = "LAN access";
pub const LAN_NOTE: &str = "When enabled, clients on the same local network can join without an invite code. Remote connections still require an invite.";
pub const LAN_SWITCH: &str = "Allow anyone on LAN to join";

pub const DISCOVERABILITY: &str = "Discoverability";
pub const DISCOVERABILITY_NOTE: &str = "When disabled, the server\u{2019}s public info endpoint is hidden. Non-members will not be able to see the server name, description, or member count before joining.";
pub const DISCOVERABILITY_SWITCH: &str = "Allow public server info";

/// The note under Who can join, which only appears on the one policy that
/// leaves somebody waiting.
pub fn shows_requests_note(policy: JoinPolicy) -> bool {
    policy == JoinPolicy::Request
}

/// `media.video && videoProfiles`: a host that cannot take video leaves the
/// switch off and locked however the setting is stored.
pub fn video_switch(media_video: bool, setting: bool) -> bool {
    media_video && setting
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unrecognised_join_policy_leaves_the_server_harder_to_get_into() {
        assert_eq!(JoinPolicy::parse("open"), JoinPolicy::Open);
        assert_eq!(JoinPolicy::parse("request"), JoinPolicy::Request);
        assert_eq!(JoinPolicy::parse("invite"), JoinPolicy::Invite);
        // `approval` exists on the server as room to grow, and a client that
        // has not heard of it must not read it as "anyone".
        assert_eq!(JoinPolicy::parse("approval"), JoinPolicy::Invite);
        assert_eq!(JoinPolicy::parse(""), JoinPolicy::Invite);
        assert_eq!(JoinPolicy::default(), JoinPolicy::Invite);
    }

    #[test]
    fn an_unrecognised_sensitivity_reads_as_normal() {
        assert_eq!(Sensitivity::parse("low"), Sensitivity::Low);
        assert_eq!(Sensitivity::parse("high"), Sensitivity::High);
        assert_eq!(Sensitivity::parse("extreme"), Sensitivity::Normal);
        assert_eq!(Sensitivity::parse(""), Sensitivity::Normal);
    }

    #[test]
    fn an_unrecognised_profanity_mode_reads_as_censor() {
        for v in ["off", "flag", "block"] {
            assert_eq!(Profanity::parse(v).as_str(), v);
        }
        assert_eq!(Profanity::parse("nonsense"), Profanity::Censor);
        assert_eq!(Profanity::parse(""), Profanity::Censor);
    }

    #[test]
    fn the_replacement_picker_only_shows_while_something_is_replaced() {
        assert!(shows_censor_style(Profanity::Censor));
        assert!(!shows_censor_style(Profanity::Off));
        assert!(!shows_censor_style(Profanity::Flag));
        assert!(!shows_censor_style(Profanity::Block));
    }

    #[test]
    fn a_blank_or_nonsense_limit_is_no_limit_rather_than_zero() {
        assert_eq!(mb_to_bytes(""), None);
        assert_eq!(mb_to_bytes("   "), None);
        assert_eq!(mb_to_bytes("lots"), None);
        assert_eq!(mb_to_bytes("0"), None);
        assert_eq!(mb_to_bytes("-5"), None);
    }

    #[test]
    fn a_limit_is_floored_to_whole_bytes() {
        assert_eq!(mb_to_bytes("5"), Some(5 * 1024 * 1024));
        assert_eq!(mb_to_bytes(" 2.5 "), Some(2_621_440));
        // A third of a megabyte is not a whole number of bytes.
        assert_eq!(mb_to_bytes("0.333"), Some(349_175));
    }

    #[test]
    fn the_field_shows_a_whole_number_where_the_limit_is_one() {
        assert_eq!(bytes_to_mb(Some(5 * 1024 * 1024)), "5");
        assert_eq!(bytes_to_mb(Some(2_621_440)), "2.5");
        // No limit leaves the field blank rather than showing 0.
        assert_eq!(bytes_to_mb(None), "");
        assert_eq!(bytes_to_mb(Some(0)), "");
    }

    #[test]
    fn a_limit_survives_the_round_trip() {
        for typed in ["5", "25", "2.5", "0.5"] {
            let bytes = mb_to_bytes(typed).unwrap();
            assert_eq!(bytes_to_mb(Some(bytes)), typed, "{typed}");
        }
    }

    #[test]
    fn the_icon_hint_says_what_is_happening_before_what_you_may_do() {
        assert_eq!(icon_hint(true, false, true), "Uploading...");
        assert_eq!(icon_hint(false, true, true), "Clearing...");
        assert_eq!(icon_hint(false, false, true), "Click to change icon");
        // Without the permission it names the thing rather than offering.
        assert_eq!(icon_hint(false, false, false), "Server icon");
        // Busy wins over not being allowed, since a busy state is already
        // somebody else's doing.
        assert_eq!(icon_hint(true, false, false), "Uploading...");
    }

    #[test]
    fn a_host_that_cannot_take_video_leaves_the_switch_off() {
        assert!(video_switch(true, true));
        assert!(!video_switch(true, false));
        // The setting says yes, the host cannot. The switch reads off.
        assert!(!video_switch(false, true));
    }

    #[test]
    fn only_the_request_policy_explains_where_people_wait() {
        assert!(shows_requests_note(JoinPolicy::Request));
        assert!(!shows_requests_note(JoinPolicy::Invite));
        assert!(!shows_requests_note(JoinPolicy::Open));
    }

    #[test]
    fn every_option_list_round_trips_through_its_own_parse() {
        for p in JOIN_POLICIES {
            assert_eq!(JoinPolicy::parse(p.as_str()), p);
        }
        for s in SENSITIVITIES {
            assert_eq!(Sensitivity::parse(s.as_str()), s);
        }
        for p in PROFANITIES {
            assert_eq!(Profanity::parse(p.as_str()), p);
        }
        for c in CENSOR_STYLES {
            assert_eq!(CensorStyle::parse(c.as_str()), c);
        }
    }
}
