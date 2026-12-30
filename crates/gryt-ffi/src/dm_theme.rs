use gryt_core::lang::tr;
use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, Once};
use std::time::Duration;

use base64::Engine as _;
use gryt_core::dm_theme::{self as dt, Background, DmTheme, Fill, Look, Mode, Pattern};
use gryt_core::dm_theme_art as art;
use gryt_core::files::Access;
use gryt_core::packs::{self, Server};
use gryt_core::session::Command;
use gryt_core::theme_picture as tp;
use gryt_session::dm_feeds;
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::art::png_sized;
use crate::{push, Events, FileUrl};

const MAX_PX: u64 = 4096;
// Bare text sits right on a full-strength picture, so its pill is nearly solid.
const ART_PILL: f64 = 0.96;
// How much of the surface covers somebody's own picture, when nobody looked at how busy it is.
const WASH: f64 = 0.6;

// GRYT_LOCAL_THEMES, set when building, is a folder of unreleased themes the running device can read. Dev builds only.
pub fn load() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Some(dir) = option_env!("GRYT_LOCAL_THEMES").filter(|_| cfg!(debug_assertions)) {
            dt::set_with_art(art::presets().into_iter().chain(art::local(dir)).collect());
        }
    });
}

type Rerun = Box<dyn Fn() + Send>;

static SERVERS: PerAccount<Mutex<BTreeMap<String, (Server, UnboundedSender<Command>)>>> = PerAccount::new();
// What to say again once there's a new index: the picker's list, and the app's own theme.
static RERUN: PerAccount<Mutex<BTreeMap<&str, Rerun>>> = PerAccount::new();
static CONNECTED: Condvar = Condvar::new();
static ASLEEP: Mutex<()> = Mutex::new(());

pub fn signed_in(host: &str, secure: bool, access: &Access, commands: &UnboundedSender<Command>) {
    let all = SERVERS.get();
    let mut servers = all.lock().expect("theme servers");
    if access.is_none() || servers.get(host).is_some_and(|(s, tx)| s.access == *access && tx.same_channel(commands)) {
        return;
    }
    servers.insert(host.into(), (Server { host: host.into(), secure, access: access.clone() }, commands.clone()));
    packs::connected(host);
    CONNECTED.notify_all();
}

fn look_for_new(gap: Duration) {
    packs::refresh_soon(gap, || {
        for (_, commands) in SERVERS.get().lock().expect("theme servers").values() {
            let _ = commands.send(Command::ListDirectMessages);
        }
        RERUN.get().lock().expect("reruns").values().for_each(|again| again());
    });
}

// The app's own cache folder, which the phone may empty.
pub fn store(command: &Value) -> Option<Value> {
    let Some(dir) = command["dir"].as_str() else { return Some(json!({ "type": "error", "message": "theme_store needs a dir" })) };
    if let Some(previews) = command["previews"].as_str() {
        let _ = art::PREVIEW_DIR.set(previews.into());
    }
    packs::open_client(std::path::Path::new(dir));
    look_for_new(packs::DAY);
    None
}

pub fn open(events: &Events) -> Value {
    let to = events.clone();
    RERUN.get().lock().expect("reruns").insert("list", Box::new(move || push(&to, list())));
    look_for_new(packs::HOUR);
    list()
}

pub fn when_new_for(events: &Events, command: &Value) {
    let Some(id) = command["id"].as_str().filter(|id| id.starts_with(art::APP_PREFIX)) else {
        RERUN.get().lock().expect("reruns").remove("own");
        return;
    };
    let (to, again) = (events.clone(), command.clone());
    RERUN.get().lock().expect("reruns").insert("own", Box::new(move || push(&to, crate::theme::resolve(None, &again))));
    if art::app_theme(id).is_none() {
        look_for_new(packs::HOUR);
    }
}

fn seed(id: &str) -> u32 {
    gryt_core::card_pattern::seed_from_id(id)
}

