//! Gryt's own `describeRenames`, run under node with the clock fixed, against `member_facts.rs`.

use gryt_core::member_facts::describe_renames;
use serde_json::Value;

/// en-US's `{ year, month: "short", day }` in UTC, which is what the fixtures were made in.
fn date(ms: i64) -> String {
    let (y, m, d) = gryt_core::discord_import::ymd(ms);
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1];
    format!("{month} {d}, {y}")
}

#[test]
fn renames_read_as_gryts_do() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("renames_fixtures.json")).unwrap();
    assert_eq!(rows.len(), 19);
    for row in rows {
        let got = describe_renames(row["count"].as_i64(), row["at"].as_str(), row["now"].as_i64().unwrap(), &date);
        assert_eq!(got.as_deref(), row["out"].as_str(), "{row}");
    }
}
