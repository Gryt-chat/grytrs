//! `DiscordImportDialog`, `DiscordImportCard` and `DiscordImportReceipt`, and
//! the formatting in `utils/discordImport.ts`: bringing one Discord DM over
//! from a data package. The words and the states are here. Reading the
//! package and sending into the DM are not, see `PORT.md`.

/// `Count`: how far one of the three bars has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Count {
    pub done: u64,
    pub total: u64,
}

impl Count {
    /// `Math.round(done / total * 100)`, and 0 for an empty bar.
    pub fn pct(&self) -> u64 {
        if self.total == 0 { 0 } else { ((self.done as f64 / self.total as f64) * 100.0).round() as u64 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    TooLarge,
    NotDownloaded,
}

/// `ImportLeftOut`: a file that didn't come over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    pub reason: Reason,
}

/// One DM in the package, as the picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dm {
    pub channel_id: String,
    pub name: String,
    pub messages: u64,
    pub files: u64,
    pub first_at: i64,
    pub last_at: i64,
}

/// `DiscordImportPlan`, as much as the confirm step shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub dm: Dm,
    pub links_until: Option<i64>,
}

/// `DiscordImportState`.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Running {
        paused: bool,
        messages: Count,
        downloaded: Count,
        sent: Count,
        bytes_per_second: f64,
        finishes_at: Option<i64>,
        limited: bool,
        links_until: Option<i64>,
        peer_added: bool,
    },
    Asked { by: String },
    Missing { files: u64, imported: u64, links_until: Option<i64>, left_out: Vec<LeftOut> },
    Stopped { name: String, done: u64, total: u64 },
    Done {
        mine: u64,
        theirs: Option<u64>,
        files: u64,
        too_large: u64,
        first_at: i64,
        last_at: i64,
        left_out: Vec<LeftOut>,
    },
}

/// `fmtCount`: `toLocaleString("en-US")`.
pub fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `fmtDuration`.
pub fn fmt_duration(ms: i64) -> String {
    let minutes = ((ms as f64 / 60_000.0).round() as i64).max(1);
    if minutes < 60 {
        return format!("{minutes} min");
    }
    let (h, m) = (minutes / 60, minutes % 60);
    if m > 0 { format!("{h} h {m} min") } else { format!("{h} h") }
}

/// `formatFileSize`: binary units, one decimal.
pub fn format_file_size(bytes: u64) -> String {
    let b = bytes as f64;
    const K: f64 = 1024.0;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.1} KB", b / K)
    } else if b < K * K * K {
        format!("{:.1} MB", b / (K * K))
    } else {
        format!("{:.1} GB", b / (K * K * K))
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// (year, month 1-12, day, weekday name, hour, minute), in UTC.
fn civil(ms: i64) -> (i64, usize, i64, &'static str, i64, i64) {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m as usize, d, DAYS[days.rem_euclid(7) as usize], rem / 3600, rem % 3600 / 60)
}

fn clock(h: i64, m: i64) -> String {
    let (h12, half) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12:02}:{m:02} {half}")
}

/// `fmtWhen`, as en-US words it: "Sat, Nov 9, 02:05 PM".
pub fn fmt_when(ms: i64) -> String {
    let (_, mo, d, wd, h, mi) = civil(ms);
    format!("{wd}, {} {d}, {}", MONTHS[mo - 1], clock(h, mi))
}

/// `fmtTime`: "02:05 PM".
pub fn fmt_time(ms: i64) -> String {
    let (.., h, mi) = civil(ms);
    clock(h, mi)
}

/// `monthYear`: "Nov 2026".
pub fn month_year(ms: i64) -> String {
    let (y, mo, ..) = civil(ms);
    format!("{} {y}", MONTHS[mo - 1])
}

/// The confirm step's "Nov 9, 2026".
pub fn day_month_year(ms: i64) -> String {
    let (y, mo, d, ..) = civil(ms);
    format!("{} {d}, {y}", MONTHS[mo - 1])
}

pub fn year(ms: i64) -> i64 {
    civil(ms).0
}

/// (year, month 1-12, day) in UTC, for other modules' dates.
pub fn ymd(ms: i64) -> (i64, usize, i64) {
    let (y, m, d, ..) = civil(ms);
    (y, m, d)
}

