//! `reportDialog.tsx`, with `buildReport` and `describeAttached` from
//! `@gryt/core` and `submit.ts`: the in-app bug report and feedback form,
//! which posts to `packages/reports`.

use serde::{Serialize, Serializer};

/// `MESSAGE_MAX` and `TITLE_MAX`, in UTF-16 units as JS counts them.
pub const MESSAGE_MAX: usize = 8000;
pub const TITLE_MAX: usize = 120;
/// `reportsConfig()`'s default. `GRYT_REPORTS_URL` overrides it for a dev box.
pub const DEFAULT_URL: &str = "https://reports.gryt.chat";
/// `X-Gryt-App`. The service only takes ids it has a key entry for.
pub const APP: &str = "desktop";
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

/// `COPY`. The same words the mobile form uses.
pub struct Copy {
    pub title: &'static str,
    pub description: &'static str,
    pub placeholder: &'static str,
    pub send: &'static str,
}

pub fn copy(kind: Kind) -> Copy {
    match kind {
        Kind::Bug => Copy {
            title: "Report a bug",
            description: "What happened, and what you were doing when it did.",
            placeholder: "The call dropped when I switched network\u{2026}",
            send: "Send report",
        },
        Kind::Feedback => Copy {
            title: "Give feedback",
            description: "Something missing, something in the way, something you liked.",
            placeholder: "I wish I could\u{2026}",
            send: "Send feedback",
        },
    }
}

pub const SENDING: &str = "Sending\u{2026}";
pub const SUMMARY_ATTACHED: &str = "What gets sent with this";
pub const SUMMARY_JSON: &str = "Read the exact data";
pub const LOGS_LABEL: &str = "Include the app\u{2019}s recent log. It makes a bug far easier to find, and it can contain personal information \u{2014} a failed connection records the address of the server, which for a self-hosted one is often a home address.";

/// The line under the checkbox, which changes with it.
/// The line under the privacy note, around its link.
pub const SCREENSHOT: (&str, &str, &str) = ("Want to add a screenshot? ", "Open an issue on GitHub", " instead.");
const NEW_ISSUE: &str = "https://github.com/Gryt-chat/gryt/issues/new";

/// `issueUrl`: the matching issue form on GitHub, filled in with what was typed.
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
        "No messages and no names. The log may name servers you connect to."
    } else {
        "No messages, no names, and nothing about who you talk to."
    }
}

pub fn sent_title(kind: Kind) -> &'static str {
    match kind {
        Kind::Bug => "Bug report received",
        Kind::Feedback => "Feedback received",
    }
}

pub fn sent_body(kind: Kind) -> &'static str {
    match kind {
        Kind::Bug => "Thanks for your bug report, we greatly appreciate it.",
        Kind::Feedback => "Thanks for your feedback, we greatly appreciate it.",
    }
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The longest prefix of `s` that fits in `max` UTF-16 units.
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

/// `text()`: trimmed, capped, and nothing rather than empty.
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

/// What the app knows about itself. Everything is optional; `build` drops
/// what is missing.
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
    /// JSON.stringify writes 1, not 1.0.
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
            /// `some()`: nothing at all when no field has a value.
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

/// `buildReport`. `type` and `message` always, the rest only when known.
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

/// `uptime()`: "2 min", not "127 s".
fn uptime(seconds: u64) -> String {
    if seconds < 90 {
        return format!("{seconds} sec");
    }
    let minutes = (seconds as f64 / 60.0).round() as u64;
    if minutes < 90 {
        format!("{minutes} min")
    } else {
        format!("{} h", (minutes as f64 / 60.0).round() as u64)
    }
}

fn platform_label(p: &str) -> String {
    match p {
        "darwin" | "macos" => "macOS".into(),
        "win32" | "windows" => "Windows".into(),
        "linux" => "Linux".into(),
        "ios" => "iOS".into(),
        "android" => "Android".into(),
        _ => {
            let mut c = p.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

fn js_scale(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

/// `describeAttached`, built from the report so it can't drift from what goes.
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
    add("Channel", app.channel.clone());
    add(
        "System",
        device.platform.as_ref().map(|p| {
            [Some(platform_label(p)), device.os_version.clone()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }),
    );
    add("Simulator", (device.is_emulator == Some(true)).then(|| "yes".into()));
    add("Electron", runtime.electron_version.clone());
    add("Chrome", runtime.chrome_version.clone());
    add("React Native", runtime.react_native_version.clone());
    add("Expo", runtime.expo_version.clone());
    add(
        "Window",
        device.screen.map(|s| format!("{}\u{d7}{} @{}x", s.width, s.height, js_scale(s.scale))),
    );
    add("Timezone", device.timezone.clone());
    add("Where you were", context.route.clone());
    add("Running for", context.session_uptime_sec.map(uptime));
    add("Server", context.server_version.clone());
    add("In voice", (context.voice_active == Some(true)).then(|| "yes".into()));
    add(
        "Own server",
        (extra.embedded_server == Some(true))
            .then(|| extra.embedded_server_version.clone().unwrap_or_else(|| "yes".into())),
    );
    add("Log", r.logs.as_ref().map(|l| format!("last {} lines", l.len())));
    add("Install", app.install_id.clone());
    out
}

/// `JSON.stringify(report, null, 2)`, which is also what gets posted, compact.
pub fn pretty(r: &Report) -> String {
    serde_json::to_string_pretty(r).unwrap_or_default()
}

pub fn body(r: &Report) -> String {
    serde_json::to_string(r).unwrap_or_default()
}

/// `${config.url}/v1/reports`, with trailing slashes off the base.
pub fn endpoint(base: &str) -> String {
    format!("{}/v1/reports", base.trim_end_matches('/'))
}

/// The ERR for a request that never got an answer.
pub const NETWORK_FAILED: &str = "That did not send. Check your connection and try again.";

/// `explain()`: nothing for 202, otherwise what to say. Every message keeps
/// the typed text in the box.
pub fn explain(status: u16, retry_after: Option<&str>, now_ms: i64) -> Option<String> {
    Some(match status {
        202 => return None,
        429 => match retry_after.and_then(|h| wait(h, now_ms)) {
            Some(w) => format!("That is a lot of reports at once. Try again in {w}."),
            None => "That is a lot of reports at once. Try again shortly.".into(),
        },
        413 => "That is too long to send. Try trimming it down.".into(),
        403 => "Reports are not being accepted from this app.".into(),
        _ => "That did not send. Something on our side.".into(),
    })
}

/// `retryAfter()`: seconds or an HTTP date, as a duration somebody reads.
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
        return Some(format!("{} seconds", remaining.round().max(1.0) as i64));
    }
    Some(format!("{} minutes", (remaining / 60.0).round() as i64))
}

/// An IMF-fixdate, `Sun, 06 Nov 1994 08:49:37 GMT`, in ms since the epoch.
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
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400) + h * 3600 + m * 60 + sec) * 1000)
}

/// `readPlatform()`'s three answers, from Rust's own name for the OS.
pub fn platform(os: &str) -> Option<&'static str> {
    match os {
        "windows" => Some("win32"),
        "macos" => Some("darwin"),
        "linux" => Some("linux"),
        _ => None,
    }
}

/// `crypto.randomUUID()`.
pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    uuid_v4(b)
}

/// The same, from bytes given.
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
        assert_eq!(wait("0.2", 0).unwrap(), "1 seconds");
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
}
