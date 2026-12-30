use gryt_core::lang::tr;
use gryt_core::card_look::{fill_xml, parse_gradient, rn_colour};
use gryt_core::channel_edit::{create, New};
use gryt_core::channel_kind::{default_level, from_fields, picker, to_fields, Kind, Level, BITRATES, LEVELS};
use gryt_core::channel_poster::{label, look, to_value, words_on, Layout, PICTURE_SHADE};
use gryt_core::session::Command;
use gryt_core::webhook_cards::{colour, from_webhook, openable};
use gryt_core::{card_icons, protocol::Message, sidebar::Placement};
use gryt_session::state::{ChannelRow, ServerState};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::settings_form::{pick, section};

pub const COMMANDS: &[&str] = &["channel_save", "channel_delete", "channel_set"];

fn kind(c: &ChannelRow) -> Kind {
    from_fields(Some(&c.kind), c.layout.as_deref(), c.automated)
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

fn badges(c: &ChannelRow) -> Vec<Value> {
    let glyph = |label: &str, icon: &str| json!({ "label": label, "glyph": card_icons::path(icon) });
    let mut out = Vec::new();
    if c.kind != "voice" {
        return out;
    }
    if c.esports { out.push(glyph(tr("eSports mode"), "game-controller")) }
    if c.require_ptt { out.push(glyph(tr("Push to talk"), "keyboard")) }
    if c.disable_rnnoise { out.push(json!({ "label": "RAW" })) }
    if c.max_bitrate.is_some() { out.push(glyph(tr("Bitrate limit"), "gauge")) }
    out
}

// The channels as the desktop's list and header draw them, on top of what each one lets you do.
pub fn json(st: &ServerState) -> Value {
    let mut out = crate::channels_json(st);
    for (c, row) in st.channels.iter().zip(out["channels"].as_array_mut().into_iter().flatten()) {
        let kind = kind(c);
        let tint = c.colour.as_deref().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok());
        row["type"] = json!(kind.id());
        row["glyph"] = json!(card_icons::path(c.icon.unwrap_or(kind.icon())));
        row["tint"] = json!(tint.map(|t| hex(gryt_core::role_color::readable(t, true))));
        row["tint_light"] = json!(tint.map(|t| hex(gryt_core::role_color::readable(t, false))));
        row["locked"] = json!(c.answers.locked(&c.kind));
        row["text_in_voice"] = json!(c.kind == "voice" && c.text_in_voice);
        row["badges"] = json!(badges(c));
        // Compared by the apps, which ask for the drawing itself with channel_poster.
        row["poster"] = json!(c.poster.as_ref().filter(|_| !matches!(kind, Kind::Forum | Kind::Readme)).map(|p| to_value(p).to_string()));
    }
    let readme = st.readme_channels || st.channels.iter().any(|c| kind(c) == Kind::Readme);
    out["kinds"] = picker(readme).iter().map(|(k, label, hint)| json!({ "id": k.id(), "label": tr(*label), "hint": tr(*hint), "glyph": card_icons::path(k.icon()) })).collect();
    out
}

