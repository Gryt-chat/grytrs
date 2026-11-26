//! `console.log(new Date().toISOString(), ...)`, as `index.ts` logs. Nothing secret goes in.

/// `Date.prototype.toISOString`.
pub fn iso(ms: i64) -> String {
    let t = ms.rem_euclid(86_400_000);
    format!("{}T{:02}:{:02}:{:02}.{:03}Z", crate::store::day(ms), t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000)
}

pub fn info(msg: &str) {
    println!("{} {msg}", iso(crate::now_ms()));
}

pub fn warn(msg: &str) {
    eprintln!("{} {msg}", iso(crate::now_ms()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso_matches_js() {
        assert_eq!(super::iso(1_764_115_200_123), "2025-11-26T00:00:00.123Z");
    }
}
