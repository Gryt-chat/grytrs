use gryt_core::key_book::{look, KeyBookEntry};
use serde_json::{json, Value};

fn main() {
    let f: Value = serde_json::from_str(include_str!("../tests/key_book_fixtures.json")).unwrap();
    let cases = f["looks"].as_array().unwrap();
    for (a, b) in cases.iter().zip(cases.iter().skip(1)) {
        let mine = a["mine"].as_str().unwrap();
        let first: Vec<KeyBookEntry> = serde_json::from_value(a["book"].clone()).unwrap();
        let next: Vec<KeyBookEntry> = serde_json::from_value(b["book"].clone()).unwrap();
        let store = look(&first, mine, None).unwrap().store;
        let day = look(&next, mine, Some(&store)).unwrap().day;
        println!("{}", json!({ "book": next, "mine": mine, "store": store, "day": day }));
    }
}
