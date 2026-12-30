use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
use serde::{Serialize, Serializer};

pub const MESSAGE_MAX: usize = 8000;
pub const TITLE_MAX: usize = 120;
pub const DEFAULT_URL: &str = "https://reports.gryt.chat";
pub const APP: &str = "grytrs";
pub const TIMEOUT_MS: u64 = 15_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bug,
    Feedback,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bug" => Some(Kind::Bug),
            "feedback" => Some(Kind::Feedback),
            _ => None,
        }
    }
}

pub struct Copy {
    pub title: Msg,
    pub description: Msg,
    pub placeholder: Msg,
    pub send: Msg,
}

pub fn copy(kind: Kind) -> Copy {
    match kind {
        Kind::Bug => Copy {
            title: msg("Report a bug"),
            description: msg("What happened, and what you were doing when it did."),
            placeholder: msg("The call dropped when I switched network\u{2026}"),
            send: msg("Send report"),
        },
        Kind::Feedback => Copy {
            title: msg("Give feedback"),
            description: msg("Something missing, something in the way, something you liked."),
            placeholder: msg("I wish I could\u{2026}"),
            send: msg("Send feedback"),
        },
    }
}

pub const CRASH: Copy = Copy {
    title: msg("Gryt crashed"),
    description: msg("Oops, looks like Gryt crashed. Write down what you were doing and we\u{2019}ll look into it."),
    placeholder: msg("I was sharing my screen when\u{2026}"),
    send: msg("Send report"),
};

pub const TRAY_RESTART: Copy = Copy {
    title: msg("Did something break?"),
    description: msg("You restarted Gryt from the tray. If something went wrong, tell us what happened and we\u{2019}ll look into it."),
    placeholder: msg("It stopped working when\u{2026}"),
    send: msg("Send report"),
};

// What a tray restart passes to the next copy as its --crashed message.
pub const TRAY_RESTART_NOTE: Msg = msg("Restarted from the tray.");

pub const SENDING: Msg = msg("Sending\u{2026}");
pub const SUMMARY_ATTACHED: Msg = msg("What gets sent with this");
pub const SUMMARY_JSON: Msg = msg("Read the exact data");
pub const LOGS_LABEL: Msg = msg("Include the app\u{2019}s recent log. It makes a bug far easier to find, and it can contain personal information \u{2014} a failed connection records the address of the server, which for a self-hosted one is often a home address.");

pub const SCREENSHOT: Msg = msg("Want to add a screenshot? {issue} instead.");
pub const OPEN_ISSUE: Msg = msg("Open an issue on GitHub");
const NEW_ISSUE: &str = "https://github.com/Gryt-chat/gryt/issues/new";

pub fn issue_url(r: &Report) -> String {
    let message = cap_utf16(&r.message, 2000).to_string();
    let join = |a: Option<&String>, b: Option<&String>| [a, b].into_iter().flatten().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let os = join(r.device.as_ref().and_then(|d| d.platform.as_ref()), r.device.as_ref().and_then(|d| d.os_version.as_ref()));
    let version = join(r.app.as_ref().and_then(|a| a.version.as_ref()), r.app.as_ref().and_then(|a| a.channel.as_ref()));
    let pair = |k: &str, v: String| (k.to_string(), v);
    let fields = match r.kind {
        Kind::Bug => vec![
            pair("template", "bug_report.yml".into()),
            pair("what-happened", message),
            pair("environment", format!("- **OS:** {os}\n- **Gryt version:** {version}")),
        ],
        Kind::Feedback => vec![pair("template", "feature_request.yml".into()), pair("problem", message)],
    };
    format!("{NEW_ISSUE}?{}", crate::js::search_string(&fields))
}

pub fn privacy_line(include_logs: bool) -> &'static str {
    if include_logs {
        tr("No messages and no names. The log may name servers you connect to.")
    } else {
        tr("No messages, no names, and nothing about who you talk to.")
    }
}