/// A line with bold runs in it: `(text, bold)` pieces in order.
pub type Rich = Vec<(&'static str, bool)>;

/* ── The dialog ─────────────────────────────────────────────────────── */

pub fn step_label(step: u8) -> String {
    format!("Step {step} of 3")
}

pub fn get_title(peer: &str) -> String {
    format!("Bring your Discord chat with {peer} over")
}

pub const GET_HINT: &str = "Gryt doesn\u{2019}t log in to Discord. You ask Discord for a copy of your data, and this computer reads it.";

pub fn get_steps() -> Vec<Rich> {
    vec![
        vec![("In Discord, open ", false), ("Settings \u{2192} Data & Privacy \u{2192} Request all of my data", true), (".", false)],
        vec![
            ("Tick ", false),
            ("Account", true),
            (", ", false),
            ("Messages", true),
            (" and ", false),
            ("Servers", true),
            (". Discord emails you a .zip, usually within a few days.", false),
        ],
        vec![
            ("Drop the .zip here ", false),
            ("the day the email comes", true),
            (". The file links in it stop working soon after.", false),
        ],
    ]
}

pub const READING: &str = "Reading the package\u{2026}";
pub const DROP_BOLD: &str = "Drop package.zip";
pub const DROP_OR: &str = " or ";
pub const DROP_LINK: &str = "choose a file";
pub const NOT_A_PACKAGE: &str = "That zip isn\u{2019}t a Discord data package. It should have a Messages folder in it.";
pub const NO_DMS: &str = "There are no DMs with messages in that package. Was Messages ticked when you asked for it?";

pub const PICK_TITLE: &str = "Which chat is this?";
pub fn pick_hint(n: usize) -> String {
    format!("Your package has {} DMs. The one you talk most in is first.", fmt_count(n as u64))
}
pub const SEARCH_PLACEHOLDER: &str = "Search by Discord name";

/// The picker's filter: a lowercase substring of the name.
pub fn filter<'a>(dms: &'a [Dm], query: &str) -> Vec<&'a Dm> {
    let q = query.trim().to_lowercase();
    dms.iter().filter(|d| d.name.to_lowercase().contains(&q)).collect()
}

pub fn dm_line(d: &Dm) -> String {
    format!(
        "{} messages from you \u{b7} {} files \u{b7} {} to {}",
        fmt_count(d.messages),
        fmt_count(d.files),
        year(d.first_at),
        year(d.last_at)
    )
}

pub fn confirm_title(peer: &str) -> String {
    format!("Import into your chat with {peer}")
}

pub fn expired(links_until: Option<i64>, now_ms: i64) -> bool {
    links_until.is_some_and(|at| at < now_ms)
}

/// The facts table: label, value, and whether the value reads as an error.
pub fn facts(plan: &Plan, now_ms: i64) -> Vec<(&'static str, String, bool)> {
    let mut out = vec![
        ("From", format!("{} on Discord", plan.dm.name), false),
        (
            "Your messages",
            format!("{}, from {}", fmt_count(plan.dm.messages), day_month_year(plan.dm.first_at)),
            false,
        ),
        ("Files", fmt_count(plan.dm.files), false),
    ];
    if let Some(at) = plan.links_until {
        out.push(("Discord\u{2019}s file links work until", fmt_when(at), expired(Some(at), now_ms)));
    }
    out
}

pub const EXPIRED_HINT: &str = "Those links already stopped working, so only your messages come over. Request a new package to get the files.";

pub fn only_your_side(peer: &str) -> String {
    format!(
        "Only your side is in your package. {peer} sees yours come in, tagged Discord, and can add theirs from their own package. Until they do, you\u{2019}ll see your messages only."
    )
}

pub const FILES_HINT: &str = "Files download to this computer first, a few at a time, so they\u{2019}re safe before the links stop working. Then they go up to the server encrypted, as fast as your upload allows. You can pause and pick up later.";

pub fn start_label(expired: bool) -> &'static str {
    if expired { "Import messages" } else { "Start import" }
}

/* ── The card ───────────────────────────────────────────────────────── */

pub fn done_side(theirs: Option<u64>) -> &'static str {
    if theirs.is_none() { "your side" } else { "both sides" }
}

pub fn done_counts(mine: u64, theirs: Option<u64>, peer: &str) -> String {
    match theirs {
        None => format!("{} from you", fmt_count(mine)),
        Some(t) => format!("{} from you, {} from {peer}", fmt_count(mine), fmt_count(t)),
    }
}

pub fn too_large_line(n: u64) -> String {
    format!(
        "{} {} too big for this server, and their messages say so.",
        fmt_count(n),
        if n == 1 { "file was" } else { "files were" }
    )
}

