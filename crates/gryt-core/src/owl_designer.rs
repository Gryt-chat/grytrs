use crate::trf;
use crate::trn;
use crate::lang::{Msg, msg, tr};
use std::collections::BTreeSet;

use crate::owl::{self, encode_worn, Accessory, Options, EAR_STYLES, PALETTE_NAMES, SCHEMES};

pub const PANES: [(&str, Msg); 5] =
    [("expression", msg("Expression")), ("eyewear", msg("Glasses")), ("head", msg("Head")), ("neck", msg("Neck")), ("body", msg("Clothes"))];
pub const COLOUR: &str = "colour";
pub const COLOUR_LABEL: Msg = msg("Colour");

pub const CHOICE_TITLE: Msg = msg("Your avatar");
pub const CHOICE_TEXT: Msg = msg("Gryt draws you an owl from your name. Choose how it looks, or use a picture instead.");
pub const DESIGN: Msg = msg("Design your owl");
pub const DESIGN_TEXT: Msg = msg("Its colours, its expression, and what it is wearing.");
pub const UPLOAD: Msg = msg("Upload a picture");
pub const UPLOAD_TEXT: Msg = msg("PNG, JPG, WebP or GIF.");

const LOOKS: [(&str, Msg); 15] = [
    ("violet", msg("violet")),
    ("amber", msg("amber")),
    ("teal", msg("teal")),
    ("pink", msg("pink")),
    ("blue", msg("blue")),
    ("green", msg("green")),
    ("red", msg("red")),
    ("gold", msg("gold")),
    ("indigo", msg("indigo")),
    ("cyan", msg("cyan")),
    ("night", msg("night")),
    ("day", msg("day")),
    ("dusk", msg("dusk")),
    ("none", msg("none")),
    ("tufts", msg("tufts")),
];

pub fn look_label(name: &'static str) -> &'static str {
    LOOKS.iter().find(|(n, _)| *n == name).map_or(name, |(_, l)| tr(*l))
}

pub const NOTHING: Msg = msg("Nothing");
pub const TIME_OF_DAY: Msg = msg("Time of day");
pub const EARS: Msg = msg("Ears");
pub const WORN_BEFORE: Msg = msg("Worn before");
pub const WEAR_AGAIN: Msg = msg("Wear this again");
pub const FORGET_LOOK: Msg = msg("Forget this look");
pub const SURPRISE_ME: Msg = msg("Surprise me");
pub const USE_THIS_OWL: Msg = msg("Use this owl");
pub const SAVING: Msg = msg("Saving...");
pub const CANCEL: Msg = msg("Cancel");
pub const SAVE_AS: Msg = msg("Save as");
pub const COPY_LINK: Msg = msg("Copy link");
pub const COPIED: Msg = msg("Copied");
pub const COULDNT_COPY: Msg = msg("Couldn't copy");
pub const SAVE_FAILED: Msg = msg("Could not save the owl");
pub const SAVED_FOR_LATER: Msg = msg("Avatar saved. Your servers get it next time you connect.");

pub fn upload_refused(hosts: usize) -> &'static str {
    if hosts == 1 {
        tr("This server does not let you upload a picture. Designing an owl still works.")
    } else {
        tr("None of your servers let you upload a picture. Designing an owl still works.")
    }
}

pub fn option_label(name: &str) -> String {
    let rest = match name.find('-') {
        Some(i) if i > 0 && name[..i].bytes().all(|b| b.is_ascii_lowercase()) => &name[i + 1..],
        _ => name,
    };
    rest.replace('-', " ")
}

pub fn option_tip(name: &str, new: bool) -> String {
    if new { trf!("{look} \u{2014} new", look = option_label(name)) } else { option_label(name) }
}

pub fn pane_count(pane: &str) -> String {
    if pane == COLOUR { trn!(PALETTE_NAMES.len(), "{count} palette", "{count} palettes") } else { trn!(accessories_in(pane).len(), "{count} drawn", "{count} drawn") }
}

pub fn pane_label(pane: &str) -> &'static str {
    PANES.iter().find(|(p, _)| *p == pane).map_or(tr(COLOUR_LABEL), |(_, l)| tr(*l))
}

pub fn accessories_in(slot: &str) -> Vec<&'static Accessory> {
    crate::owl_data::ACCESSORIES.iter().filter(|a| a.slot == slot).collect()
}

fn bare(look: &mut Options) {
    for (slot, _) in PANES {
        if !look.wearing.iter().any(|(s, _)| *s == slot) {
            look.wearing.push((slot, None));
        }
    }
}

pub fn worn_in<'a>(look: &'a Options, slot: &str) -> Option<&'a str> {
    look.wearing.iter().find(|(s, _)| *s == slot).and_then(|(_, n)| n.as_deref())
}