pub fn sent_title(kind: Kind) -> &'static str {
    match kind {
        Kind::Bug => tr("Bug report received"),
        Kind::Feedback => tr("Feedback received"),
    }
}

pub fn sent_body(kind: Kind) -> &'static str {
    match kind {
        Kind::Bug => tr("Thanks for your bug report, we greatly appreciate it."),
        Kind::Feedback => tr("Thanks for your feedback, we greatly appreciate it."),
    }
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn cap_utf16(s: &str, max: usize) -> &str {
    let mut used = 0;
    for (i, ch) in s.char_indices() {
        used += ch.len_utf16();
        if used > max {
            return &s[..i];
        }
    }
    s
}

fn text(value: Option<&str>, max: usize) -> Option<String> {
    let t = value.unwrap_or("").trim();
    if t.is_empty() {
        return None;
    }
    Some(if units(t) > max { cap_utf16(t, max).to_string() } else { t.to_string() })
}

fn str_(value: &Option<String>) -> Option<String> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

#[derive(Debug, Clone, Default)]
pub struct Diagnostics {
    pub version: Option<String>,
    pub build: Option<String>,
    pub channel: Option<String>,
    pub install_id: Option<String>,
    pub locale: Option<String>,
    pub platform: Option<String>,
    pub os_version: Option<String>,
    pub is_emulator: Option<bool>,
    pub screen: Option<Screen>,
    pub timezone: Option<String>,
    pub engine: Option<String>,
    pub chrome_version: Option<String>,
    pub electron_version: Option<String>,
    pub user_agent: Option<String>,
    pub route: Option<String>,
    pub server_version: Option<String>,
    pub connected: Option<bool>,
    pub voice_active: Option<bool>,
    pub online: Option<bool>,
    pub network_type: Option<String>,
    pub session_uptime_sec: Option<u64>,
    pub embedded_server: Option<bool>,
    pub embedded_server_version: Option<String>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    #[serde(serialize_with = "js_number")]
    pub scale: f64,
}

fn js_number<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    #[serde(rename = "type")]
    pub kind: Kind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<Runtime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ReportContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<Extra>,
}

macro_rules! section {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, Default, Serialize, PartialEq)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            $(#[serde(skip_serializing_if = "Option::is_none")] pub $field: Option<$ty>,)*
        }
        impl $name {
            fn some(self) -> Option<Self> {
                (self != Self::default()).then_some(self)
            }
        }
    };
}

section!(App { version: String, build: String, channel: String, install_id: String, locale: String });
section!(Device { platform: String, os_version: String, is_emulator: bool, screen: Screen, timezone: String });
section!(Runtime {
    engine: String,
    chrome_version: String,
    electron_version: String,
    react_native_version: String,
    expo_version: String,
    user_agent: String,
});
section!(ReportContext {
    route: String,
    server_version: String,
    connected: bool,
    voice_active: bool,
    online: bool,
    network_type: String,
    session_uptime_sec: u64,
});
section!(Extra { embedded_server: bool, embedded_server_version: String });

pub fn build(kind: Kind, message: &str, title: Option<&str>, d: &Diagnostics) -> Report {
    Report {
        kind,
        message: text(Some(message), MESSAGE_MAX).unwrap_or_default(),
        title: text(title, TITLE_MAX),
        app: App {
            version: str_(&d.version),
            build: str_(&d.build),
            channel: str_(&d.channel),
            install_id: str_(&d.install_id),
            locale: str_(&d.locale),
        }
        .some(),
        device: Device {
            platform: str_(&d.platform),
            os_version: str_(&d.os_version),
            is_emulator: d.is_emulator,
            screen: d.screen,
            timezone: str_(&d.timezone),
        }
        .some(),
        runtime: Runtime {
            engine: str_(&d.engine),
            chrome_version: str_(&d.chrome_version),
            electron_version: str_(&d.electron_version),
            react_native_version: None,
            expo_version: None,
            user_agent: str_(&d.user_agent),
        }
        .some(),
        context: ReportContext {
            route: str_(&d.route),
            server_version: str_(&d.server_version),
            connected: d.connected,
            voice_active: d.voice_active,
            online: d.online,
            network_type: str_(&d.network_type),
            session_uptime_sec: d.session_uptime_sec,
        }
        .some(),
        logs: (!d.logs.is_empty()).then(|| d.logs.clone()),
        extra: Extra {
            embedded_server: d.embedded_server,
            embedded_server_version: str_(&d.embedded_server_version),
        }
        .some(),
    }
}