// What dm_art draws, as a key the app hands back: a picture's name, or a pattern with everything that decides its look.
fn backdrop(l: &Look, pattern: Option<&Pattern>, id: &str, surface: &str, muted: &str, mode: Mode) -> Option<String> {
    if l.art.is_some() {
        return l.art.clone();
    }
    let (ink, alpha) = dt::pattern_ink_and_alpha(pattern?, surface, muted, mode);
    Some(json!({ "pattern": pattern, "ink": ink, "alpha": alpha, "seed": seed(id) }).to_string())
}

fn side(id: &str, l: &Look, pattern: Option<&Pattern>, tokens: &[(&str, String)], mode: Mode, picture: Option<String>, veil: Option<u8>) -> Value {
    let dark = mode == Mode::Dark;
    let get = |k: &str, app: &str| tokens.iter().find(|(n, _)| *n == k).map_or(app.to_string(), |(_, c)| c.clone());
    let surface = get("surface", if dark { "#1a1d24" } else { "#ffffff" });
    let muted = get("muted", if dark { "#888888" } else { "#5b5d65" });
    let (sent, screen) = match &l.sent {
        Fill::Solid { color } => (vec![color.clone()], false),
        Fill::Gradient { from, to } => (vec![from.clone(), to.clone()], false),
        Fill::Screen { colors } => (colors.clone(), true),
    };
    let ground = match &l.background {
        Background::None => vec![],
        Background::Solid { color } => vec![color.clone()],
        Background::Gradient { from, to } => vec![from.clone(), to.clone()],
    };
    let mut colours: serde_json::Map<String, Value> = tokens.iter().map(|(k, c)| (k.to_string(), json!(c))).collect();
    if !ground.is_empty() {
        let ink = if dark { "#ffffff" } else { "#000000" };
        colours.insert("border".into(), json!(dt::mix(&get("surfaceRaised", &surface), ink, 0.1)));
        colours.insert("surfaceHover".into(), json!(dt::mix(&get("surfaceRaised", &surface), ink, 0.12)));
    }
    let (bg, raised) = (get("bg", if dark { "#111318" } else { "#f1f2f7" }), get("surfaceRaised", if dark { "#1e2028" } else { "#f7f8fb" }));
    colours.insert("accentText".into(), json!(dt::reading(&get("accent", ""), &[&bg, &surface, &raised], mode)));
    let backdrop = backdrop(l, pattern, id, &surface, &muted, mode);
    let art = l.art.is_some() || veil.is_some();
    let pill = (picture.is_some() || backdrop.is_some()).then(|| dt::backdrop(&surface, mode)).map(|b| json!({ "color": b.color, "alpha": if art { ART_PILL } else { b.alpha } }));
    json!({
        "sent": sent, "screen": screen, "sent_ink": dt::text(&l.sent),
        "received": l.received, "received_ink": dt::text(&Fill::Solid { color: l.received.clone() }),
        "background": ground, "tile": backdrop.as_deref().map(art::thumb), "backdrop": backdrop, "art": art, "picture": picture, "wash": veil.map_or(WASH, |v| f64::from(v) / 100.0), "pill": pill, "surface": surface, "tokens": colours,
    })
}

fn view(theme: &DmTheme, url: FileUrl) -> Value {
    if art::unheard_of(theme) {
        look_for_new(packs::HOUR);
    }
    let of = |mode| {
        let dark = mode == Mode::Dark;
        let picture = theme.image.as_ref().map(|p| url(p.dark.as_ref().filter(|_| dark).unwrap_or(&p.file), false));
        let veil = theme.modes.as_ref().map(|m| if dark { m.dark.veil } else { m.light.veil });
        side(&theme.id, &dt::look(theme, mode), theme.pattern.as_ref(), &dt::tokens(theme, mode), mode, picture, veil)
    };
    json!({ "id": theme.id, "name": dt::preset(&theme.id).map_or(tr("Custom"), |p| p.name.as_str()), "light": of(Mode::Light), "dark": of(Mode::Dark) })
}

// The app's own theme when it's a painted one, for every chat without a theme of its own.
pub fn of_app(id: Option<&str>) -> Value {
    load();
    id.and_then(art::app_theme).map_or(Value::Null, |a| view(&a.chat, &|path, _| path.to_string()))
}

pub fn stored(theme: Option<&Value>, url: FileUrl) -> Value {
    load();
    theme.and_then(dt::parse).map_or(Value::Null, |t| view(&t, url))
}

