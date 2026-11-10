//! `tile_tint_fixtures.jsonl` is what the client's own `speakingIndicator.ts`
//! gives for 305 members, run in Gryt's dev Electron through a dynamic import
//! over CDP: random ids, avatar colours good and bad, and owls with and
//! without a designed look, plus blank ids for the hashed-hue fallback.

use gryt_core::tile_tint::{hue_from_id, tile_gradient_from, tile_tint, tint_from_avatar_color, TileTint};
use serde_json::Value;

fn tint(v: &Value) -> Option<TileTint> {
    Some(TileTint { hue: v.get("hue")?.as_f64()?, sat: v["sat"].as_f64()?, light: v["light"].as_f64()? })
}

#[test]
fn tile_tints_match_gryt() {
    let mut n = 0;
    for line in include_str!("tile_tint_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let id = f["id"].as_str().unwrap();
        let avatar = f["avatar"].as_str();
        assert_eq!(hue_from_id(id), f["hueFromId"].as_f64().unwrap(), "hueFromId {id:?}");
        assert_eq!(tint_from_avatar_color(avatar), tint(&f["tintFromAvatar"]), "tintFromAvatarColor {avatar:?}");
        let owl = f["owl"].as_object().map(|o| (o["nickname"].as_str(), o["worn"].as_str()));
        let got = tile_tint(id, avatar, owl);
        assert_eq!(Some(got), tint(&f["tint"]), "tileTint {id:?} {avatar:?} {owl:?}");
        assert_eq!(tile_gradient_from(got), f["gradient"].as_str().unwrap(), "gradient {id:?}");
        n += 1;
    }
    assert_eq!(n, 305);
}