pub fn wear(look: &Options, slot: &'static str, name: Option<&str>) -> Options {
    let mut next = look.clone();
    next.wearing.retain(|(s, _)| *s != slot);
    next.wearing.push((slot, name.map(String::from)));
    bare(&mut next);
    next
}

pub fn look_from_seed(seed: &str) -> Options {
    let r = owl::resolve(seed);
    let mut look = Options {
        palette: Some(r.palette_name.into()),
        scheme: Some(r.scheme.into()),
        ears: Some(r.ears.into()),
        wearing: r.wearing.iter().map(|(s, n)| (*s, Some(n.to_string()))).collect(),
        ..Options::default()
    };
    bare(&mut look);
    look
}

pub fn look_from_worn(worn: &str) -> Option<Options> {
    let mut look = owl::decode_worn(Some(worn))?;
    bare(&mut look);
    Some(look)
}

pub fn starting_look(wardrobe: &Wardrobe) -> Options {
    let last = wardrobe.entries.first().and_then(|e| owl::decode_worn(Some(&e.worn)));
    let mut look = last.unwrap_or_else(|| Options {
        palette: Some(PALETTE_NAMES[0].into()),
        scheme: Some("day".into()),
        ears: Some("tufts".into()),
        ..Options::default()
    });
    bare(&mut look);
    look
}

pub fn random_look(mut random: impl FnMut() -> f64) -> Options {
    let mut pick = |n: usize| ((random() * n as f64) as usize).min(n - 1);
    let mut wearing = Vec::new();
    for (slot, _) in PANES {
        let options = accessories_in(slot);
        let empty = pick(100) < 34 || options.is_empty();
        wearing.push((slot, (!empty).then(|| options[pick(options.len())].name.to_string())));
    }
    Options {
        palette: Some(PALETTE_NAMES[pick(PALETTE_NAMES.len())].into()),
        scheme: Some(SCHEMES[pick(SCHEMES.len())].into()),
        ears: Some(EAR_STYLES[pick(EAR_STYLES.len())].into()),
        wearing,
        ..Options::default()
    }
}

pub const WARDROBE_KEY: &str = "gryt.owlWardrobe";
pub const STORED_WORN_KEY: &str = "avatarWorn";
pub const WARDROBE_LIMIT: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Worn {
    pub worn: String,
    pub at: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wardrobe {
    pub entries: Vec<Worn>,
}

impl Wardrobe {
    pub fn from_json(raw: Option<&str>) -> Wardrobe {
        let Some(list) = raw.and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok()) else { return Wardrobe::default() };
        let entries = list
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|e| Some(Worn { worn: e.get("worn")?.as_str()?.to_string(), at: e.get("at")?.as_f64()? }))
                    .collect()
            })
            .unwrap_or_default();
        Wardrobe { entries }
    }

    pub fn to_json(&self) -> String {
        serde_json::Value::Array(self.entries.iter().map(|e| serde_json::json!({ "worn": e.worn, "at": e.at as i64 })).collect())
            .to_string()
    }

    pub fn remember(&mut self, worn: &str, now: f64) {
        self.entries.retain(|e| e.worn != worn);
        self.entries.insert(0, Worn { worn: worn.into(), at: now });
        self.entries.truncate(WARDROBE_LIMIT);
    }

    pub fn forget(&mut self, worn: &str) {
        self.entries.retain(|e| e.worn != worn);
    }
}

pub const SEEN_KEY: &str = "gryt.owlSeen";

pub fn all_cosmetics() -> Vec<&'static str> {
    crate::owl_data::ACCESSORIES.iter().map(|a| a.name).collect()
}

fn read_seen(raw: Option<&str>) -> Option<BTreeSet<String>> {
    let list: serde_json::Value = serde_json::from_str(raw?).ok()?;
    Some(list.as_array()?.iter().filter_map(|n| n.as_str().map(String::from)).collect())
}

fn seen_json(seen: &BTreeSet<String>) -> String {
    serde_json::Value::Array(seen.iter().map(|n| serde_json::Value::String(n.clone())).collect()).to_string()
}

pub fn new_cosmetics(raw: Option<&str>) -> (BTreeSet<String>, Option<String>) {
    let all = all_cosmetics();
    match read_seen(raw) {
        None => (BTreeSet::new(), Some(seen_json(&all.iter().map(|n| n.to_string()).collect()))),
        Some(seen) => (all.iter().filter(|n| !seen.contains(**n)).map(|n| n.to_string()).collect(), None),
    }
}

pub fn mark_seen(raw: Option<&str>, name: &str) -> (String, BTreeSet<String>) {
    let all = all_cosmetics();
    let mut seen = read_seen(raw).unwrap_or_else(|| all.iter().map(|n| n.to_string()).collect());
    seen.insert(name.into());
    let fresh = all.iter().filter(|n| !seen.contains(**n)).map(|n| n.to_string()).collect();
    (seen_json(&seen), fresh)
}

