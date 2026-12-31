use gryt_core::lang::{Msg, tr};
use gryt_core::server_overview as so;
use gryt_core::session::Command;
use gryt_session::state::{Overview, ServerState};
use serde_json::{json, Value};

pub fn note(text: &str) -> Value {
    json!({ "kind": "note", "text": text })
}

fn switch(key: &str, label: &str, on: bool) -> Value {
    json!({ "kind": "switch", "key": key, "label": label, "on": on })
}

pub fn typed(kind: &str, key: &str, label: &str, value: &str, placeholder: &str) -> Value {
    json!({ "kind": kind, "key": key, "label": label, "value": value, "placeholder": placeholder })
}

pub fn pick(key: &str, label: &str, value: &str, options: impl IntoIterator<Item = (String, String)>) -> Value {
    let options: Vec<Value> = options.into_iter().map(|(value, label)| json!({ "value": value, "label": label })).collect();
    json!({ "kind": "pick", "key": key, "label": label, "value": value, "options": options })
}

// The same choice, drawn as a row of buttons, as chips that scroll, or as pictures.
pub fn choose(kind: &str, key: &str, label: &str, value: &str, options: impl IntoIterator<Item = (String, String)>) -> Value {
    let mut part = pick(key, label, value, options);
    part["kind"] = json!(kind);
    part
}

pub fn segment(key: &str, label: &str, value: &str, options: &[(Msg, &str)]) -> Value {
    choose("segment", key, label, value, options.iter().map(|(l, v)| (v.to_string(), tr(*l).to_string())))
}

// `none` names the choice of no colour, where there is one.
pub fn colour(key: &str, label: &str, value: Option<&str>, none: Option<&str>) -> Value {
    let mut part = choose("colour", key, label, value.unwrap_or_default(), gryt_core::role_order::PRESETS.map(|(name, hex)| (hex.into(), tr(name).into())));
    part["none"] = json!(none);
    part
}

pub fn range(key: &str, label: &str, value: i64, (min, max, step): (i64, i64, i64), unit: &str) -> Value {
    json!({ "kind": "range", "key": key, "label": label, "value": value.to_string(), "min": min, "max": max, "step": step, "unit": unit })
}

pub fn section(title: &str, parts: Vec<Value>) -> Value {
    json!({ "title": title, "parts": parts })
}

fn uploads(o: &Overview) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some((checked, video)) = o.media {
        let mut parts = vec![note(if checked { tr(so::UPLOADS_SANDBOXED) } else { tr(so::UPLOADS_BARE) })];
        if video {
            parts.push(switch("videoProfiles", tr(so::VIDEO_SWITCH), o.video_profiles));
        }
        parts.push(note(if video { tr(so::VIDEO_YES) } else { tr(so::VIDEO_NO) }));
        out.push(section(tr(so::UPLOADS), parts));
    }
    if let Some(on) = o.external_emojis {
        let mut parts = vec![switch("externalEmojis", tr(so::EXTERNAL_EMOJI_SWITCH), on), note(tr(so::EXTERNAL_EMOJI_NOTE))];
        if let Some(keep) = o.keep_emojis {
            parts.extend([switch("keepEmojis", tr(so::KEEP_EMOJI_SWITCH), keep), note(tr(so::KEEP_EMOJI_NOTE))]);
        }
        out.push(section(tr(so::EXTERNAL_EMOJI), parts));
    }
    out.push(section(
        tr(so::LIMITS),
        vec![
            note(tr(so::LIMITS_NOTE)),
            typed("number", "avatarMaxBytes", tr(so::AVATAR_MAX), &o.avatar_max_mb, "e.g. 5"),
            typed("number", "uploadMaxBytes", tr(so::UPLOAD_MAX), &o.upload_max_mb, "e.g. 25"),
            typed("number", "emojiMaxBytes", tr(so::EMOJI_MAX), &o.emoji_max_mb, "e.g. 5"),
        ],
    ));
    out
}

