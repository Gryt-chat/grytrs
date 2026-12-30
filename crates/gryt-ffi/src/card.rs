use crate::art::{owl_colour, png_sized};
use crate::{custom_emoji, push, sealed, Events};
use gryt_core::activity::{band_party_text, button_link, card_heading, game_icon_url};
use gryt_core::card_look::{banner_xml, card_look};
use gryt_core::card_marks::pattern_assets_with;
use gryt_core::card_pattern::{banner_svg, seed_from_id};
use gryt_core::card_vars::{Appearance, VarsOptions};
use base64::Engine as _;
use gryt_session::state::{MemberRow, ServerState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

static PICTURES: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
const CAP: usize = 512 * 1024;
const SHORT: f64 = 96.0;
const TALL: f64 = 164.0;

fn hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

// Answers at once with the fallback sparkle, then again once a server emoji's picture is in.
pub fn answer(state: &Arc<Mutex<ServerState>>, files: &sealed::Files, emojis: &custom_emoji::List, events: &Events, command: &Value) -> Value {
    let Some(id) = command.get("member_id").and_then(Value::as_str) else {
        return json!({ "type": "error", "message": "member_card needs a member_id" });
    };
    let st = state.lock().expect("state");
    // The card being edited, before anybody else has it.
    let trying = id == "draft";
    let Some(m) = st.members.iter().find(|m| m.id == if trying { &st.me } else { id }) else {
        return json!({ "type": "error", "message": "no such member" });
    };
    let mut m = m.clone();
    let pending = if trying { crate::profile_editors::draft(|d| { m.profile = d.card.clone(); d.banner.clone() }).flatten() } else { None };
    if let Some(b) = &pending {
        m.banner = b.as_ref().map(|b| (b.path.clone(), b.video));
    }
    let m = &m;
    let again = || {
        let (state, files, emojis, events, command) = (state.clone(), files.clone(), emojis.clone(), events.clone(), command.clone());
        move || push(&events, answer(&state, &files, &emojis, &events, &command))
    };
    let server = sealed::access(files).map(|(host, secure, _)| (host, secure));
    let mut card = member_card(&|e| emoji_picture(emojis, e, again()), server.as_ref().map(|(h, s)| (h.as_str(), *s)), m, command);
    card["picture"] = json!(crate::art::avatar_url(&m.name, m.worn.as_deref(), m.avatar.as_ref().and_then(|id| sealed::link(files, id, m.avatar_video))));
    card["banner"] = json!(m.banner.as_ref().and_then(|(id, video)| sealed::link(files, id, *video)));
    card["banner_video"] = json!(m.banner.as_ref().filter(|(_, video)| *video).and_then(|(id, _)| sealed::link(files, id, false)));
    if trying {
        card["member_id"] = json!("draft");
        if let Some(b) = pending.flatten() {
            let file = format!("file://{}", b.path);
            card["banner"] = json!((!b.video).then_some(&file));
            card["banner_video"] = json!(b.video.then_some(&file));
        }
    }
    card
}

fn emoji_picture(emojis: &custom_emoji::List, id: &str, done: impl FnOnce() + Send + 'static) -> Option<String> {
    let name = id.strip_prefix("server:")?;
    let url = emojis.lock().expect("emojis").iter().find(|(n, _)| n == name)?.1.clone();
    let mut held = PICTURES.lock().expect("emoji pictures");
    let held = held.get_or_insert_with(HashMap::new);
    if let Some(got) = held.get(&url) {
        return got.clone();
    }
    held.insert(url.clone(), None);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok();
        let got = rt.and_then(|rt| rt.block_on(gryt_core::http::get(&url, CAP)).ok()).filter(|r| r.status == 200).and_then(|r| data_url(&r.body));
        if let Some(data) = got {
            PICTURES.lock().expect("emoji pictures").get_or_insert_with(HashMap::new).insert(url, Some(data));
            done();
        }
    });
    None
}

