use crate::spans;
use crate::trn;
use crate::lang::{Msg, msg};
use crate::lang::{dates::Moment, decimal, tr};
use crate::trf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Count {
    pub done: u64,
    pub total: u64,
}

impl Count {
    pub fn pct(&self) -> u64 {
        if self.total == 0 { 0 } else { ((self.done as f64 / self.total as f64) * 100.0).round() as u64 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    TooLarge,
    NotDownloaded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dm {
    pub channel_id: String,
    pub name: String,
    pub messages: u64,
    pub files: u64,
    pub first_at: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub dm: Dm,
    pub links_until: Option<i64>,
}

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

pub fn fmt_count(n: u64) -> String {
    crate::lang::number(n)
}

pub fn fmt_duration(ms: i64) -> String {
    let minutes = ((ms as f64 / 60_000.0).round() as i64).max(1);
    if minutes < 60 {
        return trf!("{minutes} min", minutes);
    }
    let (h, m) = (minutes / 60, minutes % 60);
    if m > 0 { trf!("{hours} h {minutes} min", hours = h, minutes = m) } else { trf!("{hours} h", hours = h) }
}

pub fn format_file_size(bytes: u64) -> String {
    let b = bytes as f64;
    const K: f64 = 1024.0;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        decimal(format!("{:.1} KB", b / K))
    } else if b < K * K * K {
        decimal(format!("{:.1} MB", b / (K * K)))
    } else {
        decimal(format!("{:.1} GB", b / (K * K * K)))
    }
}

pub fn fmt_when(ms: i64) -> String {
    Moment::utc(ms).show(tr("{wday}, {mon} {day}, {hh}:{minute} {ampm}"))
}

pub fn fmt_time(ms: i64) -> String {
    Moment::utc(ms).show(tr("{hh}:{minute} {ampm}"))
}

pub fn month_year(ms: i64) -> String {
    Moment::utc(ms).show(tr("{mon} {year}"))
}

pub fn day_month_year(ms: i64) -> String {
    Moment::utc(ms).show(tr("{mon} {day}, {year}"))
}

pub trait Dates {
    fn when(&self, ms: i64) -> String;
    fn time(&self, ms: i64) -> String;
    fn month_year(&self, ms: i64) -> String;
    fn day_month_year(&self, ms: i64) -> String;
}

pub struct Utc;

impl Dates for Utc {
    fn when(&self, ms: i64) -> String {
        fmt_when(ms)
    }
    fn time(&self, ms: i64) -> String {
        fmt_time(ms)
    }
    fn month_year(&self, ms: i64) -> String {
        month_year(ms)
    }
    fn day_month_year(&self, ms: i64) -> String {
        day_month_year(ms)
    }
}

pub fn year(ms: i64) -> i64 {
    Moment::utc(ms).year
}

pub fn ymd(ms: i64) -> (i64, usize, i64) {
    let at = Moment::utc(ms);
    (at.year, at.month, at.day)
}

// A sentence and where its bold words are.
pub type Rich = (String, Vec<std::ops::Range<usize>>);

pub fn step_label(step: u8) -> String {
    trf!("Step {step} of 3", step)
}

pub fn get_title(peer: &str) -> String {
    trf!("Bring your Discord chat with {peer} over", peer)
}

pub const GET_HINT: Msg = msg("Gryt doesn\u{2019}t log in to Discord. You ask Discord for a copy of your data, and this computer reads it.");

pub fn get_steps() -> Vec<Rich> {
    vec![
        spans!("In Discord, open {menu}.", menu = tr("Settings \u{2192} Data & Privacy \u{2192} Request all of my data")),
        spans!("Tick {account}, {messages} and {servers}. Discord emails you a .zip, usually within a few days.", account = tr("Account"), messages = tr("Messages"), servers = tr("Servers")),
        spans!("Drop the .zip here {when}. The file links in it stop working soon after.", when = tr("the day the email comes")),
    ]
}

pub const READING: Msg = msg("Reading the package\u{2026}");
pub const DROP: Msg = msg("{drop} or {choose}");
pub const DROP_BOLD: Msg = msg("Drop package.zip");
pub const DROP_LINK: Msg = msg("choose a file");
pub const NOT_A_PACKAGE: Msg = msg("That zip isn\u{2019}t a Discord data package. It should have a Messages folder in it.");
pub const NO_DMS: Msg = msg("There are no DMs with messages in that package. Was Messages ticked when you asked for it?");

pub const PICK_TITLE: Msg = msg("Which chat is this?");
pub fn pick_hint(n: usize) -> String {
    trn!(n, "Your package has {count} DM. The one you talk most in is first.", "Your package has {count} DMs. The one you talk most in is first.", count = fmt_count(n as u64))
}
pub const SEARCH_PLACEHOLDER: Msg = msg("Search by Discord name");

pub fn filter<'a>(dms: &'a [Dm], query: &str) -> Vec<&'a Dm> {
    let q = query.trim().to_lowercase();
    dms.iter().filter(|d| d.name.to_lowercase().contains(&q)).collect()
}

