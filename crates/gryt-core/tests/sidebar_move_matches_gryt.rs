//! `sidebar_move_fixtures.jsonl` is Gryt's own Move up and Move down while rows are hidden:
//! `moveAmongDrawn`, `restoreHiddenRows` and `buildReorderPayload`, as `ChannelList`'s
//! `moveItem` runs them, over 120 seeded sidebars.

use gryt_core::sidebar::{flatten, folder_of, move_among_drawn, reorder_payload, restore_hidden_rows, Item};
use serde_json::Value;

#[test]
fn moving_past_hidden_rows_matches_gryt() {
    let mut checked = 0;
    for line in include_str!("sidebar_move_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let items: Vec<Item> = serde_json::from_value(f["items"].clone()).unwrap();
        let strings = |v: &Value| v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let (hidden, collapsed) = (strings(&f["hidden"]), strings(&f["collapsed"]));
        let moved = f["moved"].as_str().unwrap();
        let shown: Vec<Item> = items.iter().filter(|i| !hidden.contains(&i.id)).cloned().collect();
        let drawn = flatten(&shown, &collapsed, false);
        let got = move_among_drawn(&drawn, moved, f["up"].as_bool().unwrap()).map(|order| {
            let before: Vec<Item> = flatten(&items, &collapsed, false).into_iter().map(|r| r.item).collect();
            let full = restore_hidden_rows(&order, &before, &hidden, moved);
            reorder_payload(&full, &items, moved, folder_of(&items, moved).as_deref())
                .into_iter()
                .map(|e| serde_json::json!({ "itemId": e.item_id, "parentItemId": e.parent_item_id }))
                .collect::<Vec<_>>()
        });
        let want = f["payload"].as_array().cloned();
        assert_eq!(got, want, "{line}");
        checked += 1;
    }
    assert_eq!(checked, 1492);
}
