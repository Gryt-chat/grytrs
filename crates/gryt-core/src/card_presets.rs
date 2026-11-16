//! `cardPresets.ts`: cards you saved, kept on this device with their banners, newest first.
//! Nothing here goes to a server. The banners themselves are files the app keeps; this holds
//! their names.

use serde_json::{json, Map, Value};

use crate::card_style::{for_wire, normalize, CardStyle};

pub const PRESET_MAX: usize = 12;
pub const USED_BEFORE: &str = "Used before";
pub const USE_AGAIN: &str = "Use this card again";
pub const USE_AGAIN_BANNER: &str = "Use this card and its banner again";
pub const FORGET: &str = "Forget this card";

/// A preset's id, or a kept banner's file name.
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBanner {
    pub file: String,
    pub mime: String,
}

/// `banner` is None when the preset predates banners being kept, and Some(None) for no banner.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub id: String,
    pub style: CardStyle,
    pub banner: Option<Option<StoredBanner>>,
    pub saved_at: i64,
}

/// The list, and the banner on your card now, so a Save that didn't touch it keeps it too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presets {
    pub list: Vec<Preset>,
    pub current: Option<Option<StoredBanner>>,
}

fn wire(style: &CardStyle) -> String {
    for_wire(style).map(|v| v.to_string()).unwrap_or_default()
}

/// `sameBanner`, with `same` comparing two kept files.
fn same_banner(a: &Option<StoredBanner>, b: &Option<Option<StoredBanner>>, same: &dyn Fn(&StoredBanner, &StoredBanner) -> bool) -> bool {
    match (a, b) {
        (Some(a), Some(Some(b))) => a.mime == b.mime && same(a, b),
        (None, Some(None)) => true,
        _ => false,
    }
}

impl Presets {
    /// `saveCardPreset`. `banner` is what the Save sent: None untouched, Some(None) removed.
    /// The plain card with no banner isn't kept.
    pub fn save(&mut self, style: &CardStyle, banner: Option<Option<StoredBanner>>, id: String, now: i64, same: &dyn Fn(&StoredBanner, &StoredBanner) -> bool) {
        let stored = match banner {
            None => self.current.clone(),
            Some(b) => {
                self.current = Some(b.clone());
                Some(b)
            }
        };
        if for_wire(style).is_none() && !matches!(stored, Some(Some(_))) {
            return;
        }
        let key = wire(style);
        // A preset with no banner on record is replaced by this one, which knows its banner.
        self.list.retain(|p| !(wire(&p.style) == key && p.banner.as_ref().is_none_or(|b| same_banner(b, &stored, same))));
        self.list.insert(0, Preset { id, style: style.clone(), banner: stored, saved_at: now });
        self.list.truncate(PRESET_MAX);
    }

    /// `forgetCardPreset`.
    pub fn forget(&mut self, id: &str) {
        self.list.retain(|p| p.id != id);
    }

    /// The banner files still in use; any other kept file can go.
    pub fn files(&self) -> Vec<&str> {
        let current = self.current.iter().flatten();
        current.chain(self.list.iter().filter_map(|p| p.banner.as_ref()).flatten()).map(|b| b.file.as_str()).collect()
    }

    pub fn to_json(&self) -> Value {
        let banner = |b: &Option<StoredBanner>| b.as_ref().map_or(Value::Null, |b| json!({ "file": b.file, "mime": b.mime }));
        let list: Vec<Value> = self
            .list
            .iter()
            .map(|p| {
                let mut m = Map::new();
                m.insert("id".into(), json!(p.id));
                m.insert("style".into(), for_wire(&p.style).unwrap_or(Value::Null));
                if let Some(b) = &p.banner {
                    m.insert("banner".into(), banner(b));
                }
                m.insert("savedAt".into(), json!(p.saved_at));
                Value::Object(m)
            })
            .collect();
        let mut out = Map::new();
        out.insert("presets".into(), Value::Array(list));
        if let Some(b) = &self.current {
            out.insert("current".into(), banner(b));
        }
        Value::Object(out)
    }