fn chat(st: &ServerState, o: &Overview) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(on) = o.link_history {
        out.push(section(tr(so::LINK_HISTORY), vec![switch("linkHistory", tr(so::LINK_HISTORY_SWITCH), on), note(tr(so::LINK_HISTORY_NOTE))]));
    }
    let mut words = vec![note(tr(so::PROFANITY_NOTE)), pick("profanityMode", tr(so::PROFANITY), o.profanity.as_str(), so::PROFANITIES.map(|p| (p.as_str().into(), p.label().into())))];
    if so::shows_censor_style(o.profanity) {
        words.push(pick("profanityCensorStyle", tr("Replace with"), o.censor.as_str(), so::CENSOR_STYLES.map(|c| (c.as_str().into(), c.label().into()))));
    }
    out.push(section(tr(so::PROFANITY), words));
    let mut spam = vec![note(tr(so::SPAM_NOTE)), switch("spamFilter", tr(so::SPAM_SWITCH), o.spam_filter)];
    if o.spam_filter {
        spam.push(pick("spamSensitivity", tr("How strict"), o.sensitivity.as_str(), so::SENSITIVITIES.map(|s| (s.as_str().into(), s.label().into()))));
    }
    out.push(section(tr(so::SPAM), spam));
    let channels: Vec<(String, String)> = st.channels.iter().filter(|c| gryt_core::webhooks::is_text(&c.kind)).map(|c| (c.id.clone(), format!("#{}", c.name))).collect();
    let on = o.system_channel.as_deref().filter(|id| channels.iter().any(|(c, _)| c == id)).unwrap_or(so::SYSTEM_CHANNEL_AUTO);
    let auto = (so::SYSTEM_CHANNEL_AUTO.to_string(), tr(so::SYSTEM_CHANNEL_AUTO_LABEL).to_string());
    out.push(section(tr(so::SYSTEM_CHANNEL), vec![note(tr(so::SYSTEM_CHANNEL_NOTE)), pick("systemChannelId", tr(so::SYSTEM_CHANNEL), on, std::iter::once(auto).chain(channels.iter().cloned()))]));
    out
}

fn joining(o: &Overview) -> Vec<Value> {
    let mut join = vec![note(tr(so::WHO_CAN_JOIN_NOTE)), pick("joinPolicy", tr(so::WHO_CAN_JOIN), o.join.as_str(), so::JOIN_POLICIES.map(|p| (p.as_str().into(), p.label().into())))];
    if so::shows_requests_note(o.join) {
        join.push(note(tr(so::REQUESTS_NOTE)));
    }
    let lan = if o.lan_join_off { vec![note(tr(so::LAN_NOTE)), note(tr(so::LAN_OFF))] } else { vec![note(tr(so::LAN_NOTE)), switch("lanOpen", tr(so::LAN_SWITCH), o.lan_open)] };
    vec![
        section(tr(so::WHO_CAN_JOIN), join),
        section(tr(so::LAN), lan),
        section(tr(so::DISCOVERABILITY), vec![note(tr(so::DISCOVERABILITY_NOTE)), switch("discoverable", tr(so::DISCOVERABILITY_SWITCH), o.discoverable)]),
    ]
}

// The desktop's pages under Settings, for the phones to draw as they are.
pub fn pages(st: &ServerState, root: &str) -> Vec<Value> {
    let o = &st.overview;
    if !crate::admin::holds(st, so::NEEDS) || !o.saves.answered_once() {
        return Vec::new();
    }
    let details = section("", vec![typed("text", "displayName", tr(so::DISPLAY_NAME), &o.display_name, tr(so::DISPLAY_NAME_PLACEHOLDER)), typed("lines", "description", tr(so::DESCRIPTION), &o.description, tr(so::DESCRIPTION_PLACEHOLDER))]);
    // The server takes its pictures and colour from its owner only.
    let own: Vec<Value> = std::iter::once(details).chain(st.is_owner.then(|| crate::server_editors::look(st, root))).collect();
    vec![
        json!({ "value": "profile", "label": tr("Details"), "hint": if st.is_owner { tr("Name, icon, banner and colour") } else { tr("Name and description") }, "preview": { "kind": "server" }, "sections": own }),
        json!({ "value": "uploads", "label": tr("Uploads"), "hint": tr("Videos, emoji and size limits"), "sections": uploads(o) }),
        json!({ "value": "chat", "label": tr("Chat"), "hint": tr("Word and spam filters, system messages"), "sections": chat(st, o) }),
        json!({ "value": "joining", "label": tr("Joining"), "hint": tr("Who can join, and who can find it"), "sections": joining(o) }),
    ]
}