// The poster's fill and pattern as a picture, and a link to its own picture signed now.
pub fn poster(st: &ServerState, server: &str, link: &dyn Fn(&str, bool) -> Option<String>, command: &Value) -> Option<Value> {
    let c = st.channels.iter().find(|c| Some(c.id.as_str()) == command["channel_id"].as_str())?;
    let p = c.poster.as_ref()?;
    let size = |key: &str| command[key].as_f64().filter(|v| (1.0..=1200.0).contains(v));
    let (w, h, scale) = (size("width")?, size("height")?, command["scale"].as_f64().unwrap_or(1.0).clamp(1.0, 4.0));
    let light = command["light"] == true;
    let look = look(p, &c.name, light);
    let picture = p.media.as_ref().and_then(|m| link(&m.file_id, m.video));
    let pattern = look.pattern.as_deref().and_then(gryt_core::card_pattern::svg_from_url);
    let drawn = p.layout != Layout::Quiet && picture.is_none();
    let fill = drawn.then(|| parse_gradient(Some(&look.fill))).flatten();
    let png = fill.as_ref().and_then(|fill| crate::art::png_sized(&fill_xml(fill, pattern.as_deref(), w, h), (w * scale).round() as u32, (h * scale).round() as u32));
    let mark = p.c1.as_deref().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()).map(|m| hex(gryt_core::role_color::readable(m, !light)));
    // The picked shade only ever adds to what the words need.
    let picked = f64::from(p.shade) / 100.0 * if p.layout == Layout::Centred { 0.45 } else { 0.7 };
    let (ink, shade) = match &fill {
        Some(fill) => words_on(fill, &look.ink.as_deref().map_or("#ffffff".into(), rn_colour)),
        None => ("#ffffff".into(), picked.max(PICTURE_SHADE)),
    };
    Some(json!({
        "type": "channel_poster",
        "channel_id": c.id,
        "layout": match p.layout { Layout::Classic => "classic", Layout::Centred => "centred", Layout::Quiet => "quiet" },
        "label": label(Some(server)),
        "words": p.words,
        "ink": ink,
        "shade": shade,
        "png": png,
        "picture": picture,
        "mark": mark,
    }))
}

fn level(c: &ChannelRow) -> String {
    c.level.clone().unwrap_or_else(|| default_level(kind(c)).wire().into())
}

// What a channel has besides its name and kind, as a settings page.
fn page(c: &ChannelRow) -> Value {
    let set = |key: &str| json!({ "type": "channel_set", "channel_id": c.id, "key": key });
    let switch = |key: &str, label: &str, text: &str, on: bool| json!({ "kind": "switch", "key": key, "label": label, "text": text, "on": on, "command": set(key) });
    let choose = |key: &str, label: &str, value: String, options: Vec<(String, String)>| {
        let mut part = pick(key, label, &value, options);
        part["command"] = set(key);
        part
    };
    let mut sections = Vec::new();
    if c.kind == "voice" {
        let rates = BITRATES.map(|(label, v)| (v.unwrap_or(0).to_string(), tr(label).to_string())).to_vec();
        let mut parts = vec![
            switch("esports", tr("eSports Mode"), tr("Lowest latency: PTT, no noise suppression, 128 kbps bitrate, 10ms Opus"), c.esports),
            switch("ptt", tr("Require Push to Talk"), tr("Users must hold a key to transmit"), c.require_ptt),
        ];
        parts.extend((!c.esports).then(|| switch("rnnoise", tr("Disable Noise Suppression"), tr("Raw audio with no processing for lower latency"), c.disable_rnnoise)));
        parts.push(choose("bitrate", tr("Max Bitrate"), c.max_bitrate.unwrap_or(0).to_string(), rates));
        parts.push(switch("text", tr("Enable Text Chat"), tr("Allow text messages in this voice channel"), c.text_in_voice));
        sections.push(section(tr("Voice"), parts));
    }
    let levels = LEVELS.map(|(label, l)| (l.wire().to_string(), tr(label).to_string())).to_vec();
    sections.push(section(tr("Notifications"), vec![choose("level", tr("Default notifications"), level(c), levels)]));
    json!({ "type": "settings_page", "page": { "value": format!("channel:{}", c.id), "label": c.name, "hint": "", "sections": sections } })
}

pub fn settings(st: &ServerState, value: &str) -> Option<Value> {
    let id = value.strip_prefix("channel:")?;
    st.channels.iter().find(|c| c.id == id).map(page)
}

