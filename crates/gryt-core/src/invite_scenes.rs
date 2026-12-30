use crate::lang::{Msg, msg};
use crate::role_color::{from_oklch, oklch};

pub struct Scene {
    pub name: &'static str,
    pub label: Msg,
    drawing: &'static str,
}

// The same files as gryt.chat's invite page, made by scripts/generate-invite-scenes.ts in the site repo.
pub const SCENES: [Scene; 6] = [
    Scene { name: "hills", label: msg("Hills"), drawing: include_str!("../assets/invite-scenes/hills.svg") },
    Scene { name: "waves", label: msg("Waves"), drawing: include_str!("../assets/invite-scenes/waves.svg") },
    Scene { name: "city", label: msg("City"), drawing: include_str!("../assets/invite-scenes/city.svg") },
    Scene { name: "space", label: msg("Space"), drawing: include_str!("../assets/invite-scenes/space.svg") },
    Scene { name: "forest", label: msg("Forest"), drawing: include_str!("../assets/invite-scenes/forest.svg") },
    Scene { name: "contours", label: msg("Contours"), drawing: include_str!("../assets/invite-scenes/contours.svg") },
];

pub const DEFAULT: &str = "hills";

// The scene in shades of one colour, cut to a laptop's shape and `width` across.
pub fn svg(name: &str, colour: u32, width: u32) -> Option<String> {
    let drawing = SCENES.iter().find(|s| s.name == name)?.drawing;
    let (_, c, h) = oklch(colour);
    let c = c.min(0.26);
    let mut parts = drawing.split('{');
    let mut out = String::with_capacity(drawing.len());
    out.push_str(parts.next()?);
    for part in parts {
        let (tint, rest) = part.split_once('}')?;
        let mut n = tint.split(',').map(|v| v.parse::<f64>().ok());
        let (l, k, dh) = (n.next()??, n.next()??, n.next()??);
        out.push_str(&format!("#{:06x}", from_oklch(l, c * k, (h + dh).rem_euclid(360.0))));
        out.push_str(rest);
    }
    Some(out.replacen("viewBox=\"-1200 0 4000 1000\"", &format!("width=\"{width}\" height=\"{}\" viewBox=\"0 0 1600 1000\"", width * 5 / 8), 1))
}

// The Open button on gryt.chat's invite page: `oklch(0.76 chroma*0.62 hue)`.
pub fn button(colour: u32) -> u32 {
    let (_, c, h) = oklch(colour);
    from_oklch(0.76, c.min(0.26) * 0.62, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_takes_the_colour_and_leaves_nothing_unfilled() {
        for s in &SCENES {
            let purple = svg(s.name, 0x8c3cfa, 320).unwrap();
            assert!(!purple.contains(['{', '}']) && purple.contains("width=\"320\" height=\"200\" viewBox=\"0 0 1600 1000\""), "{}", s.name);
            assert_ne!(purple, svg(s.name, 0x00a37a, 320).unwrap(), "{}", s.name);
        }
        assert!(SCENES.iter().any(|s| s.name == DEFAULT));
        assert_eq!(svg("nope", 0, 320), None);
    }
}
