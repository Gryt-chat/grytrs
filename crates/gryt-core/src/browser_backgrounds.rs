use serde_json::Value;

use crate::links::PalettePoint;

#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    pub id: String,
    pub file_id: String,
    pub name: String,
    pub group: String,
    pub palette: Vec<PalettePoint>,
}

// An empty list means the server has none of its own, so the app shows the ones it ships with.
pub fn parse(v: &Value) -> Vec<Background> {
    let Some(items) = v.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|b| {
            let s = |k: &str| b.get(k).and_then(Value::as_str).map(String::from);
            Some(Background {
                id: s("id")?,
                file_id: s("fileId")?,
                name: s("name").unwrap_or_default(),
                group: s("group").unwrap_or_default(),
                palette: b.get("palette").map(|p| crate::links::read_palette_up_to(p, crate::channel_poster::PALETTE_MAX)).unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_background_needs_an_id_and_a_file() {
        let got = super::parse(&json!([
            { "id": "a", "fileId": "f", "name": "Mushroom Walk", "group": "Autumn", "palette": [{ "x": 0.5, "y": 0.5, "color": "#a1b2c3" }] },
            { "id": "b", "name": "no file" },
            { "id": "c", "fileId": "g", "palette": null },
        ]));
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].name.as_str(), got[0].group.as_str(), got[0].palette.len()), ("Mushroom Walk", "Autumn", 1));
        assert_eq!((got[1].name.as_str(), got[1].palette.len()), ("", 0));
        assert!(super::parse(&json!({})).is_empty());
    }
}
