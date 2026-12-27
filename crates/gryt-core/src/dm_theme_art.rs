use crate::dm_theme::{read_art, Preset};

// Chat theme pictures that come with the apps, theme-art:/art/<file> in full and /thumbs/<file> for a tile.
pub const PREFIX: &str = "theme-art:";

macro_rules! painted {
    ($($id:literal),* $(,)?) => {
        [$(painted!(@ $id, "-light.webp"), painted!(@ $id, "-dark.webp")),*]
    };
    (@ $id:literal, $side:literal) => {
        (concat!($id, $side), include_bytes!(concat!("../data/chat-themes/", $id, $side)), include_bytes!(concat!("../data/chat-themes/thumbs/", $id, $side)))
    };
}

// Name, the whole picture and a small one for a tile.
pub const PICTURES: [(&str, &[u8], &[u8]); 200] = painted![
    "rooftop-cat", "good-dog", "rainy-window", "sky-islands", "deep-blue", "greenhouse", "arcade", "doodles",
    "margins", "paper-hearts", "full-court", "game-plan", "cloud-nine", "dunes", "citrus-slices", "pixel-village",
    "block-party", "picnic", "night-drive", "festival", "bubble-tea", "googly-rocks", "clover", "ribbons",
    "moonlit-charms", "cafe-table", "love-letters", "paint-day", "pool-lanes", "rally", "snack-table", "duck-family",
    "frozen-pond", "ballpark", "two-owls", "kick-off", "pizza-night", "avocados", "candy-jar",
    "vinyl", "balloons", "tea-and-blanket", "star-map", "cottage", "marbled-ink",
    "campfire", "origami-cranes", "lighthouse", "rose-garden-owl", "honey-hive", "autumn-picnic",
    "owl-library", "tree-hollow", "snowy-owl", "ski-lift", "frosted-window", "northern-lights",
    "pine-cones", "knitting-basket", "lone-satellite", "volcanic-glass", "black-sun", "workshop-wall",
    "cherry-branch", "wildflower-meadow", "umbrellas", "tulip-fields", "quiet-lagoon", "beach-sunset",
    "lemon-tree", "city-rooftops", "pumpkin-patch", "falling-leaves", "blackberries", "foggy-forest",
    "jungle-canopy", "whale", "cactus-garden", "balanced-stones", "macarons", "ice-lollies",
    "hot-air-balloons", "herb-shelf", "night-train", "space-station", "koi-pond", "skate-park",
    "bouldering-wall", "chess-corner", "synth-desk", "old-gamepads", "dinosaurs", "fox-den",
    "robot-garden", "paper-city", "message-in-a-bottle", "moon-rabbits", "sewing-box", "record-sleeves",
    "topographic",
];

pub fn picture(art: &str) -> Option<&'static [u8]> {
    let path = art.strip_prefix(PREFIX)?;
    let (_, whole, small) = PICTURES.iter().find(|(name, ..)| path.ends_with(name))?;
    Some(if path.starts_with("/thumbs/") { small } else { whole })
}

pub fn presets() -> Vec<Preset> {
    read_art(include_str!("../data/chat-themes/presets.json"), &format!("{PREFIX}/art")).expect("the chat theme data")
}

pub fn thumb(art: &str) -> String {
    art.replace("/art/", "/thumbs/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_both_pictures_and_keeps_its_picked_colours() {
        let picked: Vec<Preset> = serde_json::from_str(include_str!("../data/chat-themes/presets.json")).unwrap();
        for (p, raw) in presets().iter().zip(&picked) {
            for (l, r) in [(&p.light, &raw.light), (&p.dark, &raw.dark)] {
                let art = l.art.as_deref().unwrap();
                assert!(picture(art).zip(picture(&thumb(art))).is_some_and(|(whole, small)| whole.len() > small.len()), "{art}");
                assert_eq!(l.sent, r.sent, "{} needs colours one ink reads on", p.id);
            }
            assert!(crate::dm_theme::presets().iter().all(|o| o.id != p.id), "{} is taken", p.id);
        }
    }
}