// Every theme, sectioned as on the desktop.
pub fn list() -> Value {
    load();
    let tile = |p: &dt::Preset| {
        let of = |mode: Mode| {
            let l = if mode == Mode::Dark { &p.dark } else { &p.light };
            side(&p.id, l, p.pattern.as_ref(), &dt::tokens(&dt::of_preset(p), mode), mode, None, None)
        };
        json!({ "id": p.id, "name": p.name, "credit": p.credit, "light": of(Mode::Light), "dark": of(Mode::Dark) })
    };
    let sections: Vec<Value> = dt::sections().into_iter().map(|s| json!({ "over": s.over, "title": s.title, "note": s.note, "themes": s.presets.into_iter().map(tile).collect::<Vec<_>>() })).collect();
    json!({ "type": "dm_themes", "sections": sections, "prompt": tp::PROMPT })
}

fn seen(command: &Value, side: &str) -> Option<tp::Seen> {
    tp::see(&base64::engine::general_purpose::STANDARD.decode(command[side].as_str()?).ok()?)
}

fn looks(command: &Value, pick: usize) -> Option<[dt::ModeLook; 2]> {
    Some(tp::pair(&seen(command, "light")?, &seen(command, "dark")?, pick))
}

// The app sends each picture's 64 by 64 copy as RGBA; the theme comes back with the pictures still on this device, and the colours that could lead.
pub fn make(command: &Value) -> Value {
    let pick = command["pick"].as_u64().unwrap_or(0) as usize;
    let (Some(pair), Some(light), Some(first)) = (looks(command, pick), command["light_path"].as_str(), seen(command, "light")) else {
        return json!({ "type": "theme_made", "error": tr("That picture couldn\u{2019}t be read.") });
    };
    let leads: Vec<Value> = (0..first.hues.len()).filter_map(|i| looks(command, i)).map(|[day, night]| json!([day.sent.last(), night.sent.last()])).collect();
    let dark = command["dark_path"].as_str().unwrap_or(light);
    json!({ "type": "theme_made", "theme": view(&dt::from_pictures(light, dark, pair), &|path, _| format!("file://{path}")), "leads": leads })
}

// The missing picture of a pair, made in place from the other one's raw RGBA.
pub fn turn(events: &Events, command: &Value) -> Option<Value> {
    let (Some(path), to) = (command["path"].as_str().map(String::from), if command["to"] == "dark" { Mode::Dark } else { Mode::Light }) else {
        return Some(json!({ "type": "theme_turned", "path": "", "ok": false }));
    };
    let events = events.clone();
    turn::spawn(move || {
        let turned = std::fs::read(&path).and_then(|mut px| {
            tp::turn(&mut px, to);
            std::fs::write(&path, px)
        });
        push(&events, json!({ "type": "theme_turned", "path": path, "ok": turned.is_ok() }));
    });
    None
}

pub fn wear(upload_to: &crate::picture::Upload, commands: &UnboundedSender<Command>, host: &str, events: &Events, command: &Value) -> Option<Value> {
    let done = |error: Option<&str>| json!({ "type": "theme_worn", "conversation_id": command["conversation_id"], "error": error });
    let (Some(id), Some(pair), Some(light), Some(dark)) =
        (command["conversation_id"].as_str().map(String::from), looks(command, command["pick"].as_u64().unwrap_or(0) as usize), command["light_path"].as_str().map(String::from), command["dark_path"].as_str().map(String::from))
    else {
        return Some(done(Some(tr("Add a picture first"))));
    };
    let Some((base, token)) = upload_to.lock().expect("upload").clone() else { return Some(done(Some(tr("Wait until you're connected to change the theme.")))) };
    let (commands, host, events, mut event) = (commands.clone(), host.to_string(), events.clone(), done(None));
    turn::spawn(move || {
        let sent = crate::attach::pictures(&base, &token, [&light, &dark]).and_then(|[light, dark]| {
            let theme = serde_json::to_value(dt::from_pictures(&light, &dark, pair)).ok();
            keep(&commands, &host, &id, theme).map_err(String::from)
        });
        if let Err(why) = sent {
            event["error"] = json!(why);
        }
        push(&events, event);
    });
    None
}

