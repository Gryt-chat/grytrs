use rusqlite::{Connection, OptionalExtension, Row};
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::moderation::audit;
use crate::reports::auth_with;
use crate::socket::Conn;

const DEFAULT_AVATAR_MAX: i64 = 8 * 1024 * 1024;
const DEFAULT_UPLOAD_MAX: i64 = 25 * 1024 * 1024;
const DEFAULT_EMOJI_MAX: i64 = 2 * 1024 * 1024;
const PROFANITY_MODES: [&str; 4] = ["off", "flag", "censor", "block"];
const CENSOR_STYLES: [&str; 5] = ["grawlix", "emoji", "asterisks", "block", "hearts"];
const JOIN_POLICIES: [&str; 3] = ["invite", "open", "request"];
const SPAM_SENSITIVITIES: [&str; 3] = ["low", "normal", "high"];
const CHAT_VIDEO_MODES: [&str; 3] = ["original", "balanced", "small"];
const PLAN_MODES: [&str; 3] = ["active", "read_only", "paused"];

fn pick(v: Option<String>, list: &[&'static str], lower: bool, fallback: &'static str) -> &'static str {
    let v = v.map(|s| if lower { s.to_lowercase() } else { s }).unwrap_or_default();
    list.iter().find(|x| **x == v).copied().unwrap_or(fallback)
}

fn view(state: &State, r: &Row, server_id: &str, is_owner: bool) -> rusqlite::Result<Map<String, Value>> {
    let text = |k: &str| r.get::<_, Option<String>>(k);
    let int = |k: &str| r.get::<_, Option<i64>>(k);
    let not_zero = |k: &str| int(k).map(|v| v != Some(0));
    let or_env = |v: Option<String>, env: &Option<String>, d: &str| v.filter(|s| !s.is_empty()).or_else(|| env.clone().filter(|s| !s.is_empty())).unwrap_or(d.into());
    let video_max = crate::details::video_ceiling(text("plan_video_max")?.as_deref()).or_else(|| crate::details::video_ceiling(state.cfg.plan_video_max.as_deref()));
    let mut m = Map::new();
    for (k, v) in [
        ("serverId", json!(server_id)),
        ("isOwner", is_owner.into()),
        ("isConfigured", (int("is_configured")? == Some(1)).into()),
        ("displayName", or_env(text("display_name")?, &state.cfg.server_name, "Unknown Server").into()),
        ("description", or_env(text("description")?, &state.cfg.description, "A Gryt server").into()),
        ("iconUrl", text("icon_url")?.filter(|s| !s.is_empty()).into()),
        ("banner", crate::server_art::Art::Banner.version(&state.cfg.data_dir).into()),
        ("bannerColour", crate::server_art::colour(&state.cfg.data_dir).into()),
        ("inviteScene", crate::server_art::scene(&state.cfg.data_dir).into()),
        ("inviteColour", crate::server_art::invite_colour(&state.cfg.data_dir).into()),
        ("inviteBackground", crate::server_art::Art::InviteBackground.version(&state.cfg.data_dir).into()),
        ("theme", text("theme")?.into()),
        ("avatarMaxBytes", int("avatar_max_bytes")?.unwrap_or(DEFAULT_AVATAR_MAX).into()),
        ("uploadMaxBytes", int("upload_max_bytes")?.unwrap_or(DEFAULT_UPLOAD_MAX).into()),
        ("emojiMaxBytes", int("emoji_max_bytes")?.unwrap_or(DEFAULT_EMOJI_MAX).into()),
        ("profanityMode", pick(text("profanity_mode")?, &PROFANITY_MODES, true, "censor").into()),
        ("profanityCensorStyle", pick(text("profanity_censor_style")?, &CENSOR_STYLES, true, "emoji").into()),
        ("systemChannelId", text("system_channel_id")?.into()),
        ("lanOpen", (int("lan_open")? == Some(1)).into()),
        ("lanJoin", state.cfg.lan_join.into()),
        ("joinPolicy", pick(text("join_policy")?, &JOIN_POLICIES, true, "invite").into()),
        ("discoverable", (state.cfg.discoverable && not_zero("discoverable")?).into()),
        ("spamFilter", not_zero("spam_filter")?.into()),
        ("spamSensitivity", pick(text("spam_sensitivity")?, &SPAM_SENSITIVITIES, false, "normal").into()),
        ("videoProfiles", not_zero("video_profiles")?.into()),
        ("chatVideoMode", pick(text("chat_video_mode")?, &CHAT_VIDEO_MODES, false, "original").into()),
        ("videoMax", video_max.unwrap_or(Value::Null)),
        ("planMode", pick(text("plan_mode")?, &PLAN_MODES, false, "active").into()),
        ("planDates", plan_dates()),
        ("externalEmojis", (int("external_emojis")? == Some(1)).into()),
        ("keepEmojis", (int("keep_emojis")? == Some(1)).into()),
        ("linkHistory", not_zero("link_history")?.into()),
        // Whether there is one. The key itself never leaves the server.
        ("giphyKeySet", text("giphy_key")?.is_some_and(|k| !k.is_empty()).into()),
        ("gifsFromHost", state.cfg.giphy_key.is_some().into()),
        ("media", json!({ "checked": crate::upload_post::worker_clears(), "video": crate::upload_post::VIDEO.load(std::sync::atomic::Ordering::Relaxed) })),
    ] {
        m.insert(k.into(), v);
    }
    Ok(m)
}