pub fn new_in(slot: &str, fresh: &BTreeSet<String>) -> usize {
    accessories_in(slot).iter().filter(|a| fresh.contains(a.name)).count()
}

pub const EXPORT_SIZE: u32 = 1024;
pub const AVATAR_SIZE: u32 = 512;

pub const EXPORT_FORMATS: [(&str, &str, Msg, &str); 4] = [
    ("svg", "SVG", msg("Any size, a few kB"), "svg"),
    ("png", "PNG", msg("1024px, transparent"), "png"),
    ("webp", "WebP", msg("1024px, smaller"), "webp"),
    ("jpeg", "JPEG", msg("1024px, no transparency"), "jpg"),
];

pub fn export_filename(nickname: &str, extension: &str) -> String {
    let mut stem = String::new();
    for c in nickname.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            stem.push(c);
        } else if !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let stem: String = stem.trim_matches('-').chars().take(32).collect();
    format!("{}-owl.{extension}", if stem.is_empty() { "gryt" } else { &stem })
}

pub fn share_link(nickname: &str, look: &Options) -> String {
    let params = [("name".to_string(), nickname.to_string()), ("worn".to_string(), encode_worn(look))];
    format!("https://ui.gryt.chat/avatars?{}", crate::js::search_string(&params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_drop_the_type() {
        assert_eq!(option_label("eyes-eyelashes-surprised"), "eyelashes surprised");
        assert_eq!(option_label("hat-winter"), "winter");
        assert_eq!(option_tip("hat-winter", true), "winter \u{2014} new");
        assert_eq!(pane_label("neck"), "Neck");
        assert_eq!(pane_label(COLOUR), "Colour");
        assert_eq!(pane_count(COLOUR), "10 palettes");
    }

    #[test]
    fn a_look_survives_the_round_trip() {
        let look = wear(&starting_look(&Wardrobe::default()), "head", Some(accessories_in("head")[0].name));
        assert_eq!(encode_worn(&Options::default()), "--".repeat(17), "WORN_LENGTH is 34");
        let back = owl::decode_worn(Some(&encode_worn(&look))).unwrap();
        assert_eq!(back.palette.as_deref(), Some("violet"));
        assert_eq!(back.scheme.as_deref(), Some("day"));
        assert_eq!(back.ears.as_deref(), Some("tufts"));
        assert_eq!(worn_in(&back, "head"), Some(accessories_in("head")[0].name));
        assert_eq!(worn_in(&back, "neck"), None);
        let seeded = look_from_seed("sivert");
        assert_eq!(owl::svg_with("sivert", 64, &seeded), owl::svg("sivert", 64));
    }

    #[test]
    fn the_wardrobe_keeps_twenty_newest_first() {
        let mut w = Wardrobe::from_json(Some(r#"[{"worn":"a","at":1},{"worn":5},"x"]"#));
        assert_eq!(w.entries.len(), 1);
        for i in 0..25 {
            w.remember(&format!("look{i}"), i as f64);
        }
        w.remember("look10", 99.0);
        assert_eq!(w.entries.len(), WARDROBE_LIMIT);
        assert_eq!(w.entries[0].worn, "look10");
        w.forget("look10");
        assert_eq!(Wardrobe::from_json(Some(&w.to_json())), w);
        assert_eq!(Wardrobe::from_json(Some("{")), Wardrobe::default());
    }

    #[test]
    fn a_first_run_badges_nothing() {
        let (fresh, write) = new_cosmetics(None);
        assert!(fresh.is_empty());
        let stored = write.unwrap();
        let name = all_cosmetics()[0];
        let without = stored.replace(&format!("\"{name}\","), "");
        let (fresh, write) = new_cosmetics(Some(&without));
        assert_eq!(fresh.into_iter().collect::<Vec<_>>(), [name]);
        assert!(write.is_none());
        let (_, fresh) = mark_seen(Some(&without), name);
        assert!(fresh.is_empty());
    }

    #[test]
    fn a_roll_fills_every_field() {
        let mut n = 0.0;
        let look = random_look(|| {
            n = (n + 0.37) % 1.0;
            n
        });
        assert!(look.palette.is_some() && look.scheme.is_some() && look.ears.is_some());
        assert_eq!(look.wearing.len(), PANES.len());
        assert_eq!(random_look(|| 0.999_999).palette.as_deref(), Some("cyan"));
    }

    #[test]
    fn export_names_are_safe() {
        assert_eq!(export_filename("Sivert", "png"), "sivert-owl.png");
        assert_eq!(export_filename("  Ø!! ", "svg"), "gryt-owl.svg");
        assert_eq!(export_filename("a b__c", "jpg"), "a-b-c-owl.jpg");
        let link = share_link("Kari L", &starting_look(&Wardrobe::default()));
        assert!(link.starts_with("https://ui.gryt.chat/avatars?name=Kari+L&worn="));
    }
}
