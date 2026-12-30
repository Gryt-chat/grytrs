use crate::trf;

pub fn phrase_matches(typed: &str, phrase: Option<&str>) -> bool {
    match phrase.map(str::trim) {
        None | Some("") => true,
        Some(p) => typed.trim().to_lowercase() == p.to_lowercase(),
    }
}

pub fn default_label(phrase: &str) -> String {
    trf!("Type {phrase} to confirm", phrase)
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