// One thing on that page changed. Gives back the page as it'll be.
pub fn set(st: &ServerState, commands: &UnboundedSender<Command>, command: &Value) -> Result<Value, &'static str> {
    if !crate::sidebar::can_manage(st) {
        return Err(tr("You need Manage channels for that."));
    }
    let mut c = st.channels.iter().find(|c| Some(c.id.as_str()) == command["channel_id"].as_str()).ok_or(tr("That channel isn\u{2019}t there any more."))?.clone();
    let (on, value) = (command["on"] == "true", command["value"].as_str().unwrap_or_default());
    match command["key"].as_str().unwrap_or_default() {
        "esports" => {
            c.esports = on;
            c.require_ptt |= on;
            c.disable_rnnoise |= on;
        }
        "ptt" => c.require_ptt = on,
        "rnnoise" => c.disable_rnnoise = on,
        "text" => c.text_in_voice = on,
        "bitrate" => c.max_bitrate = BITRATES.iter().find(|(_, v)| v.unwrap_or(0).to_string() == value).ok_or(tr("Pick one of the bitrates."))?.1,
        "level" => c.level = Some(LEVELS.iter().find(|(_, l)| l.wire() == value).ok_or(tr("Pick one of the levels."))?.1.wire().into()),
        _ => return Err(tr("That setting isn\u{2019}t known.")),
    }
    let _ = commands.send(saved(&c));
    Ok(page(&c))
}

pub fn saved(c: &ChannelRow) -> Command {
    save(c, c.name.clone(), kind(c), c.description.clone(), level(c))
}

fn save(c: &ChannelRow, name: String, want: Kind, description: String, level: String) -> Command {
    let fields = to_fields(want);
    Command::SaveChannel {
        channel_id: c.id.clone(),
        name,
        kind: fields.kind.into(),
        description: Some(description).filter(|d| !d.is_empty()),
        require_ptt: c.require_ptt,
        disable_rnnoise: c.disable_rnnoise,
        max_bitrate: c.max_bitrate,
        esports: c.esports,
        text_in_voice: c.text_in_voice,
        layout: fields.layout.into(),
        automated: fields.automated,
        level,
        tags: if want == Kind::Forum { c.forum_tags.clone() } else { Vec::new() },
    }
}

pub fn edit(st: &ServerState, commands: &UnboundedSender<Command>, new_id: &dyn Fn() -> String, command: &Value) -> Result<(), &'static str> {
    if !crate::sidebar::can_manage(st) {
        return Err(tr("You need Manage channels for that."));
    }
    let send = |c: Command| drop(commands.send(c));
    let text = |key: &str| command[key].as_str().map(str::trim).unwrap_or_default().to_string();
    let old = st.channels.iter().find(|c| Some(c.id.as_str()) == command["channel_id"].as_str());
    if command["type"] == "channel_delete" {
        let c = old.ok_or(tr("That channel isn\u{2019}t there any more."))?;
        for item in st.sidebar.iter().filter(|i| i.channel_id.as_deref() == Some(&c.id)) {
            send(Command::SidebarItemDelete { item_id: item.id.clone() });
        }
        send(Command::ChannelDelete { channel_id: c.id.clone() });
        return Ok(());
    }
    let (name, description) = (text("name"), text("description"));
    if name.is_empty() {
        return Err(tr("Give the channel a name."));
    }
    let want = command["kind"].as_str().and_then(Kind::parse).ok_or(tr("Pick what kind of channel it is."))?;
    let Some(c) = old else {
        if command["channel_id"].is_string() {
            return Err(tr("That channel isn\u{2019}t there any more."));
        }
        let place = Placement { folder_id: command["folder"].as_str().map(String::from), after_item_id: None };
        let new = New { name, description, kind: want, level: default_level(want), place, tags: Vec::new() };
        create(&st.sidebar, new, format!("chan_{}", new_id()), format!("sb_{}", new_id())).into_iter().for_each(send);
        return Ok(());
    };
    // A level nobody chose follows the kind, so making a chat automated quiets it.
    let was = c.level.clone().unwrap_or_else(|| Level::All.wire().into());
    let level = if was == default_level(kind(c)).wire() { default_level(want).wire().into() } else { was };
    send(save(c, name, want, description, level));
    Ok(())
}

