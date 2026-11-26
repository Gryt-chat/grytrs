//! `import/discord/rows.ts`: one Discord message turned into a Gryt row, its files stored once
//! per run.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::content::{author_name, clip, compose_text, emoji_name, has_card_content, hex_color, http_url, is_link_preview, rewrite_markup};
use super::store::{Media, Outcome, Progress, Row};
use super::{IMPORTED_TYPES, imported_id, sender_id, snowflake, text};

/// Where a message's files come from: an export folder, or Discord's CDN fetched beforehand.
pub(crate) enum Assets<'a> {
    Folder { folder: &'a super::folder::ExportFolder, json_dir: String },
    Cdn(&'a super::cdn::Cdn),
}

impl Assets<'_> {
    fn missing(&self) -> &'static str {
        match self {
            Assets::Folder { .. } => "not in the export",
            Assets::Cdn(_) => "couldn't be downloaded from Discord",
        }
    }

    /// The file, and the key that names one with no id of its own.
    fn resolve(&self, reference: Option<&Value>) -> Option<(PathBuf, String)> {
        match self {
            Assets::Folder { folder, json_dir } => {
                let path = super::folder::asset(folder, json_dir, reference)?;
                let key = path.strip_prefix(&folder.root).ok()?.to_string_lossy().into_owned();
                Some((path, key))
            }
            Assets::Cdn(c) => c.resolve(reference?.as_str()?),
        }
    }
}

/// `asDate`: falsy is none, and a number is milliseconds as `new Date` takes it.
pub(crate) fn as_date(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::String(s) if !s.is_empty() => crate::time::parse_iso(s),
        Value::Number(n) => n.as_f64().filter(|n| *n != 0.0 && n.abs() <= 8.64e15).map(|n| n.trunc() as i64),
        _ => None,
    }
}

fn array(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

pub(crate) struct RowBuilder<'a> {
    media: &'a Media,
    stored: HashMap<String, bool>,
    emojis: Vec<(String, PathBuf)>,
}

impl<'a> RowBuilder<'a> {
    pub(crate) fn new(media: &'a Media) -> Self {
        Self { media, stored: HashMap::new(), emojis: Vec::new() }
    }

    /// Stored once per run under a derived id, keyed by its path when `key` is none. The id, or
    /// a note saying why it's absent.
    #[allow(clippy::too_many_arguments)]
    fn store(&mut self, p: &mut Progress, warn: &mut dyn FnMut(String), key: Option<&str>, kind: &str, reference: Option<&Value>, assets: &Assets, name: &str, by: &str, image_only: bool) -> Result<String, String> {
        let Some((path, found)) = assets.resolve(reference) else {
            p.files_missing += 1;
            return Err(assets.missing().into());
        };
        let id = imported_id(kind, key.unwrap_or(&found));
        match self.stored.get(&id) {
            Some(true) => return Ok(id),
            Some(false) => return Err("couldn't be stored".into()),
            None => {}
        }
        match self.media.store_file(&id, &path, name, by, image_only) {
            Outcome::Skipped(reason) => {
                self.stored.insert(id, false);
                p.files_skipped += 1;
                warn(format!("{name}: {reason}"));
                Err(reason)
            }
            done => {
                self.stored.insert(id.clone(), true);
                if matches!(done, Outcome::Stored) { p.files_stored += 1 } else { p.files_already_there += 1 }
                Ok(id)
            }
        }
    }

