//! `storage/storageApi.ts`: what the server says about the space its files take.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct File {
    pub file_id: String,
    #[serde(default)]
    pub original_name: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub uploader_nickname: Option<String>,
    #[serde(default)]
    pub uploader_avatar_file_id: Option<String>,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub thread_title: Option<String>,
    #[serde(default)]
    pub channel_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Channel {
    pub conversation_id: String,
    #[serde(default)]
    pub channel_name: Option<String>,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
}

/// `storage:overview`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Overview {
    #[serde(default)]
    pub used: u64,
    #[serde(rename = "byKind", default)]
    pub by_kind: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub limit: Option<u64>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub files: Vec<File>,
}

/// `Meter`'s tone for how full something is: warning from 75%, danger from 90%.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Warning,
    Danger,
}

pub fn tone(pct: f32) -> Tone {
    if pct >= 90.0 {
        Tone::Danger
    } else if pct >= 75.0 {
        Tone::Warning
    } else {
        Tone::Primary
    }
}

/// How full, out of 100. No limit, or nothing counted, is an empty bar.
pub fn percent(used: Option<u64>, limit: Option<u64>) -> f32 {
    match (used, limit) {
        (Some(u), Some(l)) if l > 0 => (u as f32 / l as f32 * 100.0).min(100.0),
        _ => 0.0,
    }
}

pub const SPACE_USED: &str = "Space used";
pub const FREE_UP: &str = "Free up space";
pub const BIGGEST_CHANNELS: &str = "Biggest channels";
pub const BIGGEST_FILES: &str = "Biggest files";
pub const NO_FILES: &str = "No files posted yet.";
pub const DIRECT_MESSAGES: &str = "Direct messages";
pub const TIMEOUT: &str = "The server didn't answer. Try again.";
/// A server from before `storage:overview` never answers, which is the usual reason it times out.
pub const TOO_OLD: &str = "This server doesn't show its storage yet. It needs an update first.";
pub const REFUSED: &str = "The server refused that.";

pub const FREE_DESCRIPTION: &str = "Delete files by age, size or channel. Their messages stay.";
pub const OLDER_THAN: &str = "Older than";
pub const BIGGER_THAN: &str = "Bigger than";
pub const IN: &str = "In";
pub const ALL_CHANNELS: &str = "All channels";
pub const COUNTING: &str = "Counting\u{2026}";
pub const GONE_FOR_EVERYONE: &str = "Deleted files are gone for everyone.";
pub const STILL_COUNTING: &str = "Still counting the files. Try again in a second.";
pub const NONE_MATCH: &str = "No files match these filters. Try a shorter time or a smaller size.";

/// `AGES`, in days. 0 is any.
pub const AGES: &[(&str, u64)] = &[("Any age", 0), ("1 month", 30), ("6 months", 182), ("1 year", 365)];
/// `SIZES`, in bytes. 0 is any.
pub const SIZES: &[(&str, u64)] = &[("Any size", 0), ("10 MB", 10 << 20), ("50 MB", 50 << 20), ("200 MB", 200 << 20)];
pub const DEFAULT_AGE: u64 = 182;
pub const DEFAULT_SIZE: u64 = 50 << 20;

/// `KIND_LABELS`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "uploads" => "Files in messages",
        "avatars" => "Avatars",
        "banners" => "Banners",
        "emojis" => "Emoji",
        _ => "Other",
    }
}

/// The kinds with anything in them, biggest first.
pub fn kinds(o: &Overview) -> Vec<(&str, u64)> {
    let mut out: Vec<(&str, u64)> = o.by_kind.iter().filter(|(_, b)| **b > 0).map(|(k, b)| (k.as_str(), *b)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

pub fn channel_label(c: &Channel) -> String {
    c.channel_name.as_ref().map_or_else(|| DIRECT_MESSAGES.to_string(), |n| format!("#{n}"))
}

/// `storage:purge`'s payload. A zero or "all" leaves that filter out.
pub fn purge_payload(days: u64, min_bytes: u64, conversation: Option<&str>, dry_run: bool) -> serde_json::Value {
    let mut v = serde_json::json!({ "dryRun": dry_run });
    if days > 0 {
        v["olderThanDays"] = days.into();
    }
    if min_bytes > 0 {
        v["minBytes"] = min_bytes.into();
    }
    if let Some(c) = conversation {
        v["conversationId"] = c.into();
    }
    v
}

/// `storage:purge`'s answer, for a count or a delete.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
pub struct Purged {
    #[serde(rename = "dryRun", default)]
    pub dry_run: bool,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub bytes: u64,
}

fn files(n: u64) -> &'static str {
    if n == 1 { "file" } else { "files" }
}

pub fn delete_label(count: Option<u64>) -> String {
    count.map_or_else(|| "Delete".into(), |n| format!("Delete {n} {}", files(n)))
}

pub fn after_line(used: u64, freed: u64) -> String {
    let size = crate::discord_import::format_file_size;
    format!("{} used now, {} after.", size(used), size(used.saturating_sub(freed)))
}

pub fn purged_toast(p: &Purged) -> String {
    format!("Deleted {} files, {} freed", p.count, crate::discord_import::format_file_size(p.bytes))
}

pub const FILES: &str = "Files";
pub const SEARCH: &str = "Search files";
pub const NO_MATCH: &str = "No files match.";
pub const SHOW_MORE: &str = "Show more";
pub const DESELECT_ALL: &str = "Deselect all";
pub const SELECT_SHOWN: &str = "Select all shown";
pub const SEE_ALL: &str = "See all files";
pub const REVIEW: &str = "Review";
pub const PREVIEW: &str = "Preview";
pub const GO_TO: &str = "Go to message";
pub const DELETE: &str = "Delete";
pub const PAGE: u64 = 50;
/// `storage:delete` takes this many ids at a time.
pub const DELETE_CHUNK: usize = 500;
/// `Select`'s options: label and the `kind` sent, `None` for all.
pub const KINDS: &[(&str, Option<&str>)] = &[("All types", None), ("Videos", Some("video")), ("Images", Some("image")), ("Other files", Some("other"))];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Size,
    Date,
    Name,
    Uploader,
}