// Who a bot's or webhook's message is from, and the cards that came with it.
pub fn add_sender(st: &ServerState, m: &Message, url: &dyn Fn(&str, bool) -> String, out: &mut Value) {
    let webhook = from_webhook(m.sender_id.as_deref());
    if webhook || m.sender_is_bot {
        out["bot"] = json!(true);
    }
    if webhook {
        out["sender_picture"] = json!(m.sender_avatar_file_id.as_deref().filter(|id| !id.is_empty()).map(|id| url(id, true)));
    }
    let Some(cards) = m.cards.as_ref().filter(|c| !c.is_empty()) else { return };
    let file = |id: &Option<String>| id.as_deref().filter(|id| !id.is_empty()).map(|id| url(id, false));
    out["cards"] = cards
        .iter()
        .map(|c| {
            json!({
                "title": c.title,
                "url": c.title.as_ref().and_then(|_| openable(c.url.as_deref())),
                "color": colour(c.color.as_deref()).map(hex),
                "author": c.author.as_ref().map(|a| &a.name),
                "author_url": c.author.as_ref().and_then(|a| openable(a.url.as_deref())),
                "blocks": c.description.as_deref().and_then(|d| crate::markdown::blocks(st, d)),
                "fields": c.fields.iter().flatten().map(|f| json!({ "name": f.name, "value": f.value })).collect::<Vec<_>>(),
                "thumbnail": file(&c.thumbnail_file_id),
                "image": file(&c.image_file_id),
                "footer": c.footer.as_ref().map(|f| &f.text),
                "timestamp": c.timestamp,
            })
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(channels: Value) -> ServerState {
        let mut st = ServerState { is_owner: true, readme_channels: true, ..Default::default() };
        st.apply_channels(serde_json::from_value(channels).unwrap());
        st
    }

    fn sent(st: &ServerState, command: Value) -> Result<Vec<Command>, &'static str> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        edit(st, &tx, &|| "1".into(), &command)?;
        Ok(std::iter::from_fn(|| rx.try_recv().ok()).collect())
    }

    #[test]
    fn a_channel_looks_the_way_the_desktop_draws_it() {
        let st = server(json!([
            { "id": "a", "name": "a", "type": "text", "canSend": true },
            { "id": "b", "name": "b", "type": "text", "automated": true, "canSend": true, "myPermissions": ["read_messages", "send_messages"] },
            { "id": "c", "name": "c", "type": "voice", "canJoin": false, "requirePushToTalk": true, "disableRnnoise": true },
            { "id": "d", "name": "d", "type": "text", "icon": "megaphone", "color": "#101080", "poster": { "layout": "classic", "fill": "solid", "c1": "#5b4fd6" } },
            { "id": "e", "name": "e", "type": "text", "layout": "forum", "poster": { "layout": "classic", "fill": "solid" } },
        ]));
        let out = json(&st);
        let row = |i: usize| &out["channels"][i];
        assert_eq!((0..5).map(|i| row(i)["type"].as_str().unwrap()).collect::<Vec<_>>(), ["chat", "automated", "voice", "chat", "forum"]);
        assert_eq!(row(0)["glyph"], json!(card_icons::path("chat-teardrop-text")));
        assert_eq!(row(3)["glyph"], json!(card_icons::path("megaphone")));
        let posts = |i: usize| row(i)["may"].as_array().unwrap().contains(&json!("send_messages"));
        assert!(posts(0) && !posts(1));
        assert_eq!((&row(2)["locked"], row(2)["badges"].as_array().unwrap().len()), (&json!(true), 2));
        assert_eq!((row(0)["tint"].is_null(), row(3)["tint"].as_str() == row(3)["tint_light"].as_str()), (true, false));
        assert!(row(3)["poster"].is_string() && row(4)["poster"].is_null());
        assert_eq!(out["kinds"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn a_poster_comes_as_a_picture_and_its_words_stay_readable() {
        let mut st = server(json!([
            { "id": "d", "name": "d", "type": "text", "poster": { "layout": "classic", "fill": "gradient", "c1": "#5b4fd6", "c2": "#d6604f", "pattern": "contours" } },
            { "id": "p", "name": "p", "type": "text", "poster": { "layout": "centred", "fill": "solid", "image": "f1", "shade": 10 } },
        ]));
        let ask = |st: &ServerState, id: &str| poster(st, "Den", &|id, _| Some(format!("https://x/{id}")), &json!({ "channel_id": id, "width": 300, "height": 180, "scale": 2 }));
        let drawn = ask(&st, "d").unwrap();
        assert!(drawn["png"].as_str().unwrap().len() > 1000 && drawn["picture"].is_null());
        let own = ask(&st, "p").unwrap();
        assert_eq!((own["picture"].as_str(), own["ink"].as_str(), own["shade"].as_f64(), own["png"].is_null()), (Some("https://x/f1"), Some("#ffffff"), Some(0.6), true));
        st.channels.clear();
        assert!(ask(&st, "d").is_none());
    }

    #[test]
    fn a_new_channel_gets_a_place_and_an_edit_keeps_what_the_phone_doesnt_show() {
        let st = server(json!([{ "id": "v", "name": "v", "type": "voice", "maxBitrate": 64000, "textInVoice": true, "defaultNotificationLevel": "all" }]));
        let made = sent(&st, json!({ "type": "channel_save", "name": " news ", "kind": "automated", "description": "" })).unwrap();
        assert!(matches!(&made[..], [Command::UpsertChannel { name, level, automated: true, .. }, Command::UpsertSidebarItem { channel_id: Some(id), .. }] if name == "news" && level == "none" && id == "chan_1"));
        let saved = sent(&st, json!({ "type": "channel_save", "channel_id": "v", "name": "w", "kind": "voice", "description": "Talk" })).unwrap();
        assert!(matches!(&saved[..], [Command::SaveChannel { max_bitrate: Some(64000), text_in_voice: true, description: Some(d), .. }] if d == "Talk"));
        let quiet = sent(&st, json!({ "type": "channel_save", "channel_id": "v", "name": "w", "kind": "automated" })).unwrap();
        assert!(matches!(&quiet[..], [Command::SaveChannel { level, .. }] if level == "none"));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let page = set(&st, &tx, &json!({ "channel_id": "v", "key": "esports", "on": "true" })).unwrap();
        assert_eq!(page["page"]["sections"][0]["parts"][1]["on"], true, "eSports turns push to talk on");
        assert!(matches!(rx.try_recv(), Ok(Command::SaveChannel { esports: true, require_ptt: true, disable_rnnoise: true, max_bitrate: Some(64000), .. })));
        assert!(set(&st, &tx, &json!({ "channel_id": "v", "key": "bitrate", "value": "1" })).is_err());
        assert!(set(&ServerState::default(), &tx, &json!({ "channel_id": "v", "key": "ptt" })).is_err());
        assert!(matches!(&sent(&st, json!({ "type": "channel_delete", "channel_id": "v" })).unwrap()[..], [Command::ChannelDelete { .. }]));
        assert!(sent(&st, json!({ "type": "channel_save", "name": " ", "kind": "chat" })).is_err());
        assert!(sent(&st, json!({ "type": "channel_save", "channel_id": "gone", "name": "x", "kind": "chat" })).is_err());
        let guest = ServerState { is_owner: false, ..server(json!([])) };
        assert!(sent(&guest, json!({ "type": "channel_save", "name": "x", "kind": "chat" })).is_err());
    }

    #[test]
    fn a_webhook_brings_its_own_face_and_cards() {
        let st = ServerState::default();
        let m: Message = serde_json::from_value(json!({ "senderServerUserId": "webhook:1", "senderAvatarFileId": "a1", "cards": [{ "title": "Build", "url": "javascript:x", "color": "#ff8800", "description": "**done**", "image_file_id": "i1", "fields": [{ "name": "Took", "value": "2m" }] }] })).unwrap();
        let mut out = json!({});
        add_sender(&st, &m, &|id, _| format!("https://x/{id}"), &mut out);
        assert_eq!((&out["bot"], &out["sender_picture"]), (&json!(true), &json!("https://x/a1")));
        let card = &out["cards"][0];
        assert_eq!((card["url"].is_null(), card["color"].as_str(), card["image"].as_str()), (true, Some("#ff8800"), Some("https://x/i1")));
        assert_eq!(card["blocks"][0]["runs"][0]["text"], "done");
    }
}