pub fn dm_line(d: &Dm) -> String {
    trf!(
        "{messages} messages from you \u{b7} {files} files \u{b7} {first} to {last}",
        messages = fmt_count(d.messages),
        files = fmt_count(d.files),
        first = year(d.first_at),
        last = year(d.last_at)
    )
}

pub fn confirm_title(peer: &str) -> String {
    trf!("Import into your chat with {peer}", peer)
}

pub fn expired(links_until: Option<i64>, now_ms: i64) -> bool {
    links_until.is_some_and(|at| at < now_ms)
}

pub fn facts(plan: &Plan, now_ms: i64, dates: &dyn Dates) -> Vec<(&'static str, String, bool)> {
    let mut out = vec![
        (tr("From"), trf!("{name} on Discord", name = plan.dm.name), false),
        (
            tr("Your messages"),
            trf!("{messages}, from {date}", messages = fmt_count(plan.dm.messages), date = dates.day_month_year(plan.dm.first_at)),
            false,
        ),
        (tr("Files"), fmt_count(plan.dm.files), false),
    ];
    if let Some(at) = plan.links_until {
        out.push((tr("Discord\u{2019}s file links work until"), dates.when(at), expired(Some(at), now_ms)));
    }
    out
}

pub const EXPIRED_HINT: Msg = msg("Those links already stopped working, so only your messages come over. Request a new package to get the files.");

pub fn only_your_side(peer: &str) -> String {
    trf!(
        "Only your side is in your package. {peer} sees yours come in, tagged Discord, and can add theirs from their own package. Until they do, you\u{2019}ll see your messages only.", peer
    )
}

pub const FILES_HINT: Msg = msg("Files download to this computer first, a few at a time, so they\u{2019}re safe before the links stop working. Then they go up to the server encrypted, as fast as your upload allows. You can pause and pick up later.");

pub fn start_label(expired: bool) -> &'static str {
    if expired { tr("Import messages") } else { tr("Start import") }
}

pub fn done_side(theirs: Option<u64>) -> &'static str {
    if theirs.is_none() { tr("your side") } else { tr("both sides") }
}

pub fn done_counts(mine: u64, theirs: Option<u64>, peer: &str) -> String {
    match theirs {
        None => trf!("{mine} from you", mine = fmt_count(mine)),
        Some(t) => trf!("{mine} from you, {theirs} from {name}", mine = fmt_count(mine), theirs = fmt_count(t), name = peer),
    }
}

pub fn too_large_line(n: u64) -> String {
    trn!(n, "{count} file was too big for this server, and their messages say so.", "{count} files were too big for this server, and their messages say so.", count = fmt_count(n))
}

pub fn done_span(files: u64, first_at: i64, last_at: i64, dates: &dyn Dates) -> String {
    trn!(files, "{count} file \u{b7} {first} to {last}", "{count} files \u{b7} {first} to {last}", count = fmt_count(files), first = dates.month_year(first_at), last = dates.month_year(last_at))
}

pub fn stopped_text(name: &str, done: u64, total: u64) -> String {
    trf!(
        "{done} of {total} messages from {name} are in. Drop the same package again to carry on. Anything already here is skipped, and files that finished downloading aren\u{2019}t fetched twice.",
        done = fmt_count(done),
        total = fmt_count(total),
        name
    )
}

pub fn asked_title(by: &str) -> String {
    trf!("{name} is bringing your Discord chat over", name = by)
}

pub const ASKED_TEXT: Msg = msg("Their messages from Discord are coming in. Yours aren\u{2019}t in their package, so add them from your own Discord data.");

pub fn missing_title(left: u64) -> String {
    trn!(left, "{count} file couldn\u{2019}t be downloaded", "{count} files couldn\u{2019}t be downloaded", count = fmt_count(left))
}

