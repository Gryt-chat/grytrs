//! `@gryt/core`'s `termsAgreement`: the terms a device agrees to before its
//! first message leaves it, and what `TermsPrompt` says.

pub const TERMS_URL: &str = "https://gryt.chat/terms";
pub const GUIDELINES_URL: &str = "https://gryt.chat/community-guidelines";
/// The newer of the two pages' "Last updated" dates. Moving it asks again.
pub const TERMS_VERSION: &str = "2026-09-03";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agreement {
    pub version: String,
    pub agreed_at: String,
}

fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

/// `parseAgreement`: what storage held, or `None` when it isn't one.
pub fn parse_agreement(raw: &str) -> Option<Agreement> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let version = v.get("version")?.as_str()?;
    let agreed_at = v.get("agreedAt")?.as_str()?;
    is_day(version).then(|| Agreement { version: version.into(), agreed_at: agreed_at.into() })
}

/// Newer terms cover older ones, so a downgrade doesn't ask twice.
pub fn covers(agreement: Option<&Agreement>, version: &str) -> bool {
    agreement.is_some_and(|a| a.version.as_str() >= version)
}

/// `agreementAt`, as storage keeps it. `iso` is `toISOString()`.
pub fn agreement_json(iso: &str) -> String {
    serde_json::json!({ "version": TERMS_VERSION, "agreedAt": iso }).to_string()
}

pub const TITLE: &str = "Before you post";
/// The first paragraph around its two links.
pub const AGREE_PARTS: [&str; 3] = ["Please agree to the ", " and the ", "."];
pub const TERMS_LINK: &str = "Terms of Use";
pub const GUIDELINES_LINK: &str = "Community Guidelines";
pub const ABUSE: &str = "Abusive content and abusive people aren\u{2019}t tolerated. You can report both, and block anyone who bothers you.";
pub const NOT_NOW: &str = "Not now";
pub const AGREE: &str = "Agree";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dated_agreement_counts() {
        assert_eq!(parse_agreement("nope"), None);
        assert_eq!(parse_agreement(r#"{"version":"soon","agreedAt":"x"}"#), None);
        let a = parse_agreement(r#"{"version":"2026-09-03","agreedAt":"2026-11-09T12:00:00.000Z"}"#);
        assert!(covers(a.as_ref(), TERMS_VERSION));
        let old = parse_agreement(r#"{"version":"2026-01-01","agreedAt":"x"}"#);
        assert!(!covers(old.as_ref(), TERMS_VERSION));
        assert!(!covers(None, TERMS_VERSION));
    }

    #[test]
    fn what_is_written_reads_back() {
        let a = parse_agreement(&agreement_json("2026-11-09T12:00:00.000Z"));
        assert!(covers(a.as_ref(), TERMS_VERSION));
    }
}