// One changed setting. Nothing goes out when it already is what the server said.
pub fn save(st: &mut ServerState, key: &str, value: &Value) -> Result<Option<Command>, &'static str> {
    let text = value.as_str().unwrap_or_default();
    let value = match key {
        "videoProfiles" | "externalEmojis" | "keepEmojis" | "linkHistory" | "spamFilter" | "lanOpen" | "discoverable" => json!(value == true),
        "avatarMaxBytes" | "uploadMaxBytes" | "emojiMaxBytes" => {
            let bytes = so::mb_to_bytes(&text.replace(',', "."));
            if bytes.is_none() && !text.trim().is_empty() {
                return Err(tr("Write a number of megabytes, or leave it empty."));
            }
            json!(bytes)
        }
        "systemChannelId" if text == so::SYSTEM_CHANNEL_AUTO => Value::Null,
        "displayName" | "description" | "systemChannelId" => json!(text.trim()),
        "joinPolicy" => json!(so::JoinPolicy::parse(text).as_str()),
        "spamSensitivity" => json!(so::Sensitivity::parse(text).as_str()),
        "profanityMode" => json!(so::Profanity::parse(text).as_str()),
        "profanityCensorStyle" => json!(so::CensorStyle::parse(text).as_str()),
        _ => return Err(tr("That setting isn't known here.")),
    };
    if !crate::admin::holds(st, so::NEEDS) {
        return Err(tr(so::OWNER_ONLY));
    }
    let patch = so::patch(key, value);
    if !st.overview.saves.changed(&patch) {
        return Ok(None);
    }
    let o = &mut st.overview;
    // The answer to a save leaves typed fields alone, so they're kept here.
    match key {
        "displayName" => o.display_name = text.trim().into(),
        "description" => o.description = text.trim().into(),
        "avatarMaxBytes" => o.avatar_max_mb = so::bytes_to_mb(patch[key].as_u64()),
        "uploadMaxBytes" => o.upload_max_mb = so::bytes_to_mb(patch[key].as_u64()),
        "emojiMaxBytes" => o.emoji_max_mb = so::bytes_to_mb(patch[key].as_u64()),
        _ => {}
    }
    o.saves.sent(&patch);
    Ok(Some(Command::UpdateServerSettings(patch)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(settings: Value, permissions: &[&str]) -> ServerState {
        let mut base = json!({ "serverId": "s", "isOwner": true, "isConfigured": true, "displayName": "Home", "description": "Hi", "iconUrl": null });
        base.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        let mut st = ServerState { permissions_known: true, permissions: permissions.iter().map(|p| p.to_string()).collect(), ..Default::default() };
        st.apply_server_settings(&so::Settings::from_value(&base).unwrap());
        st
    }

    fn part<'a>(pages: &'a [Value], key: &str) -> Option<&'a Value> {
        pages.iter().flat_map(|p| p["sections"].as_array().unwrap()).flat_map(|s| s["parts"].as_array().unwrap()).find(|p| p["key"] == key)
    }

    #[test]
    fn the_pages_say_what_the_server_said_and_only_to_who_may_change_it() {
        let st = state(json!({ "avatarMaxBytes": 5242880, "profanityMode": "off", "spamFilter": true, "spamSensitivity": "high", "joinPolicy": "open", "systemChannelId": "gone" }), &["manage_server"]);
        let pages = pages(&st, "https://h");
        assert_eq!(part(&pages, "displayName").unwrap()["value"], "Home");
        assert_eq!(part(&pages, "avatarMaxBytes").unwrap()["value"], "5");
        assert_eq!(part(&pages, "spamSensitivity").unwrap()["value"], "high");
        assert_eq!(part(&pages, "systemChannelId").unwrap()["value"], so::SYSTEM_CHANNEL_AUTO);
        assert!(part(&pages, "profanityCensorStyle").is_none() && part(&pages, "externalEmojis").is_none());
        assert!(super::pages(&state(json!({}), &["manage_roles"]), "https://h").is_empty());
    }

    #[test]
    fn a_change_goes_out_once_in_the_servers_own_words() {
        let mut st = state(json!({ "avatarMaxBytes": 5242880 }), &["manage_server"]);
        let mut sent = |key: &str, value: Value| save(&mut st, key, &value).map(|c| c.map(|c| match c { Command::UpdateServerSettings(p) => Value::Object(p), _ => panic!("a patch") }));
        assert_eq!(sent("avatarMaxBytes", json!("5")), Ok(None));
        assert_eq!(sent("avatarMaxBytes", json!("2,5")), Ok(Some(json!({ "avatarMaxBytes": 2621440 }))));
        assert_eq!(sent("avatarMaxBytes", json!("")), Ok(Some(json!({ "avatarMaxBytes": null }))));
        assert!(sent("avatarMaxBytes", json!("lots")).is_err());
        assert_eq!(sent("lanOpen", json!(true)), Ok(Some(json!({ "lanOpen": true }))));
        assert_eq!(sent("systemChannelId", json!(so::SYSTEM_CHANNEL_AUTO)), Ok(None));
        assert!(sent("isOwner", json!(true)).is_err());
        assert!(save(&mut state(json!({}), &[]), "lanOpen", &json!(true)).is_err());
    }
}
