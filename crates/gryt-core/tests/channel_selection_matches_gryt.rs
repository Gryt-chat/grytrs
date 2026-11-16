//! `channel_selection_fixtures.jsonl` is what the client's own `selectChannel`
//! gives over every mix of current pick, host, channel list and saved channel.

use gryt_core::channel_selection::{select_channel, ChannelSelection, Selectable};
use serde_json::Value;

fn text(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

#[test]
fn selection_matches_gryt() {
    let mut checked = 0;
    for line in include_str!("channel_selection_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let current = ChannelSelection { host: text(&f["current"]["host"]), channel_id: text(&f["current"]["channelId"]) };
        let list: Option<Vec<Selectable>> = f["channels"].as_array().map(|a| {
            a.iter().map(|c| Selectable { id: c["id"].as_str().unwrap(), kind: c["type"].as_str().unwrap() }).collect()
        });
        let got = select_channel(&current, f["host"].as_str(), list.as_deref(), f["saved"].as_str());
        let want = ChannelSelection { host: text(&f["out"]["host"]), channel_id: text(&f["out"]["channelId"]) };
        assert_eq!(got, want, "{line}");
        checked += 1;
    }
    assert_eq!(checked, 630);
}