fn read_view(state: &State, db: &Connection, is_owner: bool) -> rusqlite::Result<Option<Map<String, Value>>> {
    read_view_as(state, db, &state.cfg.server_id, is_owner)
}

pub(crate) fn read_view_as(state: &State, db: &Connection, server_id: &str, is_owner: bool) -> rusqlite::Result<Option<Map<String, Value>>> {
    db.query_row("SELECT * FROM server_config WHERE id = 'config'", [], |r| view(state, r, server_id, is_owner)).optional()
}

static PLAN_DATES: std::sync::Mutex<[Option<i64>; 3]> = std::sync::Mutex::new([None; 3]);

pub(crate) fn plan_dates() -> Value {
    let d = *PLAN_DATES.lock().unwrap();
    let mut m = Map::new();
    for (k, v) in ["readOnlyAt", "pausedAt", "deletedAt"].into_iter().zip(d) {
        if let Some(v) = v {
            m.insert(k.into(), v.into());
        }
    }
    Value::Object(m)
}

fn set_plan_dates(input: &Value) {
    let when = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|n| n.is_finite() && *n > 0.0).map(|n| n.floor() as i64);
    match input {
        Value::Null => *PLAN_DATES.lock().unwrap() = [None; 3],
        Value::Object(_) | Value::Array(_) => *PLAN_DATES.lock().unwrap() = [when(input.get("readOnlyAt")), when(input.get("pausedAt")), when(input.get("deletedAt"))],
        _ => {}
    }
}

#[track_caller]
fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

pub(crate) fn get(state: &State, conn: &Conn) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty()));
    let Some(client) = client else { return fail(conn, "join_required", "Please join the server first.") };
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let cfg = match crate::db::members::server_config(&db)? {
            Some(c) => c,
            None => crate::db::members::create_server_config_if_not_exists(&db, crate::time::now_ms())?,
        };
        let is_owner = crate::permissions::effective_standing(&db, client.server_user_id.as_deref().unwrap_or(""), client.gryt_user_id.as_deref()).is_owner;
        let Some(mut v) = read_view(state, &db, is_owner)? else { return Err(rusqlite::Error::QueryReturnedNoRows) };
        if let Some(ch) = v["systemChannelId"].as_str().filter(|c| !c.is_empty()).map(String::from)
            && !crate::permissions::may_view_channel(&db, &ch, client.server_user_id.as_deref().unwrap_or(""), client.gryt_user_id.as_deref())?
        {
            v.insert("systemChannelId".into(), Value::Null);
        }
        if is_owner {
            let n: i64 = db.query_row(r"SELECT COUNT(*) AS cnt FROM messages WHERE conversation_id NOT LIKE 'dm\_%' ESCAPE '\'", [], |r| r.get(0))?;
            v.insert("messageCount".into(), n.into());
        }
        conn.emit("server:settings", Value::Object(v));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:settings:get failed {e}");
        fail(conn, "settings_failed", "Failed to load settings.");
    }
}

fn bytes(v: Option<&Value>, min: f64, max: f64, zero_ok: bool) -> Option<Option<i64>> {
    let v = v?;
    if v.is_null() {
        return Some(None);
    }
    let n = crate::polls::js_number(v);
    if !n.is_finite() {
        return None;
    }
    if zero_ok && n.floor() == 0.0 {
        return Some(Some(0));
    }
    Some(Some(n.floor().clamp(min, max) as i64))
}