fn uptime(seconds: u64) -> String {
    if seconds < 90 {
        return trf!("{seconds} sec", seconds);
    }
    let minutes = (seconds as f64 / 60.0).round() as u64;
    if minutes < 90 {
        trf!("{minutes} min", minutes)
    } else {
        trf!("{hours} h", hours = (minutes as f64 / 60.0).round() as u64)
    }
}

fn platform_label(p: &str) -> String {
    match p {
        "darwin" | "macos" => "macOS".into(),
        "win32" | "windows" => tr("Windows").into(),
        "linux" => tr("Linux").into(),
        "ios" => "iOS".into(),
        "android" => tr("Android").into(),
        _ => {
            let mut c = p.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

fn js_scale(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

pub fn describe(r: &Report) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut add = |label: &'static str, value: Option<String>| {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            out.push((label, v));
        }
    };
    let app = r.app.clone().unwrap_or_default();
    let device = r.device.clone().unwrap_or_default();
    let runtime = r.runtime.clone().unwrap_or_default();
    let context = r.context.clone().unwrap_or_default();
    let extra = r.extra.clone().unwrap_or_default();
    add(
        "Gryt",
        app.version.as_ref().map(|v| match &app.build {
            Some(b) => format!("v{v} ({b})"),
            None => format!("v{v}"),
        }),
    );
    add(tr("Channel"), app.channel.clone());
    add(
        tr("System"),
        device.platform.as_ref().map(|p| {
            [Some(platform_label(p)), device.os_version.clone()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }),
    );
    add(tr("Simulator"), (device.is_emulator == Some(true)).then(|| tr("yes").into()));
    add(tr("Electron"), runtime.electron_version.clone());
    add(tr("Chrome"), runtime.chrome_version.clone());
    add(tr("React Native"), runtime.react_native_version.clone());
    add(tr("Expo"), runtime.expo_version.clone());
    add(
        tr("Window"),
        device.screen.map(|s| format!("{}\u{d7}{} @{}x", s.width, s.height, js_scale(s.scale))),
    );
    add(tr("Timezone"), device.timezone.clone());
    add(tr("Where you were"), context.route.clone());
    add(tr("Running for"), context.session_uptime_sec.map(uptime));
    add(tr("Server"), context.server_version.clone());
    add(tr("In voice"), (context.voice_active == Some(true)).then(|| tr("yes").into()));
    add(
        tr("Own server"),
        (extra.embedded_server == Some(true))
            .then(|| extra.embedded_server_version.clone().unwrap_or_else(|| tr("yes").into())),
    );
    add(tr("Log"), r.logs.as_ref().map(|l| trn!(l.len(), "last {count} line", "last {count} lines")));
    add(tr("Install"), app.install_id.clone());
    out
}

pub fn pretty(r: &Report) -> String {
    serde_json::to_string_pretty(r).unwrap_or_default()
}

pub fn body(r: &Report) -> String {
    serde_json::to_string(r).unwrap_or_default()
}

pub const SIGN_SCOPE: &str = "gryt:reports";
const SIGN_LIFETIME_SECS: u64 = 120;

pub fn sign(seed: &[u8], body: &str, now_secs: u64, jti: &str) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let key = crate::seed::local_identity(seed, SIGN_SCOPE)?;
    let jwk = key.public_jwk();
    let header = format!(r#"{{"jwk":{{"kty":"EC","crv":"{}","x":"{}","y":"{}"}},"alg":"ES256","typ":"JWT"}}"#, jwk.crv, jwk.x, jwk.y);
    let claims = format!(
        r#"{{"sub":"{}","aud":"{SIGN_SCOPE}","bh":"{}","jti":"{jti}","iat":{now_secs},"exp":{}}}"#,
        jwk.thumbprint(),
        crate::identity::b64url(&Sha256::digest(body.as_bytes())),
        now_secs + SIGN_LIFETIME_SECS
    );
    Ok(key.sign_jws_with_header(&header, &claims))
}

pub const LOG_WINDOW_MS: i64 = 5 * 60 * 1000;
pub const LOG_MAX_LINES: usize = 2000;
const LOG_MAX_LINE_UNITS: usize = 500;
const LOG_MAX_CHARS: usize = 100_000;

pub fn log_line(at_ms: i64, text: &str) -> String {
    let stamped = format!("{} {text}", crate::js::iso_string(at_ms));
    if units(&stamped) > LOG_MAX_LINE_UNITS {
        format!("{}\u{2026}", cap_utf16(&stamped, LOG_MAX_LINE_UNITS))
    } else {
        stamped
    }
}

pub fn recent_log(entries: &[(i64, String)], now_ms: i64) -> Vec<String> {
    let mut out = Vec::new();
    let mut size = 0;
    for (_, text) in entries.iter().rev().take_while(|(at, _)| *at >= now_ms - LOG_WINDOW_MS) {
        size += units(text) + 1;
        if size > LOG_MAX_CHARS {
            break;
        }
        out.push(text.clone());
    }
    out.reverse();
    out
}

pub fn endpoint(base: &str) -> String {
    format!("{}/v1/reports", base.trim_end_matches('/'))
}

pub const NETWORK_FAILED: Msg = msg("That did not send. Check your connection and try again.");

pub fn explain(status: u16, retry_after: Option<&str>, now_ms: i64) -> Option<String> {
    Some(match status {
        202 => return None,
        429 => match retry_after.and_then(|h| wait(h, now_ms)) {
            Some(w) => trf!("That is a lot of reports at once. Try again in {time}.", time = w),
            None => tr("That is a lot of reports at once. Try again shortly.").into(),
        },
        413 => tr("That is too long to send. Try trimming it down.").into(),
        403 => tr("Reports are not being accepted from this app.").into(),
        _ => tr("That did not send. Something on our side.").into(),
    })
}

pub fn wait(header: &str, now_ms: i64) -> Option<String> {
    let h = header.trim();
    let remaining = match h.parse::<f64>() {
        Ok(s) if s.is_finite() => s,
        _ => ((http_date_ms(h)? - now_ms) as f64 / 1000.0).round(),
    };
    if !remaining.is_finite() || remaining <= 0.0 {
        return None;
    }
    if remaining < 90.0 {
        return Some(trn!(remaining.round().max(1.0), "{count} second", "{count} seconds"));
    }
    Some(trn!((remaining / 60.0).round(), "{count} minute", "{count} minutes"))
}

fn http_date_ms(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts.as_slice() else { return None };
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        .iter()
        .position(|m| m == month)? as i64
        + 1;
    let (day, year): (i64, i64) = (day.parse().ok()?, year.parse().ok()?);
    let hms: Vec<i64> = time.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [h, m, sec] = hms.as_slice() else { return None };
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400) + h * 3600 + m * 60 + sec) * 1000)
}

