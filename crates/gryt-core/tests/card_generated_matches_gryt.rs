//! `card_generated_fixtures.jsonl` is what the client's own `generatedCard.ts`
//! gives, run in Gryt's dev Electron through a dynamic import over CDP.

use gryt_core::card_generated::{card_profile_for, generated_card_style};
use gryt_core::card_style::{normalize, same};
use serde_json::{json, Value};

#[test]
fn generated_cards_match_gryt() {
    let mut n = 0;
    for line in include_str!("card_generated_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let name = f["name"].as_str().unwrap();
        assert!(same(&generated_card_style(name), &normalize(&f["style"])), "style for {name:?}");
        // The fixture passed `cardStyle: null` when the name's length divides by 3, else left it out.
        let member = if name.encode_utf16().count() % 3 == 0 { json!({ "cardStyle": null }) } else { json!({}) };
        assert!(same(&card_profile_for(&member, name).card_style, &normalize(&f["profile"])), "profile for {name:?}");
        n += 1;
    }
    assert_eq!(n, 198);
}