    /// A Discord person's current picture, stored like the ones on their messages.
    pub(crate) fn avatar(&mut self, p: &mut Progress, url: &str, author_id: &str, assets: &Assets) -> Option<String> {
        self.store(p, &mut |w| eprintln!("[DiscordBridge] {w}"), None, "avatar", Some(&Value::from(url)), assets, &format!("{author_id}.png"), &sender_id(author_id), true).ok()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(&mut self, p: &mut Progress, warn: &mut dyn FnMut(String), msg: &Value, assets: &Assets, names: &HashMap<String, String>, conversation_id: &str, discord_channel_id: &str, thread_id: Option<&str>) -> Option<Row> {
        let m = Some(msg).filter(|m| m.is_object());
        let created_at = as_date(msg.get("timestamp"));
        let kind = text(m, "type").unwrap_or("");
        let (Some(id), Some(created_at), true) = (snowflake(m, "id"), created_at, IMPORTED_TYPES.contains(&kind)) else {
            p.messages_skipped += 1;
            return None;
        };
        let author = msg.get("author");
        let author_id = snowflake(author, "id").unwrap_or("0");
        let sender = sender_id(author_id);
        let content = text(m, "content").unwrap_or("");
        let (mut notes, mut attachments, mut media) = (Vec::<String>::new(), Vec::<String>::new(), Vec::<String>::new());

        let mut avatar = None;
        if let Some(url) = author.and_then(|a| a.get("avatarUrl")).filter(|u| crate::js::truthy(Some(u))) {
            if let Ok(f) = self.store(p, warn, None, "avatar", Some(url), assets, &format!("{author_id}.png"), &sender, true) {
                media.push(f.clone());
                avatar = Some(f);
            }
        }

        let forwarded = msg.get("forwardedMessage");
        for a in array(msg.get("attachments")).iter().chain(array(forwarded.and_then(|f| f.get("attachments")))) {
            let name = clip(a.get("fileName"), 255).unwrap_or_else(|| "file".into());
            let key = match snowflake(Some(a), "id") {
                Some(k) => k.to_string(),
                None => format!("{id}:{}", a.get("url").filter(|u| !u.is_null()).map_or(name.clone(), crate::js::string)),
            };
            match self.store(p, warn, Some(&key), "file", a.get("url"), assets, &name, &sender, false) {
                Ok(f) => attachments.push(f),
                Err(note) => notes.push(format!("*({name} wasn't imported: {note})*")),
            }
        }

        for s in array(msg.get("stickers")) {
            let name = clip(s.get("name"), 64).unwrap_or_else(|| "sticker".into());
            if text(Some(s), "format") == Some("Lottie") {
                notes.push(format!("*(sticker: {name})*"));
                continue;
            }
            let key = snowflake(Some(s), "id").map_or_else(|| format!("{id}:{name}"), String::from);
            match self.store(p, warn, Some(&key), "sticker", s.get("sourceUrl"), assets, &format!("{name}.png"), &sender, true) {
                Ok(f) => attachments.push(f),
                Err(_) => notes.push(format!("*(sticker: {name})*")),
            }
        }

        let mut cards = Vec::new();
        for embed in array(msg.get("embeds")) {
            if !crate::js::truthy(Some(embed)) || is_link_preview(embed, content) || !has_card_content(embed) || cards.len() >= 10 {
                continue;
            }
            let card = self.card(p, warn, embed, assets, &sender);
            let icon = |k: &str| card.get(k).and_then(|a| a.get("icon_file_id")).and_then(Value::as_str).map(String::from);
            let file = |k: &str| card.get(k).and_then(Value::as_str).map(String::from);
            media.extend([icon("author"), file("image_file_id"), file("thumbnail_file_id"), icon("footer")].into_iter().flatten());
            cards.push(Value::Object(card));
        }

        let mut reactions = Vec::new();
        for r in array(msg.get("reactions")) {
            let e = r.get("emoji");
            let Some(name) = e.and_then(|e| e.get("name")).filter(|n| crate::js::truthy(Some(n))) else { continue };
            let mut src = name.clone();
            if snowflake(e, "id").is_some() {
                let Some(clean) = emoji_name(Some(name)) else { continue };
                src = json!(format!(":{clean}:"));
                self.note_emoji(clean, e.and_then(|e| e.get("imageUrl")), assets);
            }
            let users: Vec<String> = array(r.get("users")).iter().filter_map(|u| snowflake(Some(u), "id")).map(sender_id).collect();
            let count = r.get("count").map_or(f64::NAN, crate::polls::js_number);
            let amount = (users.len() as f64).max(if count.is_nan() || count == 0.0 { 0.0 } else { count });
            reactions.push(json!({ "src": src, "amount": crate::moderation::js_number(amount), "users": users }));
        }
        for e in array(msg.get("inlineEmojis")) {
            if snowflake(Some(e), "id").is_some()
                && let Some(clean) = emoji_name(e.get("name"))
            {
                self.note_emoji(clean, e.get("imageUrl"), assets);
            }
        }

        let mentions = msg.get("mentions");
        let mut body = rewrite_markup(content, mentions, names);
        if let Some(f) = forwarded.and_then(|f| f.get("content")).and_then(Value::as_str).filter(|f| !crate::js::trim(f).is_empty()) {
            let quoted = rewrite_markup(f, mentions, names).split('\n').map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n");
            body = [body.as_str(), "*Forwarded:*", &quoted].into_iter().filter(|p| !crate::js::trim(p).is_empty()).collect::<Vec<_>>().join("\n");
        }
        if kind == "ThreadCreated" && crate::js::trim(&body).is_empty() {
            body = "*Started a thread.*".into();
        }
        let text_out = compose_text(&body, &notes);
        if text_out.is_none() && attachments.is_empty() && cards.is_empty() {
            p.messages_skipped += 1;
            return None;
        }
        let reference = msg.get("reference");
        let same_channel = !crate::js::truthy(reference.and_then(|r| r.get("channelId"))) || text(reference, "channelId") == Some(discord_channel_id);
        let reply_to = (kind == "Reply" && same_channel).then(|| snowflake(reference, "messageId")).flatten().map(|r| imported_id("message", r));
        Some(Row {
            conversation_id: conversation_id.into(),
            message_id: imported_id("message", id),
            sender_server_id: sender,
            sender_display_name: author_name(author),
            sender_avatar_file_id: avatar,
            text: text_out,
            attachments,
            reactions,
            cards,
            reply_to_message_id: reply_to,
            thread_id: thread_id.map(String::from),
            created_at,
            edited_at: as_date(msg.get("timestampEdited")),
            media_file_ids: media,
        })
    }

    fn card(&mut self, p: &mut Progress, warn: &mut dyn FnMut(String), embed: &Value, assets: &Assets, sender: &str) -> Map<String, Value> {
        let mut picture = |me: &mut Self, r: Option<&Value>| -> Option<String> {
            let s = r.and_then(Value::as_str).filter(|s| !s.is_empty())?;
            let fixed = s.replace('\\', "/");
            let base = fixed.trim_end_matches('/').rsplit('/').next().filter(|b| !b.is_empty()).unwrap_or("image").to_string();
            me.store(p, warn, None, "file", r, assets, &base, sender, true).ok()
        };
        let mut card = Map::new();
        let at = |k: &str, sub: &str| embed.get(k).and_then(|v| v.get(sub));
        if let Some(t) = clip(embed.get("title"), 256) {
            card.insert("title".into(), t.into());
        }
        if let Some(u) = http_url(embed.get("url")) {
            card.insert("url".into(), u.into());
        }
        if let Some(d) = clip(embed.get("description"), 4000) {
            card.insert("description".into(), d.into());
        }
        if let Some(c) = hex_color(embed.get("color")) {
            card.insert("color".into(), c.into());
        }
        if let Some(name) = clip(at("author", "name"), 256) {
            let icon = picture(self, at("author", "iconUrl"));
            let mut a = Map::new();
            a.insert("name".into(), name.into());
            if let Some(u) = http_url(at("author", "url")) {
                a.insert("url".into(), u.into());
            }
            if let Some(i) = icon {
                a.insert("icon_file_id".into(), i.into());
            }
            card.insert("author".into(), Value::Object(a));
        }
        let fields: Vec<Value> = array(embed.get("fields"))
            .iter()
            .filter_map(|f| Some(json!({ "name": clip(f.get("name"), 256)?, "value": clip(f.get("value"), 1024)?, "inline": crate::js::truthy(f.get("isInline")) })))
            .take(25)
            .collect();
        if !fields.is_empty() {
            card.insert("fields".into(), fields.into());
        }
        let image = at("image", "url").filter(|v| !v.is_null()).or_else(|| embed.get("images").and_then(|i| i.get(0)).and_then(|i| i.get("url")));
        if let Some(i) = picture(self, image) {
            card.insert("image_file_id".into(), i.into());
        }
        if let Some(t) = picture(self, at("thumbnail", "url")) {
            card.insert("thumbnail_file_id".into(), t.into());
        }
        if let Some(t) = clip(at("footer", "text"), 2048) {
            let icon = picture(self, at("footer", "iconUrl"));
            card.insert("footer".into(), match icon {
                Some(i) => json!({ "text": t, "icon_file_id": i }),
                None => json!({ "text": t }),
            });
        }
        if let Some(ts) = as_date(embed.get("timestamp")) {
            card.insert("timestamp".into(), crate::time::iso(ts).into());
        }
        card
    }

    fn note_emoji(&mut self, name: String, reference: Option<&Value>, assets: &Assets) {
        if self.emojis.iter().any(|(n, _)| *n == name) {
            return;
        }
        if let Some((path, _)) = assets.resolve(reference) {
            self.emojis.push((name, path));
        }
    }

    pub(crate) fn queue_emojis(&self, p: &mut Progress, started_by: &str) {
        for (name, path) in &self.emojis {
            if self.media.queue_emoji(name, path, started_by) {
                p.emojis_queued += 1;
            }
        }
    }
}
