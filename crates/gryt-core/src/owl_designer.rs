//! `OwlDesigner`, `owlWardrobe`, `owlSeen` and `owlExport`'s rules: the slots, the looks
//! kept between openings, the cosmetics not tried on yet, and the words.

use std::collections::BTreeSet;

use crate::owl::{self, encode_worn, Accessory, Options, EAR_STYLES, PALETTE_NAMES, SCHEMES};

/// The designer's panes, in the rail's order. Colour comes after them.
pub const PANES: [(&str, &str); 5] =
    [("expression", "Expression"), ("eyewear", "Glasses"), ("head", "Head"), ("neck", "Neck"), ("body", "Clothes")];
pub const COLOUR: &str = "colour";
pub const COLOUR_LABEL: &str = "Colour";

pub const CHOICE_TITLE: &str = "Your avatar";
pub const CHOICE_TEXT: &str = "Gryt draws you an owl from your name. Choose how it looks, or use a picture instead.";
pub const DESIGN: &str = "Design your owl";
pub const DESIGN_TEXT: &str = "Its colours, its expression, and what it is wearing.";
pub const UPLOAD: &str = "Upload a picture";
pub const UPLOAD_TEXT: &str = "PNG, JPG, WebP or GIF.";

pub const NOTHING: &str = "Nothing";
pub const TIME_OF_DAY: &str = "Time of day";
pub const EARS: &str = "Ears";
pub const WORN_BEFORE: &str = "Worn before";
pub const WEAR_AGAIN: &str = "Wear this again";
pub const FORGET_LOOK: &str = "Forget this look";
pub const SURPRISE_ME: &str = "Surprise me";
pub const USE_THIS_OWL: &str = "Use this owl";
pub const SAVING: &str = "Saving...";
pub const CANCEL: &str = "Cancel";
pub const SAVE_AS: &str = "Save as";
pub const COPY_LINK: &str = "Copy link";
pub const COPIED: &str = "Copied";
pub const COULDNT_COPY: &str = "Couldn't copy";
pub const SAVE_FAILED: &str = "Could not save the owl";
/// `processAndUpload` with no server to send to, or none that takes a picture.
pub const SAVED_FOR_LATER: &str = "Avatar saved. Your servers get it next time you connect.";

/// "Upload a picture" when no server the tab covers takes one.
pub fn upload_refused(hosts: usize) -> &'static str {
    if hosts == 1 {
        "This server does not let you upload a picture. Designing an owl still works."
    } else {
        "None of your servers let you upload a picture. Designing an owl still works."
    }
}

/// `optionLabel`: a drawing's own name, without the type it already sits under.
pub fn option_label(name: &str) -> String {
    let rest = match name.find('-') {
        Some(i) if i > 0 && name[..i].bytes().all(|b| b.is_ascii_lowercase()) => &name[i + 1..],
        _ => name,
    };
    rest.replace('-', " ")
}

/// A tile's tooltip, with " — new" on one not tried on yet.
pub fn option_tip(name: &str, new: bool) -> String {
    if new { format!("{} \u{2014} new", option_label(name)) } else { option_label(name) }
}

/// The count beside the pane's heading.
pub fn pane_count(pane: &str) -> String {
    if pane == COLOUR { format!("{} palettes", PALETTE_NAMES.len()) } else { format!("{} drawn", accessories_in(pane).len()) }
}

pub fn pane_label(pane: &str) -> &'static str {
    PANES.iter().find(|(p, _)| *p == pane).map_or(COLOUR_LABEL, |(_, l)| l)
}

/// `accessoriesIn`, in the order the artwork lists them.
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

/// What the look wears in a slot.
pub fn worn_in<'a>(look: &'a Options, slot: &str) -> Option<&'a str> {
    look.wearing.iter().find(|(s, _)| *s == slot).and_then(|(_, n)| n.as_deref())
}