pub fn done_span(files: u64, first_at: i64, last_at: i64) -> String {
    format!("{} files \u{b7} {} to {}", fmt_count(files), month_year(first_at), month_year(last_at))
}

pub fn stopped_text(name: &str, done: u64, total: u64) -> String {
    format!(
        "{} of {} messages from {name} are in. Drop the same package again to carry on. Anything already here is skipped, and files that finished downloading aren\u{2019}t fetched twice.",
        fmt_count(done),
        fmt_count(total)
    )
}

pub fn asked_title(by: &str) -> String {
    format!("{by} is bringing your Discord chat over")
}

pub const ASKED_TEXT: &str = "Their messages from Discord are coming in. Yours aren\u{2019}t in their package, so add them from your own Discord data.";

pub fn missing_title(left: u64) -> String {
    format!("{} {} couldn\u{2019}t be downloaded", fmt_count(left), if left == 1 { "file" } else { "files" })
}

/// `whyMissing`. `desktop` is `isElectron()`, which this client always is.
pub fn why_missing(links_until: Option<i64>, now_ms: i64, desktop: bool) -> String {
    match links_until {
        Some(at) if at < now_ms => format!("The links stopped working {}.", fmt_when(at)),
        _ if desktop => "Discord didn\u{2019}t hand them over.".into(),
        _ => "A browser can only download pictures, videos and text from Discord, so PDFs, zips and similar need the Gryt desktop app.".into(),
    }
}

pub fn missing_text(links_until: Option<i64>, imported: u64, now_ms: i64, desktop: bool) -> String {
    format!(
        "{} All messages are in, and {} files are too.",
        why_missing(links_until, now_ms, desktop),
        fmt_count(imported)
    )
}

pub fn missing_steps() -> Vec<Rich> {
    vec![
        vec![("Request your data from Discord again, with ", false), ("Messages", true), (" ticked.", false)],
        vec![("Drop the new .zip in here the day the email comes.", false)],
        vec![("Gryt fetches only the missing files.", false)],
    ]
}

pub fn running_title(paused: bool) -> &'static str {
    if paused { "Import paused" } else { "Importing from Discord" }
}

pub fn bar_count(c: Count) -> String {
    format!("{} of {}", fmt_count(c.done), fmt_count(c.total))
}

/// The speed line, and the finish time with the links' deadline when known.
pub fn speed_line(bytes_per_second: f64, finishes_at: Option<i64>, links_until: Option<i64>) -> String {
    let mut s = format!("{}/s.", format_file_size(bytes_per_second.round() as u64));
    if let Some(at) = finishes_at {
        let links = links_until.map(|l| format!(", links work until {}", fmt_when(l))).unwrap_or_default();
        s.push_str(&format!(" Finishes around {}{links}.", fmt_time(at)));
    }
    s
}

pub const LIMITED: &str = "Waiting on this server\u{2019}s upload limit. It carries on by itself.";

pub fn only_yours_running(peer: &str) -> String {
    format!("This is only your side. {peer} can add theirs any time, and this doesn\u{2019}t wait for them.")
}

/* ── The receipt ────────────────────────────────────────────────────── */

pub const RECEIPT_TITLE: &str = "Discord import finished";

pub fn receipt_summary(left_out: usize) -> String {
    if left_out == 0 {
        "Everything came over.".into()
    } else {
        format!(
            "{} {} didn\u{2019}t come over. All your messages did, and those messages say a file is missing.",
            fmt_count(left_out as u64),
            if left_out == 1 { "file" } else { "files" }
        )
    }
}

/// `need`: the biggest too-large file, rounded up to whole MB.
pub fn need_mb(left_out: &[LeftOut]) -> u64 {
    let biggest = left_out
        .iter()
        .filter(|f| f.reason == Reason::TooLarge)
        .map(|f| f.size.unwrap_or(0))
        .max()
        .unwrap_or(0);
    biggest.div_ceil(1024 * 1024)
}

pub fn too_big_hint(can_change_limit: bool, need: u64) -> String {
    if can_change_limit {
        format!(
            "Raise this server\u{2019}s upload limit to at least {} MB in Server settings, then try again.",
            fmt_count(need)
        )
    } else {
        format!(
            "Ask whoever runs this server to raise the upload limit to at least {} MB, then try again.",
            fmt_count(need)
        )
    }
}