pub fn platform(os: &str) -> Option<&'static str> {
    match os {
        "windows" => Some("win32"),
        "macos" => Some("darwin"),
        "linux" => Some("linux"),
        _ => None,
    }
}

pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    uuid_v4(b)
}

pub fn uuid_v4(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_issue_link_is_what_gryts_issue_url_gives() {
        let d = Diagnostics { platform: Some("macos".into()), os_version: Some("15.1".into()), version: Some("1.12.0".into()), channel: Some("beta".into()), ..Default::default() };
        let r = build(Kind::Bug, "Voice cut out & came back \u{2014} twice", None, &d);
        assert_eq!(issue_url(&r), "https://github.com/Gryt-chat/gryt/issues/new?template=bug_report.yml&what-happened=Voice+cut+out+%26+came+back+%E2%80%94+twice&environment=-+**OS%3A**+macos+15.1%0A-+**Gryt+version%3A**+1.12.0+beta");
        let r = build(Kind::Feedback, "More themes, please \u{2728}", None, &Diagnostics::default());
        assert_eq!(issue_url(&r), "https://github.com/Gryt-chat/gryt/issues/new?template=feature_request.yml&problem=More+themes%2C+please+%E2%9C%A8");
    }

    #[test]
    fn copy_matches_both_kinds() {
        assert_eq!(copy(Kind::Bug).send, "Send report");
        assert_eq!(copy(Kind::Feedback).title, "Give feedback");
        assert_eq!(sent_title(Kind::Bug), "Bug report received");
    }

    #[test]
    fn an_empty_report_is_just_type_and_message() {
        let r = build(Kind::Bug, "  it broke  ", None, &Diagnostics::default());
        assert_eq!(body(&r), r#"{"type":"bug","message":"it broke"}"#);
        assert!(describe(&r).is_empty());
    }

    #[test]
    fn unknown_diagnostics_are_left_off_rather_than_empty() {
        let d = Diagnostics { platform: Some("win32".into()), version: Some(" ".into()), ..Default::default() };
        let r = build(Kind::Feedback, "x", None, &d);
        assert!(r.app.is_none());
        assert_eq!(body(&r), r#"{"type":"feedback","message":"x","device":{"platform":"win32"}}"#);
    }

    #[test]
    fn the_message_is_capped_in_utf16_units() {
        let long = "\u{1F600}".repeat(4001);
        let r = build(Kind::Bug, &long, None, &Diagnostics::default());
        assert_eq!(r.message.encode_utf16().count(), 8000);
    }

    #[test]
    fn scale_serialises_like_js() {
        let d = Diagnostics {
            screen: Some(Screen { width: 1280, height: 800, scale: 1.0 }),
            ..Default::default()
        };
        assert!(body(&build(Kind::Bug, "x", None, &d)).contains(r#""scale":1}"#));
        let d = Diagnostics { screen: Some(Screen { width: 1, height: 1, scale: 1.5 }), ..Default::default() };
        assert!(body(&build(Kind::Bug, "x", None, &d)).contains(r#""scale":1.5}"#));
    }

    #[test]
    fn the_summary_reads_off_the_report() {
        let d = Diagnostics {
            version: Some("0.1.0".into()),
            platform: Some("win32".into()),
            screen: Some(Screen { width: 1280, height: 800, scale: 1.5 }),
            server_version: Some("1.12.0".into()),
            voice_active: Some(false),
            session_uptime_sec: Some(127),
            install_id: Some("abc".into()),
            logs: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        let lines = describe(&build(Kind::Bug, "x", None, &d));
        let labels: Vec<_> = lines.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, ["Gryt", "System", "Window", "Running for", "Server", "Log", "Install"]);
        assert_eq!(lines[0].1, "v0.1.0");
        assert_eq!(lines[1].1, "Windows");
        assert_eq!(lines[2].1, "1280\u{d7}800 @1.5x");
        assert_eq!(lines[3].1, "2 min");
        assert_eq!(lines[5].1, "last 2 lines");
    }

    #[test]
    fn uptime_reads_as_a_duration() {
        assert_eq!(uptime(89), "89 sec");
        assert_eq!(uptime(90), "2 min");
        assert_eq!(uptime(89 * 60), "89 min");
        assert_eq!(uptime(90 * 60), "2 h");
    }

    #[test]
    fn each_status_has_its_words() {
        assert_eq!(explain(202, None, 0), None);
        assert_eq!(explain(413, None, 0).unwrap(), "That is too long to send. Try trimming it down.");
        assert_eq!(explain(403, None, 0).unwrap(), "Reports are not being accepted from this app.");
        assert_eq!(explain(400, None, 0).unwrap(), "That did not send. Something on our side.");
        assert_eq!(explain(500, None, 0).unwrap(), "That did not send. Something on our side.");
    }

    #[test]
    fn retry_after_takes_seconds_or_a_date() {
        assert_eq!(explain(429, Some("30"), 0).unwrap(), "That is a lot of reports at once. Try again in 30 seconds.");
        assert_eq!(wait("0.2", 0).unwrap(), "1 second");
        assert_eq!(wait("600", 0).unwrap(), "10 minutes");
        assert_eq!(wait("-5", 0), None);
        assert_eq!(explain(429, None, 0).unwrap(), "That is a lot of reports at once. Try again shortly.");
        let at = http_date_ms("Sun, 06 Nov 1994 08:49:37 GMT").unwrap();
        assert_eq!(at, 784_111_777_000);
        assert_eq!(wait("Sun, 06 Nov 1994 08:50:37 GMT", at).unwrap(), "60 seconds");
        assert_eq!(wait("soon", 0), None);
    }

    #[test]
    fn the_endpoint_drops_trailing_slashes() {
        assert_eq!(endpoint("https://reports.gryt.chat//"), "https://reports.gryt.chat/v1/reports");
    }

    #[test]
    fn platform_and_uuid() {
        assert_eq!(platform("windows"), Some("win32"));
        assert_eq!(platform("freebsd"), None);
        let id = uuid_v4([0xff; 16]);
        assert_eq!(id, "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }

    #[test]
    fn a_signed_report_verifies_and_binds_the_body() {
        use base64::Engine as _;
        use p256::ecdsa::signature::Verifier;
        let seed: Vec<u8> = (0..32u8).map(|i| i.wrapping_mul(7).wrapping_add(3)).collect();
        let token = sign(&seed, "{\"type\":\"bug\"}", 1000, "id-1").unwrap();
        let (header, claims, sig) = crate::identity::jws_parts(&token).unwrap();
        let header: serde_json::Value = serde_json::from_str(&header).unwrap();
        let claims: serde_json::Value = serde_json::from_str(&claims).unwrap();
        let dec = |v: &serde_json::Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(v.as_str().unwrap()).unwrap();
        let point = [&[4u8][..], &dec(&header["jwk"]["x"]), &dec(&header["jwk"]["y"])].concat();
        let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&point).unwrap();
        let input = token.rsplit_once('.').unwrap().0;
        key.verify(input.as_bytes(), &p256::ecdsa::Signature::from_slice(&sig).unwrap()).unwrap();
        assert_eq!(header["alg"], "ES256");
        assert_eq!(claims["aud"], SIGN_SCOPE);
        assert_eq!(claims["exp"], 1120);
        assert_eq!(claims["sub"], crate::identity::jwk_thumbprint(&header["jwk"]).unwrap());
        let other = sign(&seed, "{}", 1000, "id-1").unwrap();
        assert_ne!(token.split('.').nth(1), other.split('.').nth(1));
    }

    #[test]
    fn the_log_keeps_five_minutes_and_cuts_long_lines() {
        let now = 1_000_000_000;
        let entries = vec![(now - LOG_WINDOW_MS - 1, "old".to_string()), (now - 10, "new".to_string()), (now, "newer".to_string())];
        assert_eq!(recent_log(&entries, now), ["new", "newer"]);
        let long = log_line(0, &"a".repeat(600));
        assert_eq!(units(&long), 501);
        assert!(long.starts_with("1970-01-01T00:00:00.000Z a"));
    }
}