// shortcut: AVIF emoji keep the sparkle, since resvg can't decode them; add the image crate if servers use them.
fn data_url(bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return None,
    };
    Some(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

// The look and the banner as pictures, so both apps draw the card the desktop and the TS phone app do.
pub fn member_card(server_emoji: &dyn Fn(&str) -> Option<String>, server: Option<(&str, bool)>, row: &MemberRow, command: &Value) -> Value {
    let Some(width) = command.get("width").and_then(Value::as_f64).filter(|w| (1.0..=1000.0).contains(w)) else {
        return json!({ "type": "error", "message": "member_card needs a width" });
    };
    let scale = command.get("scale").and_then(Value::as_f64).unwrap_or(1.0).clamp(1.0, 4.0);
    let light = command.get("light").and_then(Value::as_bool).unwrap_or(false);
    let surface = command.get("surface").and_then(Value::as_str).filter(|s| hex(s)).unwrap_or("#1c1b22");
    let style = &row.profile.card_style;
    let owl = owl_colour(&row.name, row.worn.as_deref());
    let (tile, mark) = pattern_assets_with(style, &row.name, row.worn.as_deref(), server_emoji);
    let appearance = if light { Appearance::Light } else { Appearance::Dark };
    let look = card_look(style, &owl, &VarsOptions { appearance, seed: seed_from_id(&row.id), tile, mark: mark.as_ref() }, surface);
    let has_banner = row.banner.is_some();
    let has_pattern = !style.pattern.is_empty() && style.pattern != "none";
    let short = style.banner_short || (!has_banner && !has_pattern);
    let height = if short { SHORT } else { TALL };
    let px = |v: f64| (v * scale).round() as u32;
    let banner = (!(look.full && look.pattern_on_card)).then(|| png_sized(&banner_xml(&look, width, height, !has_banner), px(width), px(height))).flatten();
    let card_height = command.get("card_height").and_then(Value::as_f64).filter(|h| (1.0..=4000.0).contains(h));
    let on_card = look.pattern.as_deref().filter(|_| look.full && look.pattern_on_card).zip(card_height).and_then(|(p, h)| png_sized(&banner_svg(p, width, h, 1.0, None), px(width), px(h)));
    let front = look.pattern.as_deref().filter(|_| has_banner && look.pattern_in_front).and_then(|p| png_sized(&banner_svg(p, width, height, 1.0, None), px(width), px(height)));
    let game = row.game.as_ref().filter(|_| row.presence != "offline").map(|g| {
        let links: Vec<Value> = g.buttons.iter().flatten().filter_map(|b| button_link(&b.url).map(|(href, host)| json!({ "label": b.label, "href": href, "host": host }))).collect();
        json!({
            "heading": card_heading(&g.kind),
            "name": g.name,
            "details": g.details,
            "state": g.state,
            "started_at": g.started_at,
            "icon": game_icon_url(g.app_id.as_deref(), server),
            "party": g.party.as_ref().map(|p| json!({ "size": p.size, "max": p.max, "text": band_party_text(p) })),
            "links": links,
        })
    });
    json!({
        "type": "member_card",
        "member_id": row.id,
        "look": look,
        "owl": owl,
        "banner_height": height,
        "banner_png": banner,
        "pattern_png": front,
        "card_pattern_png": on_card,
        "bio": row.profile.bio,
        "pronouns": row.profile.pronouns,
        "status_line": row.profile.status_line,
        "game": game,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::card_style::normalize;

    fn row(style: Value, banner: Option<(String, bool)>) -> MemberRow {
        let mut profile = gryt_core::card_style::CardProfile { card_style: normalize(&style), ..Default::default() };
        profile.bio = Some("Hei".into());
        MemberRow {
            id: "user_1".into(),
            name: "Kari".into(),
            tag: None,
            role: "member".into(),
            roles: vec![],
            presence: "online".into(),
            voice: None,
            level: 0.0,
            target: 0.0,
            avatar: None,
            worn: None,
            banner,
            avatar_video: false,
            activity: None,
            game: None,
            tier: "account".into(),
            joined_ms: None,
            renames: (None, None),
            fingerprint: None,
            profile,
        }
    }

    fn size(b64: &Value) -> (u32, u32) {
        let png = base64::engine::general_purpose::STANDARD.decode(b64.as_str().unwrap()).unwrap();
        (u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap()))
    }

    #[test]
    fn a_plain_card_gets_a_short_banner_drawn_at_the_scale_asked_for() {
        let card = member_card(&|_| None, None, &row(json!({ "pattern": "none" }), None), &json!({ "width": 320, "scale": 3 }));
        assert_eq!(card["banner_height"], 96.0);
        assert_eq!(size(&card["banner_png"]), (960, 288));
        assert_eq!(card["look"]["full"], true);
        assert_eq!(card["bio"], "Hei");
        assert!(card["pattern_png"].is_null());
    }

    #[test]
    fn a_pattern_makes_it_tall_and_a_front_pattern_over_a_picture_comes_separately() {
        let style = json!({ "pattern": "dots", "pLayer": "front" });
        assert_eq!(member_card(&|_| None, None, &row(style.clone(), None), &json!({ "width": 300 }))["banner_height"], 164.0);
        let card = member_card(&|_| None, None, &row(style, Some(("file_1".into(), false))), &json!({ "width": 300, "scale": 2 }));
        assert_eq!(size(&card["pattern_png"]), (600, 328));
        assert!(member_card(&|_| None, None, &row(json!({}), None), &json!({}))["type"] == "error");
    }

    #[test]
    fn a_game_shows_unless_offline_and_drops_links_that_are_not_web() {
        let mut playing = row(json!({}), None);
        playing.game = Some(serde_json::from_value(json!({
            "type": "listening", "name": "Radio", "startedAt": 5, "appId": "123",
            "party": { "size": 2, "max": 4 },
            "buttons": [{ "label": "Join", "url": "https://www.example.com/x" }, { "label": "Bad", "url": "javascript:alert(1)" }],
        })).unwrap());
        let game = &member_card(&|_| None, None, &playing, &json!({ "width": 300 }))["game"];
        assert_eq!(game["heading"], "Listening to");
        assert_eq!(game["party"]["text"], "2 of 4 in party");
        assert_eq!(game["links"], json!([{ "label": "Join", "href": "https://www.example.com/x", "host": "example.com" }]));
        assert!(game["icon"].as_str().unwrap().ends_with("/123.avif"));
        let through = &member_card(&|_| None, Some(("gryt.example", true)), &playing, &json!({ "width": 300 }))["game"];
        assert_eq!(through["icon"], "https://gryt.example/api/link-preview/game-icon/123");
        playing.presence = "offline".into();
        assert!(member_card(&|_| None, None, &playing, &json!({ "width": 300 }))["game"].is_null());
    }

    #[test]
    fn a_pattern_on_a_card_coloured_whole_comes_at_the_cards_height() {
        let style = json!({ "pattern": "dots", "cover": "card" });
        let card = member_card(&|_| None, None, &row(style.clone(), None), &json!({ "width": 300, "card_height": 250, "scale": 2 }));
        assert_eq!(card["look"]["pattern_on_card"], true);
        assert!(card["banner_png"].is_null());
        assert_eq!(size(&card["card_pattern_png"]), (600, 500));
        assert!(member_card(&|_| None, None, &row(style, None), &json!({ "width": 300 }))["card_pattern_png"].is_null());
    }

    #[test]
    fn a_server_emoji_pattern_draws_its_picture_once_it_is_in() {
        let red = png_sized("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8'><rect width='8' height='8' fill='red'/></svg>", 8, 8).unwrap();
        let picture = data_url(&base64::engine::general_purpose::STANDARD.decode(red).unwrap()).unwrap();
        assert!(picture.starts_with("data:image/png;base64,"));
        assert!(data_url(b"\0\0\0\x1cftypavif").is_none());
        let style = json!({ "pattern": "emoji", "pEmoji": "server:party" });
        let cmd = json!({ "width": 300 });
        let sparkle = member_card(&|_| None, None, &row(style.clone(), None), &cmd)["banner_png"].clone();
        let drawn = member_card(&|id| (id == "server:party").then(|| picture.clone()), None, &row(style, None), &cmd)["banner_png"].clone();
        assert_ne!(sparkle, drawn);
    }
}