pub fn why_missing(links_until: Option<i64>, now_ms: i64, desktop: bool, dates: &dyn Dates) -> String {
    match links_until {
        Some(at) if at < now_ms => trf!("The links stopped working {when}.", when = dates.when(at)),
        _ if desktop => tr("Discord didn\u{2019}t hand them over.").into(),
        _ => tr("A browser can only download pictures, videos and text from Discord, so PDFs, zips and similar need the Gryt desktop app.").into(),
    }
}

pub fn missing_text(links_until: Option<i64>, imported: u64, now_ms: i64, desktop: bool, dates: &dyn Dates) -> String {
    format!(
        "{} {}",
        why_missing(links_until, now_ms, desktop, dates),
        trn!(imported, "All messages are in, and {count} file is too.", "All messages are in, and {count} files are too.", count = fmt_count(imported))
    )
}

pub fn missing_steps() -> Vec<Rich> {
    vec![
        spans!("Request your data from Discord again, with {messages} ticked.", messages = tr("Messages")),
        spans!("Drop the new .zip in here the day the email comes."),
        spans!("Gryt fetches only the missing files."),
    ]
}

pub fn running_title(paused: bool) -> &'static str {
    if paused { tr("Import paused") } else { tr("Importing from Discord") }
}

pub fn bar_count(c: Count) -> String {
    trf!("{done} of {total}", done = fmt_count(c.done), total = fmt_count(c.total))
}

pub fn speed_line(bytes_per_second: f64, finishes_at: Option<i64>, links_until: Option<i64>, dates: &dyn Dates) -> String {
    let mut s = format!("{}/s.", format_file_size(bytes_per_second.round() as u64));
    if let Some(at) = finishes_at {
        let time = dates.time(at);
        s.push(' ');
        s.push_str(&links_until.map_or_else(|| trf!("Finishes around {time}.", time), |l| trf!("Finishes around {time}, links work until {when}.", time, when = dates.when(l))));
    }
    s
}

pub const LIMITED: Msg = msg("Waiting on this server\u{2019}s upload limit. It carries on by itself.");

pub fn only_yours_running(peer: &str) -> String {
    trf!("This is only your side. {peer} can add theirs any time, and this doesn\u{2019}t wait for them.", peer)
}

pub const RECEIPT_TITLE: Msg = msg("Discord import finished");

pub fn receipt_summary(left_out: usize) -> String {
    if left_out == 0 {
        tr("Everything came over.").into()
    } else {
        trn!(
            left_out,
            "{count} file didn\u{2019}t come over. All your messages did, and those messages say a file is missing.",
            "{count} files didn\u{2019}t come over. All your messages did, and those messages say a file is missing.",
            count = fmt_count(left_out as u64)
        )
    }
}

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
        trf!(
            "Raise this server\u{2019}s upload limit to at least {mb} MB in Server settings, then try again.",
            mb = fmt_count(need)
        )
    } else {
        trf!(
            "Ask whoever runs this server to raise the upload limit to at least {mb} MB, then try again.",
            mb = fmt_count(need)
        )
    }
}

pub const TOO_BIG_HEADING: Msg = msg("Too big for this server");
pub const GONE_HEADING: Msg = msg("Couldn\u{2019}t be downloaded");
pub const GONE_HINT: Msg = msg("Discord didn\u{2019}t hand these over. In a browser, PDFs, zips and similar need the Gryt desktop app. Otherwise, a newer package from Discord can have working links.");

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
        let f = facts(&plan, NOV_9_2026_1405 + 1, &Utc);
        assert_eq!(f.len(), 4);
        assert!(f[3].2);
        assert!(!facts(&plan, 0, &Utc)[3].2);
        assert_eq!(start_label(expired(plan.links_until, NOV_9_2026_1405 + 1)), "Import messages");
        assert_eq!(facts(&Plan { links_until: None, ..plan }, 0, &Utc).len(), 3);
    }

    #[test]
    fn why_files_went_missing() {
        assert_eq!(why_missing(Some(0), 1, true, &Utc), format!("The links stopped working {}.", fmt_when(0)));
        assert_eq!(why_missing(None, 1, true, &Utc), "Discord didn\u{2019}t hand them over.");
        assert!(why_missing(Some(10), 1, false, &Utc).starts_with("A browser"));
        assert_eq!(missing_title(1), "1 file couldn\u{2019}t be downloaded");
    }

    #[test]
    fn the_speed_line_names_the_deadline_only_when_known() {
        assert_eq!(speed_line(1536.0, None, None, &Utc), "1.5 KB/s.");
        assert_eq!(
            speed_line(2048.0, Some(NOV_9_2026_1405), Some(NOV_9_2026_1405), &Utc),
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