pub const TOO_BIG_HEADING: &str = "Too big for this server";
pub const GONE_HEADING: &str = "Couldn\u{2019}t be downloaded";
pub const GONE_HINT: &str = "Discord didn\u{2019}t hand these over. In a browser, PDFs, zips and similar need the Gryt desktop app. Otherwise, a newer package from Discord can have working links.";

#[cfg(test)]
mod tests {
    use super::*;

    const NOV_9_2026_1405: i64 = 1_794_233_100_000;

    #[test]
    fn counts_get_commas() {
        assert_eq!(fmt_count(0), "0");
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_count(2093), "2,093");
        assert_eq!(fmt_count(1_234_567), "1,234,567");
    }

    #[test]
    fn durations_and_sizes() {
        assert_eq!(fmt_duration(10_000), "1 min");
        assert_eq!(fmt_duration(59 * 60_000), "59 min");
        assert_eq!(fmt_duration(60 * 60_000), "1 h");
        assert_eq!(fmt_duration(95 * 60_000), "1 h 35 min");
        assert_eq!(format_file_size(1000), "1000 B");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn dates_read_in_utc() {
        assert_eq!(fmt_when(NOV_9_2026_1405), "Mon, Nov 9, 02:05 PM");
        assert_eq!(fmt_time(NOV_9_2026_1405), "02:05 PM");
        assert_eq!(month_year(NOV_9_2026_1405), "Nov 2026");
        assert_eq!(day_month_year(NOV_9_2026_1405), "Nov 9, 2026");
        assert_eq!(fmt_time(0), "12:00 AM");
        assert_eq!(year(0), 1970);
    }

    fn dm(name: &str) -> Dm {
        Dm { channel_id: name.into(), name: name.into(), messages: 2093, files: 41, first_at: 0, last_at: NOV_9_2026_1405 }
    }

    #[test]
    fn the_picker_filters_by_name() {
        let dms = [dm("Kari"), dm("jonas"), dm("Karl")];
        let names: Vec<_> = filter(&dms, " KAR ").into_iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Kari", "Karl"]);
        assert_eq!(dm_line(&dms[0]), "2,093 messages from you \u{b7} 41 files \u{b7} 1970 to 2026");
    }

    #[test]
    fn expired_links_turn_the_row_red_and_the_button_says_so() {
        let plan = Plan { dm: dm("Kari"), links_until: Some(NOV_9_2026_1405) };
        let f = facts(&plan, NOV_9_2026_1405 + 1);
        assert_eq!(f.len(), 4);
        assert!(f[3].2);
        assert!(!facts(&plan, 0)[3].2);
        assert_eq!(start_label(expired(plan.links_until, NOV_9_2026_1405 + 1)), "Import messages");
        assert_eq!(facts(&Plan { links_until: None, ..plan }, 0).len(), 3);
    }

    #[test]
    fn why_files_went_missing() {
        assert_eq!(why_missing(Some(0), 1, true), format!("The links stopped working {}.", fmt_when(0)));
        assert_eq!(why_missing(None, 1, true), "Discord didn\u{2019}t hand them over.");
        assert!(why_missing(Some(10), 1, false).starts_with("A browser"));
        assert_eq!(missing_title(1), "1 file couldn\u{2019}t be downloaded");
    }

    #[test]
    fn the_speed_line_names_the_deadline_only_when_known() {
        assert_eq!(speed_line(1536.0, None, None), "1.5 KB/s.");
        assert_eq!(
            speed_line(2048.0, Some(NOV_9_2026_1405), Some(NOV_9_2026_1405)),
            "2.0 KB/s. Finishes around 02:05 PM, links work until Mon, Nov 9, 02:05 PM."
        );
        assert_eq!(Count { done: 1, total: 3 }.pct(), 33);
        assert_eq!(Count::default().pct(), 0);
    }

    #[test]
    fn the_receipt_asks_for_the_biggest_file_rounded_up() {
        let f = |size, reason| LeftOut { name: "x".into(), url: "u".into(), size, reason };
        let left = [f(Some(30 * 1024 * 1024 + 1), Reason::TooLarge), f(Some(900), Reason::NotDownloaded), f(None, Reason::TooLarge)];
        assert_eq!(need_mb(&left), 31);
        assert_eq!(too_big_hint(true, 31), "Raise this server\u{2019}s upload limit to at least 31 MB in Server settings, then try again.");
        assert_eq!(receipt_summary(0), "Everything came over.");
        assert!(receipt_summary(1).starts_with("1 file didn"));
    }
}