pub fn set(commands: &UnboundedSender<Command>, host: &str, command: &Value) -> Result<(), &'static str> {
    load();
    let id = command["conversation_id"].as_str().ok_or("dm_theme_set needs a conversation_id")?;
    let theme = match command["id"].as_str() {
        Some(p) => serde_json::to_value(dt::of_preset(dt::preset(p).ok_or("no such theme")?)).ok(),
        None => None,
    };
    keep(commands, host, id, theme)
}

// Kept here before the server answers, so the chat doesn't flick back.
fn keep(commands: &UnboundedSender<Command>, host: &str, id: &str, theme: Option<Value>) -> Result<(), &'static str> {
    let feeds = dm_feeds::store();
    let mut held = feeds.for_host(host).into_iter().find(|c| c.conversation_id == id).ok_or("no such conversation")?;
    held.theme = Some(theme.clone().unwrap_or_default());
    gryt_session::let_in::store().opened(host, held, crate::now_ms());
    let _ = commands.send(Command::SetDmTheme { conversation_id: id.into(), theme });
    Ok(())
}

enum Drawn {
    // A PNG or a WebP; both phones read either.
    Image(String),
    // A picture already on this device, which the app reads itself.
    File(String),
}

fn draw(key: &str, w: u32, h: u32) -> Option<Drawn> {
    if let Some(picture) = packs::here(key) {
        return Some(Drawn::Image(base64::engine::general_purpose::STANDARD.encode(picture)));
    }
    if key.starts_with('{') {
        let v: Value = serde_json::from_str(key).ok()?;
        let pattern: Pattern = serde_json::from_value(v["pattern"].clone()).ok()?;
        let density = 3.0;
        let (pw, ph) = (f64::from(w) / density, f64::from(h) / density);
        let svg = dt::pattern_svg(&pattern, v["ink"].as_str()?, v["alpha"].as_f64()?, v["seed"].as_u64()? as u32, (pw, ph, density))?;
        return png_sized(&svg, w, h).map(Drawn::Image);
    }
    let ours = |a: &String| !a.starts_with(art::PREFIX) && (a == key || art::thumb(a) == key);
    dt::with_art().iter().flat_map(|p| [&p.light, &p.dark]).filter_map(|l| l.art.as_ref()).any(ours).then(|| Drawn::File(key.into()))
}

// Tries until it's here, sooner when a server connects. None when it isn't a picture from the index.
fn fetched(key: &str, host: Option<&str>) -> Option<Drawn> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    let mut wait = 5;
    while packs::current().file(key).is_some() {
        let server = host.and_then(|h| Some(SERVERS.get().lock().expect("theme servers").get(h)?.0.clone()));
        match rt.block_on(packs::picture(key, server.as_ref())) {
            Ok(bytes) => return Some(Drawn::Image(base64::engine::general_purpose::STANDARD.encode(bytes))),
            Err(e) => eprintln!("themes   {e}"),
        }
        let _ = CONNECTED.wait_timeout(ASLEEP.lock().expect("asleep"), Duration::from_secs(wait));
        wait = (wait * 4).min(600);
    }
    None
}

