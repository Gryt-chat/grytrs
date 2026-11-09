//! `lib/confirmPhrase.ts`: the typed half of a confirmation.

/// Whether what somebody typed unlocks the button. An empty phrase means the
/// dialog wasn't asking, which is not an empty answer satisfying one.
pub fn phrase_matches(typed: &str, phrase: Option<&str>) -> bool {
    match phrase.map(str::trim) {
        None | Some("") => true,
        Some(p) => typed.trim().to_lowercase() == p.to_lowercase(),
    }
}

/// `Type ${confirmPhrase} to confirm`, when the caller gives no label.
pub fn default_label(phrase: &str) -> String {
    format!("Type {phrase} to confirm")
}

#[cfg(test)]
mod tests {
    use super::phrase_matches;

    #[test]
    fn trims_and_ignores_case() {
        assert!(phrase_matches("  kari ", Some("Kari")));
        assert!(!phrase_matches("Kar", Some("Kari")));
    }

    #[test]
    fn no_phrase_asks_nothing() {
        assert!(phrase_matches("", None));
        assert!(phrase_matches("", Some("   ")));
    }
}