impl Sort {
    pub fn value(self) -> &'static str {
        match self {
            Sort::Size => "size",
            Sort::Date => "date",
            Sort::Name => "name",
            Sort::Uploader => "uploader",
        }
    }

    /// A new column starts ascending for words and descending for numbers.
    pub fn starts_ascending(self) -> bool {
        matches!(self, Sort::Name | Sort::Uploader)
    }
}

/// `storage:files`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct FilesPage {
    #[serde(default)]
    pub items: Vec<File>,
    #[serde(default)]
    pub total: u64,
    #[serde(rename = "totalBytes", default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub offset: u64,
}

/// `storage:deleted`.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
pub struct Deleted {
    #[serde(default)]
    pub deleted: u64,
    #[serde(default)]
    pub bytes: u64,
}

pub fn files_payload(conversation: Option<&str>, kind: Option<&str>, q: &str, sort: Sort, ascending: bool, offset: u64) -> serde_json::Value {
    let mut v = serde_json::json!({ "sort": sort.value(), "dir": if ascending { "asc" } else { "desc" }, "offset": offset, "limit": PAGE });
    if let Some(c) = conversation {
        v["conversationId"] = c.into();
    }
    if let Some(k) = kind {
        v["kind"] = k.into();
    }
    if !q.is_empty() {
        v["q"] = q.into();
    }
    v
}

pub fn is_media(f: &File) -> bool {
    f.mime.as_deref().is_some_and(|m| m.starts_with("image/") || m.starts_with("video/"))
}

/// `toLocaleDateString(undefined, { day, month: "short", year })`, in en-US's order.
pub fn date(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    crate::protocol::iso_to_ms(iso).map_or_else(String::new, |ms| {
        let (y, m, d) = crate::discord_import::ymd(ms);
        format!("{} {d}, {y}", MONTHS[m - 1])
    })
}

pub fn files_line(label: Option<&str>, page: &FilesPage) -> String {
    let prefix = label.map(|l| format!("{l} \u{b7} ")).unwrap_or_default();
    format!("{prefix}{} files \u{b7} {}", page.total, crate::discord_import::format_file_size(page.total_bytes))
}

pub fn selected_line(n: usize, bytes: u64) -> String {
    format!("{n} selected \u{b7} {}", crate::discord_import::format_file_size(bytes))
}

pub fn delete_many(n: usize) -> String {
    format!("Delete {n} {}", files(n as u64))
}

pub fn confirm_one_title(f: &File) -> String {
    format!("Delete {}?", f.original_name.as_deref().unwrap_or("this file"))
}

pub fn confirm_one(f: &File) -> String {
    format!(
        "{}, posted by {}. It's gone for everyone, and the message shows it as deleted.",
        crate::discord_import::format_file_size(f.size),
        f.uploader_nickname.as_deref().unwrap_or("someone")
    )
}

pub fn confirm_many_title(n: usize) -> String {
    format!("Delete {n} files?")
}

pub fn confirm_many(bytes: u64) -> String {
    format!("{}. They're gone for everyone, and their messages show them as deleted.", crate::discord_import::format_file_size(bytes))
}

pub fn deleted_toast(d: &Deleted) -> String {
    format!("Deleted {} {}, {} freed", d.deleted, files(d.deleted), crate::discord_import::format_file_size(d.bytes))
}

/// `CLOUD_CONSOLE_URL`.
pub const CLOUD_CONSOLE: &str = "https://cloud.gryt.chat";
pub const UPGRADE: &str = "Upgrade";

/// An upload refused with `storage_full`: what's used and the limit. No limit, no banner.
pub fn full(body: &[u8]) -> Option<(u64, u64)> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    (v.get("error")?.as_str()? == "storage_full").then_some(())?;
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).map(|f| f as u64);
    Some((n("used").unwrap_or(0), n("limit").filter(|l| *l > 0)?))
}