pub fn art(events: &Events, command: &Value) -> Option<Value> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    load();
    let px = |k: &str| command[k].as_u64().filter(|n| (1..=MAX_PX).contains(n)).map(|n| n as u32);
    let (Some(key), Some(w), Some(h)) = (command["key"].as_str().map(str::to_string), px("width"), px("height")) else {
        return Some(json!({ "type": "error", "message": "dm_art needs a key, a width and a height" }));
    };
    let (events, host, saving) = (events.clone(), command["host"].as_str().map(String::from), command["saving"] == true);
    turn::spawn(move || {
        let on_device = {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            draw(&key, w, h)
        };
        // Nothing to show is an answer too: the app asks again the next time it draws.
        let drawn = on_device.or_else(|| if saving { None } else { fetched(&key, host.as_deref()) });
        let mut out = json!({ "type": "dm_art", "key": key, "width": w, "height": h });
        match drawn {
            Some(Drawn::Image(png)) => out["png"] = json!(png),
            Some(Drawn::File(path)) => out["path"] = json!(path),
            None => {}
        }
        push(&events, out);
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(id: &str, _: bool) -> String {
        format!("https://h/{id}")
    }

    #[test]
    fn a_stored_theme_comes_out_ready_to_draw_in_both_modes() {
        assert_eq!(stored(None, &url), Value::Null);
        assert_eq!(stored(Some(&Value::Null), &url), Value::Null);
        let dunes = stored(Some(&serde_json::to_value(dt::of_preset(dt::preset("dunes").unwrap())).unwrap()), &url);
        assert_eq!((dunes["name"].as_str(), dunes["dark"]["screen"].as_bool(), dunes["light"]["art"].as_bool()), (Some("Dunes"), Some(true), Some(true)));
        assert_ne!(dunes["dark"]["backdrop"], dunes["light"]["backdrop"]);
        assert_eq!(dunes["dark"]["pill"]["alpha"], ART_PILL);
        let ocean = stored(Some(&serde_json::to_value(dt::of_preset(dt::preset("ocean").unwrap())).unwrap()), &url);
        assert_eq!((ocean["dark"]["tokens"]["bg"].as_str(), ocean["dark"]["pill"].is_null()), (Some("#0b1e3d"), true));
        let file = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let night = "7c9e6679-7425-40de-944b-e07fc1f90ae7";
        let seen = gryt_core::theme_picture::see(&[120, 90, 60, 255].repeat(4096)).unwrap();
        let pair = dt::from_pictures(file, night, gryt_core::theme_picture::pair(&seen, &seen, 0));
        let picture = stored(Some(&serde_json::to_value(pair).unwrap()), &url);
        let of = |m: &str| picture[m]["picture"].as_str().map(String::from);
        assert_eq!((of("light"), of("dark"), picture["name"].as_str()), (Some(url(file, false)), Some(url(night, false)), Some("Custom")));
        assert_eq!((picture["dark"]["art"].as_bool(), picture["dark"]["background"][0].is_string()), (Some(true), true));
    }

    #[test]
    fn two_pictures_become_a_theme_to_try_on_from_this_device() {
        let copy = |c: [u8; 4]| base64::engine::general_purpose::STANDARD.encode(c.repeat(tp::SIDE * tp::SIDE));
        let made = make(&json!({ "light": copy([240, 200, 170, 255]), "dark": copy([20, 12, 10, 255]), "light_path": "/a/l.jpg", "dark_path": "/a/d.jpg" }));
        assert_eq!((made["theme"]["light"]["picture"].as_str(), made["theme"]["dark"]["picture"].as_str()), (Some("file:///a/l.jpg"), Some("file:///a/d.jpg")));
        assert!(made["leads"][0][1].as_str().is_some_and(|c| c.starts_with('#')));
        assert!(make(&json!({ "light": "AAAA", "light_path": "/a" }))["error"].is_string());
    }

    #[test]
    fn a_picture_that_isnt_here_waits_for_a_phone_saving_data() {
        let events = Events::default();
        art(&events, &json!({ "key": "theme-art:/art/whale-dark.webp", "width": 9, "height": 9, "saving": true }));
        let said = (0..200).find_map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            events.lock().unwrap().queue.pop_front()
        });
        assert!(said.is_some_and(|e| e["type"] == "dm_art" && e["png"].is_null() && e["path"].is_null()));
        assert!(fetched("theme-art:/art/nobody-knows.webp", None).is_none());
    }

    #[test]
    fn every_listed_theme_has_a_picture_that_draws() {
        let themes: Vec<Value> = list()["sections"].as_array().unwrap().iter().flat_map(|s| s["themes"].as_array().unwrap().clone()).collect();
        assert!(themes.len() >= 75);
        for t in themes {
            for mode in ["light", "dark"] {
                if let Some(key) = t[mode]["tile"].as_str() {
                    assert!(draw(key, 96, 60).is_some(), "{} {mode}", t["name"]);
                }
            }
        }
        assert!(draw("/etc/passwd", 9, 9).is_none());
    }
}
