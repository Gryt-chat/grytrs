use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static DEBUG: AtomicBool = AtomicBool::new(false);
const HIGH_MEMORY_MB: u64 = 500;

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(file!(), line!(), format_args!($($t)*)) };
}

#[macro_export]
macro_rules! debug_log {
    ($($t:tt)*) => { if $crate::log::debug() { $crate::log!($($t)*) } };
}

pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

pub fn debug() -> bool {
    DEBUG.load(Ordering::Relaxed)
}

fn prefix(secs: i64, file: &str, line: u32) -> String {
    let t = crate::http::rfc3339(secs);
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
    format!("{} {} {file}:{line}: ", t[..10].replace('-', "/"), &t[11..19])
}

pub fn line(file: &str, line: u32, msg: std::fmt::Arguments) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    eprintln!("{}{msg}", prefix(secs, file, line));
}

fn resident_mb(status: &str) -> Option<u64> {
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?;
    Some(kb / 1024)
}

// Resident memory from /proc, since Rust has no heap counter like Go's; nothing is read where /proc is missing.
pub fn watch_memory() {
    tokio::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.tick().await;
        loop {
            tick.tick().await;
            match std::fs::read_to_string("/proc/self/status").ok().as_deref().and_then(resident_mb) {
                Some(mb) if mb > HIGH_MEMORY_MB => crate::log!("⚠️ High memory usage detected: {mb} MB"),
                Some(_) => {}
                None => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_start_like_go_log_with_utc_time_and_the_short_file() {
        assert_eq!(prefix(1_797_637_792, "crates/gryt-sfu/src/rooms.rs", 42), "2026/12/18 23:49:52 rooms.rs:42: ");
        assert_eq!(prefix(0, r"crates\gryt-sfu\src\main.rs", 7), "1970/01/01 00:00:00 main.rs:7: ");
    }

    #[test]
    fn resident_memory_comes_from_vm_rss() {
        assert_eq!(resident_mb("Name:\tgryt-sfu\nVmPeak:\t 900000 kB\nVmRSS:\t  614400 kB\n"), Some(600));
        assert_eq!(resident_mb("Name:\tgryt-sfu\n"), None);
    }
}