/// The look with one slot changed, or `None` for nothing there.
pub fn wear(look: &Options, slot: &'static str, name: Option<&str>) -> Options {
    let mut next = look.clone();
    next.wearing.retain(|(s, _)| *s != slot);
    next.wearing.push((slot, name.map(String::from)));
    bare(&mut next);
    next
}

/// `lookFromSeed`: the owl a seed already draws, as a look to edit.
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

/// A worn code as a look to edit, every pane's slot present.
pub fn look_from_worn(worn: &str) -> Option<Options> {
    let mut look = owl::decode_worn(Some(worn))?;
    bare(&mut look);
    Some(look)
}

/// `startingLook` in the client: the last look worn, or violet by day with tufts.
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

/// `randomLook`: about a third of the slots empty, so a roll is a look rather than a pile.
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

/// `owlWardrobe`'s storage key.
pub const WARDROBE_KEY: &str = "gryt.owlWardrobe";
/// `wornStore`: the look this account wears, for Sync and for a save with no server.
pub const STORED_WORN_KEY: &str = "avatarWorn";
/// Twenty, so the row stays something you read.
pub const WARDROBE_LIMIT: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Worn {
    pub worn: String,
    pub at: f64,
}

/// Every look somebody has worn, newest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wardrobe {
    pub entries: Vec<Worn>,
}

impl Wardrobe {
    /// `readWardrobe`: anything unreadable is an empty wardrobe, and bad entries drop out.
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

    /// `rememberLook`: wearing one again moves it to the front.
    pub fn remember(&mut self, worn: &str, now: f64) {
        self.entries.retain(|e| e.worn != worn);
        self.entries.insert(0, Worn { worn: worn.into(), at: now });
        self.entries.truncate(WARDROBE_LIMIT);
    }

    pub fn forget(&mut self, worn: &str) {
        self.entries.retain(|e| e.worn != worn);
    }
}

/// `owlSeen`'s storage key.
pub const SEEN_KEY: &str = "gryt.owlSeen";

/// Every cosmetic this build knows, which "new" is measured against.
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

/// `readNewCosmetics`: what's arrived since the last look, and what to store when nothing
/// was stored, so a first run badges nothing.
pub fn new_cosmetics(raw: Option<&str>) -> (BTreeSet<String>, Option<String>) {
    let all = all_cosmetics();
    match read_seen(raw) {
        None => (BTreeSet::new(), Some(seen_json(&all.iter().map(|n| n.to_string()).collect()))),
        Some(seen) => (all.iter().filter(|n| !seen.contains(**n)).map(|n| n.to_string()).collect(), None),
    }
}

/// `markCosmeticSeen`: what to store, and what's still new.
pub fn mark_seen(raw: Option<&str>, name: &str) -> (String, BTreeSet<String>) {
    let all = all_cosmetics();
    let mut seen = read_seen(raw).unwrap_or_else(|| all.iter().map(|n| n.to_string()).collect());
    seen.insert(name.into());
    let fresh = all.iter().filter(|n| !seen.contains(**n)).map(|n| n.to_string()).collect();
    (seen_json(&seen), fresh)
}

/// How many cosmetics in a slot are new.
pub fn new_in(slot: &str, fresh: &BTreeSet<String>) -> usize {
    accessories_in(slot).iter().filter(|a| fresh.contains(a.name)).count()
}

/// `EXPORT_SIZE`: a raster is written at the generator's frame.
pub const EXPORT_SIZE: u32 = 1024;
/// The PNG "Use this owl" uploads.
pub const AVATAR_SIZE: u32 = 512;

/// `EXPORT_FORMATS`: id, label, hint, extension.
pub const EXPORT_FORMATS: [(&str, &str, &str, &str); 4] = [
    ("svg", "SVG", "Any size, a few kB", "svg"),
    ("png", "PNG", "1024px, transparent", "png"),
    ("webp", "WebP", "1024px, smaller", "webp"),
    ("jpeg", "JPEG", "1024px, no transparency", "jpg"),
];

/// `exportFilename`: `sivert-owl.png`, and nothing a filesystem refuses.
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

/// The address that shows this owl, from `profileSettings`.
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
