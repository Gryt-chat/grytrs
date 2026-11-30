use crate::card_builtins::random_card_style;
use crate::card_pattern::random;
use crate::card_style::{card_profile_of, CardProfile, CardStyle};
use serde_json::Value;

fn hash(text: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for unit in text.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

pub fn generated_card_style(name: &str) -> CardStyle {
    // JS `trim`'s set: it takes the byte order mark and leaves U+0085, the reverse of Rust's.
    let key = name.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}').to_lowercase();
    random_card_style(&mut random(hash(&key)))
}

pub fn card_profile_for(member: &Value, name: &str) -> CardProfile {
    let mut profile = card_profile_of(member);
    let unset = member.get("cardStyle").map_or(true, Value::is_null);
    if unset && !name.is_empty() {
        profile.card_style = generated_card_style(name);
    }
    profile
}