// Only the icon upload and the Discord bridge make icon keys; /icon reads whatever is stored here.
fn icon_key(k: &str) -> bool {
    let seg = |s: &str| s.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    k.strip_prefix("server-icons/").is_some_and(|rest| rest.split('/').all(seg))
}

fn one_of(v: Option<&Value>, list: &[&'static str]) -> Option<&'static str> {
    let s = v?.as_str()?;
    list.iter().find(|x| **x == s).copied()
}

fn pictures(theme: &str) -> Vec<String> {
    let image = gryt_core::server_theme::chat(theme).and_then(|c| c.image);
    image.into_iter().flat_map(|i| [Some(i.file), i.dark]).flatten().collect()
}

// Everyone on the server gets to see a theme's pictures, so they're the sender's own or already in the theme.
fn may_show(db: &Connection, theme: &str, actor: Option<&str>) -> bool {
    let before = crate::db::members::server_config(db).ok().flatten().and_then(|c| c.theme).map(|t| pictures(&t)).unwrap_or_default();
    let mine = |f: &String| db.query_row("SELECT EXISTS (SELECT 1 FROM files WHERE file_id = ? AND uploaded_by_server_user_id = ?)", [Some(f.as_str()), actor], |r| r.get(0)).unwrap_or(false);
    pictures(theme).iter().all(|f| before.contains(f) || mine(f))
}

pub(crate) fn apply(db: &Connection, p: &Value, actor: Option<&str>, via: &str) -> rusqlite::Result<()> {
    let text = |k: &str, n: usize| p.get(k).and_then(Value::as_str).map(|s| crate::js::slice(crate::js::trim(s), n).to_string());
    let flag = |k: &str| p.get(k).and_then(Value::as_bool);
    let display_name = text("displayName", 80);
    let description = text("description", 300);
    let icon = if p.get("iconUrl").is_some_and(Value::is_null) { Some(None) } else { text("iconUrl", 500).filter(|k| k.is_empty() || icon_key(k)).map(Some) };
    let system = if p.get("systemChannelId").is_some_and(Value::is_null) { Some(None) } else { text("systemChannelId", 64).map(|s| Some(s).filter(|s| !s.is_empty())) };
    let spam_filter = flag("spamFilter");
    let spam_sensitivity = one_of(p.get("spamSensitivity"), &SPAM_SENSITIVITIES);
    let chat_video_mode = one_of(p.get("chatVideoMode"), &CHAT_VIDEO_MODES);
    let host = via == "management";
    let plan_video_max = p.get("planVideoMax").filter(|v| host && (v.is_null() || crate::details::video_ceiling(v.as_str()).is_some())).cloned();
    let plan_mode = one_of(p.get("planMode"), &PLAN_MODES).filter(|_| host);
    let theme = match p.get("theme") {
        Some(Value::Null) => Some(Value::Null),
        Some(Value::String(s)) => gryt_core::server_theme::kept(s).filter(|t| may_show(db, t, actor)).map(Value::from),
        _ => None,
    };
    let bool_col = |b: Option<bool>| b.map(|b| Value::from(i64::from(b)));
    let int_col = |v: Option<Option<i64>>| v.map(|v| v.map_or(Value::Null, Value::from));
    let cols: Vec<(&str, Option<Value>)> = vec![
        ("display_name", display_name.clone().map(|d| if d.is_empty() { Value::Null } else { d.into() })),
        ("description", description.clone().map(|d| if d.is_empty() { Value::Null } else { d.into() })),
        ("icon_url", icon.map(|i| i.map_or(Value::Null, Value::from))),
        ("avatar_max_bytes", int_col(bytes(p.get("avatarMaxBytes"), 256.0 * 1024.0, 200.0 * 1024.0 * 1024.0, false))),
        ("upload_max_bytes", int_col(bytes(p.get("uploadMaxBytes"), 256.0 * 1024.0, 9_007_199_254_740_991.0, true))),
        ("emoji_max_bytes", int_col(bytes(p.get("emojiMaxBytes"), 64.0 * 1024.0, 200.0 * 1024.0 * 1024.0, false))),
        ("profanity_mode", one_of(p.get("profanityMode"), &PROFANITY_MODES).map(Value::from)),
        ("profanity_censor_style", one_of(p.get("profanityCensorStyle"), &CENSOR_STYLES).map(Value::from)),
        ("system_channel_id", system.map(|s| s.map_or(Value::Null, Value::from))),
        ("lan_open", bool_col(flag("lanOpen"))),
        ("join_policy", one_of(p.get("joinPolicy"), &JOIN_POLICIES).map(Value::from)),
        ("discoverable", bool_col(flag("discoverable"))),
        ("spam_filter", bool_col(spam_filter)),
        ("spam_sensitivity", spam_sensitivity.map(Value::from)),
        ("video_profiles", bool_col(flag("videoProfiles"))),
        ("chat_video_mode", chat_video_mode.map(Value::from)),
        ("link_history", bool_col(flag("linkHistory"))),
        ("plan_video_max", plan_video_max.clone()),
        ("plan_mode", plan_mode.map(Value::from)),
        ("external_emojis", bool_col(flag("externalEmojis"))),
        ("keep_emojis", bool_col(flag("keepEmojis"))),
        ("giphy_key", if p.get("giphyKey").is_some_and(Value::is_null) { Some(Value::Null) } else { text("giphyKey", 200).filter(|k| crate::gifs::looks_right(k)).map(Value::from) }),
        ("theme", theme),
        ("is_configured", Some(1.into())),
    ];
    let set: Vec<(&str, Value)> = cols.into_iter().filter_map(|(c, v)| v.map(|v| (c, v))).collect();
    let sql = format!("UPDATE server_config SET updated_at = ?{} WHERE id = 'config'", set.iter().map(|(c, _)| format!(", {c} = ?")).collect::<String>());
    let mut values: Vec<rusqlite::types::Value> = vec![crate::time::iso_now().into()];
    for (_, v) in &set {
        values.push(match v {
            Value::Null => rusqlite::types::Value::Null,
            Value::Number(n) => n.as_i64().unwrap_or(0).into(),
            other => other.as_str().unwrap_or("").to_string().into(),
        });
    }
    db.execute(&sql, rusqlite::params_from_iter(values))?;
    if let Some(d) = p.get("planDates").filter(|_| host) {
        set_plan_dates(d);
    }
    let mut meta = Map::new();
    meta.insert("via".into(), via.into());
    meta.insert("displayName".into(), display_name.into());
    meta.insert("description".into(), description.into());
    if let Some(f) = spam_filter {
        meta.insert("spamFilter".into(), f.into());
    }
    if let Some(s) = spam_sensitivity {
        meta.insert("spamSensitivity".into(), s.into());
    }
    if let Some(c) = chat_video_mode {
        meta.insert("chatVideoMode".into(), c.into());
    }
    if let Some(v) = plan_video_max {
        meta.insert("planVideoMax".into(), v);
    }
    if let Some(m) = plan_mode {
        meta.insert("planMode".into(), m.into());
    }
    if flag("discoverable").is_some() {
        crate::mdns::sync(db);
    }
    audit(db, actor, "settings_update", None, Some(Value::Object(meta)));
    Ok(())
}

pub(crate) fn update(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<Value>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_server"))? else { return Ok(None) };
        apply(&db, p, Some(&auth.server_user_id), "client")?;
        Ok(read_view(state, &db, true)?.map(Value::Object))
    })();
    match done {
        Ok(Some(v)) => crate::details::broadcast_ui_update_then(state, || conn.emit("server:settings", v)),
        Ok(None) => {}
        Err(e) => {
            eprintln!("server:settings:update failed {e}");
            fail(conn, "settings_update_failed", "Failed to update settings.");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn server_discoverable_false_reports_off_whatever_the_database_says() {
        let dir = std::env::temp_dir().join(format!("gryt-settings-discoverable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (env, want) in [("false", false), ("true", true)] {
            let db = crate::db::open(&dir).unwrap();
            crate::db::members::seed_server_config(&db, 0, None, None, true).unwrap();
            super::apply(&db, &serde_json::json!({ "discoverable": true }), None, "client").unwrap();
            let mut cfg = crate::Config::from_map(&[("SERVER_DISCOVERABLE".to_string(), env.to_string())].into());
            cfg.data_dir = dir.clone();
            let state = crate::http::State::new(cfg, Some(db));
            let view = super::read_view(&state, &state.db.as_ref().unwrap().lock().unwrap(), true).unwrap().unwrap();
            assert_eq!(view["discoverable"], want, "SERVER_DISCOVERABLE={env}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_say_when_the_host_turned_lan_joins_off() {
        let dir = std::env::temp_dir().join(format!("gryt-settings-lan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (env, want) in [("false", false), ("true", true)] {
            let db = crate::db::open(&dir).unwrap();
            crate::db::members::seed_server_config(&db, 0, None, None, true).unwrap();
            let mut cfg = crate::Config::from_map(&[("GRYT_LAN_JOIN".to_string(), env.to_string())].into());
            cfg.data_dir = dir.clone();
            let state = crate::http::State::new(cfg, Some(db));
            let view = super::read_view(&state, &state.db.as_ref().unwrap().lock().unwrap(), true).unwrap().unwrap();
            assert_eq!(view["lanJoin"], want, "GRYT_LAN_JOIN={env}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_theme_is_kept_as_colours_and_junk_is_ignored() {
        let dir = std::env::temp_dir().join(format!("gryt-settings-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        crate::db::members::seed_server_config(&db, 0, None, None, true).unwrap();
        let cupertino = gryt_core::theme::presets::preset("cupertino").unwrap().theme.clone();
        super::apply(&db, &serde_json::json!({ "theme": gryt_core::theme::share::theme_json(&cupertino) }), None, "client").unwrap();
        let kept = crate::db::members::server_config(&db).unwrap().unwrap().theme.unwrap();
        assert_eq!(gryt_core::server_theme::read(&kept).map(|t| (t.dark, t.look)), Some((cupertino.dark.clone(), None)));
        super::apply(&db, &serde_json::json!({ "theme": "<script>" }), None, "client").unwrap();
        assert!(crate::db::members::server_config(&db).unwrap().unwrap().theme.is_some());
        let (day, night) = ("0f8fad5b-d9cb-469f-a165-70867728950e", "7c9e6679-7425-40de-944b-e07fc1f90ae7");
        let mut chat = gryt_core::dm_theme::of_preset(gryt_core::dm_theme::preset("ocean").unwrap());
        chat.image = Some(gryt_core::dm_theme::Picture { file: day.into(), dark: Some(night.into()) });
        let pictured = serde_json::json!({ "theme": gryt_core::server_theme::of_chat(&chat, "Den") });
        let theme = || crate::db::members::server_config(&db).unwrap().unwrap().theme.unwrap();
        for (file, by) in [(day, "u1"), (night, "u2")] {
            db.execute("INSERT INTO files (file_id, s3_key, uploaded_by_server_user_id, created_at) VALUES (?1, ?1, ?2, '2020-01-01T00:00:00.000Z')", [file, by]).unwrap();
        }
        super::apply(&db, &pictured, Some("u1"), "client").unwrap();
        assert!(super::pictures(&theme()).is_empty(), "somebody else's picture isn't theirs to show");
        db.execute("UPDATE files SET uploaded_by_server_user_id = 'u1'", []).unwrap();
        super::apply(&db, &pictured, Some("u1"), "client").unwrap();
        assert_eq!(super::pictures(&theme()), [day, night]);
        super::apply(&db, &pictured, Some("u2"), "client").unwrap();
        assert_eq!(super::pictures(&theme()), [day, night], "another admin can save it again");
        assert_eq!(crate::files::read_verdict(&db, night, Some("u3"), None), crate::files::Verdict::Allowed);
        super::apply(&db, &serde_json::json!({ "theme": null }), None, "client").unwrap();
        assert_eq!(crate::files::read_verdict(&db, night, Some("u3"), None), crate::files::Verdict::Denied);
        assert!(crate::db::members::server_config(&db).unwrap().unwrap().theme.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_icon_keys_the_server_makes_are_taken() {
        assert!(super::icon_key("server-icons/chat.example.com/0b8f4c3e-5d2a-4c1b-9e7f-1a2b3c4d5e6f.avif"));
        assert!(super::icon_key("server-icons/discord-bridge/x.avif"));
        for bad in ["../../other.png", "/srv/other.png", "server-icons/../../gryt.db", "server-icons/a/../b", "server-icons/", "server-icons//a", "uploads/a.png", "server-icons/a\\..\\b"] {
            assert!(!super::icon_key(bad), "{bad}");
        }
    }
}