pub fn out_of_space(server: &str) -> String {
    format!("{server} is out of space")
}

/// `gb`: whole gigabytes, used capped at the limit.
pub fn full_line(used: u64, limit: u64) -> String {
    let gb = |b: u64| (b as f64 / (1u64 << 30) as f64).round() as u64;
    format!("{} / {} GB", gb(used.min(limit)), gb(limit))
}

pub fn upgrade_url(host: &str) -> String {
    let enc: String = host.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{CLOUD_CONSOLE}/servers/{enc}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_server_sends() {
        let v = serde_json::json!({ "used": 2048, "byKind": { "uploads": 2000, "avatars": 48 }, "limit": null,
            "channels": [{ "conversation_id": "c1", "channel_name": "general", "files": 2, "bytes": 2000 }],
            "files": [{ "file_id": "f1", "original_name": "a.png", "mime": "image/png", "size": 2000, "created_at": "2026-11-01T00:00:00Z",
                "uploader": "u1", "uploader_nickname": "Kari", "uploader_avatar_file_id": null, "conversation_id": "c1", "message_id": "m1",
                "thread_id": null, "thread_title": null, "channel_name": "general" }] });
        let o: Overview = serde_json::from_value(v).unwrap();
        assert_eq!((o.used, o.limit, o.by_kind["uploads"]), (2048, None, 2000));
        assert_eq!(o.channels[0].channel_name.as_deref(), Some("general"));
        assert_eq!(o.files[0].uploader_nickname.as_deref(), Some("Kari"));
    }

    #[test]
    fn meter_tone_and_percent() {
        assert_eq!(tone(74.9), Tone::Primary);
        assert_eq!(tone(75.0), Tone::Warning);
        assert_eq!(tone(90.0), Tone::Danger);
        assert_eq!(percent(Some(50), Some(200)), 25.0);
        assert_eq!(percent(Some(500), Some(200)), 100.0);
        assert_eq!(percent(None, Some(200)), 0.0);
        assert_eq!(percent(Some(5), None), 0.0);
    }

    #[test]
    fn purge_leaves_out_any() {
        assert_eq!(purge_payload(0, 0, None, true), serde_json::json!({ "dryRun": true }));
        assert_eq!(
            purge_payload(182, 50 << 20, Some("c1"), false),
            serde_json::json!({ "dryRun": false, "olderThanDays": 182, "minBytes": 52428800, "conversationId": "c1" })
        );
    }

    #[test]
    fn kinds_biggest_first_and_labels() {
        let o = Overview { by_kind: [("uploads".into(), 5), ("avatars".into(), 9), ("emojis".into(), 0)].into(), ..Default::default() };
        assert_eq!(kinds(&o), vec![("avatars", 9), ("uploads", 5)]);
        assert_eq!(kind_label("banners"), "Banners");
        assert_eq!(kind_label("x"), "Other");
        assert_eq!(delete_label(Some(1)), "Delete 1 file");
        assert_eq!(delete_label(None), "Delete");
        assert_eq!(after_line(2048, 4096), "2.0 KB used now, 0 B after.");
    }

    #[test]
    fn files_payload_and_lines() {
        assert_eq!(
            files_payload(None, None, "", Sort::Size, false, 0),
            serde_json::json!({ "sort": "size", "dir": "desc", "offset": 0, "limit": 50 })
        );
        let v = files_payload(Some("c1"), Some("image"), "cat", Sort::Name, true, 50);
        assert_eq!((v["conversationId"].as_str(), v["kind"].as_str(), v["q"].as_str(), v["dir"].as_str()), (Some("c1"), Some("image"), Some("cat"), Some("asc")));
        assert_eq!(date("2026-11-01T10:00:00.000Z"), "Nov 1, 2026");
        let page = FilesPage { total: 3, total_bytes: 2048, ..Default::default() };
        assert_eq!(files_line(Some("#general"), &page), "#general \u{b7} 3 files \u{b7} 2.0 KB");
        assert_eq!(deleted_toast(&Deleted { deleted: 1, bytes: 1024 }), "Deleted 1 file, 1.0 KB freed");
        assert!(Sort::Uploader.starts_ascending() && !Sort::Date.starts_ascending());
    }

    #[test]
    fn storage_full_banner() {
        assert_eq!(full(br#"{"error":"storage_full","used":5368709120,"limit":5368709120}"#), Some((5 << 30, 5 << 30)));
        assert_eq!(full(br#"{"error":"storage_full","used":1}"#), None);
        assert_eq!(full(br#"{"error":"too_big"}"#), None);
        assert_eq!(full_line(6 << 30, 5 << 30), "5 / 5 GB");
        assert_eq!(upgrade_url("a.example:443"), "https://cloud.gryt.chat/servers/a.example%3A443");
    }
}