    /// Anything unreadable is left out, newest first.
    pub fn from_json(v: &Value) -> Presets {
        let banner = |v: &Value| -> Option<Option<StoredBanner>> {
            match v {
                Value::Null => Some(None),
                Value::Object(o) => match (o.get("file").and_then(Value::as_str), o.get("mime").and_then(Value::as_str)) {
                    (Some(file), Some(mime)) => Some(Some(StoredBanner { file: file.into(), mime: mime.into() })),
                    _ => None,
                },
                _ => None,
            }
        };
        let mut list: Vec<Preset> = v
            .get("presets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some(Preset {
                    id: p.get("id")?.as_str()?.to_string(),
                    style: normalize(p.get("style").unwrap_or(&Value::Null)),
                    banner: p.get("banner").and_then(banner),
                    saved_at: p.get("savedAt").and_then(Value::as_i64).unwrap_or(0),
                })
            })
            .collect();
        list.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
        list.truncate(PRESET_MAX);
        Presets { list, current: v.get("current").and_then(banner) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_style::Fill;

    fn solid(hex: &str) -> CardStyle {
        CardStyle { fill: Fill::Solid, c1: Some(hex.into()), c2: Some(hex.into()), ..CardStyle::default() }
    }

    fn file(name: &str) -> StoredBanner {
        StoredBanner { file: name.into(), mime: "image/png".into() }
    }

    /// Two kept files are the same when their names are, which stands in for their bytes here.
    fn by_name(a: &StoredBanner, b: &StoredBanner) -> bool {
        a.file == b.file
    }

    fn ids(p: &Presets) -> Vec<&str> {
        p.list.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn the_plain_card_is_not_kept_unless_it_has_a_banner() {
        let mut p = Presets::default();
        p.save(&CardStyle::default(), None, "a".into(), 1, &by_name);
        assert!(p.list.is_empty());
        p.save(&CardStyle::default(), Some(None), "b".into(), 2, &by_name);
        assert!(p.list.is_empty());
        assert_eq!(p.current, Some(None));
        p.save(&CardStyle::default(), Some(Some(file("x"))), "c".into(), 3, &by_name);
        assert_eq!(ids(&p), ["c"]);
    }

    #[test]
    fn an_untouched_banner_goes_with_the_card() {
        let mut p = Presets::default();
        p.save(&solid("#ff0000"), Some(Some(file("x"))), "a".into(), 1, &by_name);
        p.save(&solid("#00ff00"), None, "b".into(), 2, &by_name);
        assert_eq!(p.list[0].banner, Some(Some(file("x"))));
        let mut fresh = Presets::default();
        fresh.save(&solid("#00ff00"), None, "c".into(), 1, &by_name);
        assert_eq!(fresh.list[0].banner, None);
    }

    #[test]
    fn the_same_card_moves_to_the_front() {
        let mut p = Presets::default();
        p.save(&solid("#ff0000"), Some(None), "a".into(), 1, &by_name);
        p.save(&solid("#00ff00"), Some(None), "b".into(), 2, &by_name);
        p.save(&solid("#ff0000"), Some(None), "c".into(), 3, &by_name);
        assert_eq!(ids(&p), ["c", "b"]);
        p.save(&solid("#ff0000"), Some(Some(file("x"))), "d".into(), 4, &by_name);
        assert_eq!(ids(&p), ["d", "c", "b"]);
    }

    #[test]
    fn a_preset_with_no_banner_on_record_is_replaced() {
        let mut p = Presets { list: vec![Preset { id: "old".into(), style: solid("#ff0000"), banner: None, saved_at: 1 }], current: None };
        p.save(&solid("#ff0000"), Some(Some(file("x"))), "new".into(), 2, &by_name);
        assert_eq!(ids(&p), ["new"]);
    }

    #[test]
    fn twelve_are_kept() {
        let mut p = Presets::default();
        for i in 0..14 {
            p.save(&solid(&format!("#0000{i:02x}")), Some(None), i.to_string(), i, &by_name);
        }
        assert_eq!(p.list.len(), PRESET_MAX);
        assert_eq!(p.list[0].id, "13");
        assert_eq!(p.list[11].id, "2");
        p.forget("13");
        assert_eq!(p.list[0].id, "12");
    }

    #[test]
    fn the_list_reads_back() {
        let mut p = Presets::default();
        p.save(&solid("#ff0000"), Some(Some(file("x"))), "a".into(), 1, &by_name);
        p.save(&solid("#00ff00"), Some(None), "b".into(), 2, &by_name);
        p.list.push(Preset { id: "legacy".into(), style: solid("#0000ff"), banner: None, saved_at: 0 });
        let back = Presets::from_json(&p.to_json());
        assert_eq!(back, p);
        assert_eq!(back.files(), ["x"]);
        assert_eq!(Presets::from_json(&json!("junk")), Presets::default());
    }
}
