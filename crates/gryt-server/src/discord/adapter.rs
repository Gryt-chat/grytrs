//! `discord/adapter.ts`: a gateway or API message in the export's shape, so one row builder
//! serves both. Reaction users aren't in a message; live events add people.

use serde_json::{Value, json};

/// When Discord's epoch starts, for the time a snowflake carries.
const EPOCH_MS: i64 = 1_420_070_400_000;

/// `createdTimestamp`: read off the id, as discord.js does, not the payload's timestamp.
pub(crate) fn created_ms(id: &str) -> i64 {
    (id.parse::<u64>().unwrap_or(0) >> 22) as i64 + EPOCH_MS
}

fn type_name(t: &Value) -> String {
    match t.as_i64() {
        Some(0) => "Default".into(),
        Some(19) => "Reply".into(),
        Some(18) => "ThreadCreated".into(),
        _ => crate::js::string(t),
    }
}

/// `user.displayAvatarURL({ extension: "png", size: 128 })`.
fn avatar(u: &Value) -> String {
    let id = u["id"].as_str().unwrap_or_default();
    match u["avatar"].as_str() {
        Some(h) => format!("https://cdn.discordapp.com/avatars/{id}/{h}.png?size=128"),
        None => {
            let disc = u["discriminator"].as_str().unwrap_or("0");
            let index = if disc == "0" { (id.parse::<u64>().unwrap_or(0) >> 22) % 6 } else { disc.parse::<u64>().unwrap_or(0) % 5 };
            format!("https://cdn.discordapp.com/embed/avatars/{index}.png")
        }
    }
}

fn user(u: &Value, nickname: &Value) -> Value {
    let name = u["global_name"].as_str().or(u["username"].as_str());
    json!({ "id": u["id"], "name": name, "nickname": nickname.as_str(), "isBot": u["bot"] == true, "avatarUrl": avatar(u) })
}

fn hex(color: &Value) -> Value {
    color.as_u64().map_or(Value::Null, |c| json!(format!("#{c:06x}")))
}

fn or_null(v: &Value) -> Value {
    if v.is_null() { Value::Null } else { v.clone() }
}

fn embed(e: &Value) -> Value {
    let a = &e["author"];
    let f = &e["footer"];
    json!({
        "title": or_null(&e["title"]),
        "url": or_null(&e["url"]),
        "timestamp": or_null(&e["timestamp"]),
        "description": or_null(&e["description"]),
        "color": hex(&e["color"]),
        "author": if a.is_object() { json!({ "name": a["name"], "url": or_null(&a["url"]), "iconUrl": or_null(&a["icon_url"]) }) } else { Value::Null },
        "image": if e["image"].is_object() { json!({ "url": e["image"]["url"] }) } else { Value::Null },
        "thumbnail": if e["thumbnail"].is_object() { json!({ "url": e["thumbnail"]["url"] }) } else { Value::Null },
        "footer": if f.is_object() { json!({ "text": f["text"], "iconUrl": or_null(&f["icon_url"]) }) } else { Value::Null },
        "fields": e["fields"].as_array().into_iter().flatten().map(|x| json!({ "name": x["name"], "value": x["value"], "isInline": x["inline"] == true })).collect::<Vec<_>>(),
    })
}

fn sticker(s: &Value) -> Value {
    let id = s["id"].as_str().unwrap_or_default();
    let format = s["format_type"].as_i64().unwrap_or(1);
    let url = match format {
        3 => format!("https://cdn.discordapp.com/stickers/{id}.json"),
        4 => format!("https://media.discordapp.net/stickers/{id}.gif"),
        _ => format!("https://cdn.discordapp.com/stickers/{id}.png"),
    };
    json!({ "id": id, "name": s["name"], "format": if format == 3 { "Lottie" } else { "PngImage" }, "sourceUrl": url })
}

/// `toDceMessage`.
pub(crate) fn to_dce(m: &Value) -> Value {
    let id = m["id"].as_str().unwrap_or_default();
    let mut out = json!({
        "id": id,
        "type": type_name(&m["type"]),
        "timestamp": crate::time::iso(created_ms(id)),
        "timestampEdited": m["edited_timestamp"].as_str().map(crate::time::reiso),
        "isPinned": m["pinned"] == true,
        "content": m["content"].as_str().unwrap_or_default(),
        "author": user(&m["author"], &m["member"]["nick"]),
        "attachments": m["attachments"].as_array().into_iter().flatten().map(|a| json!({ "id": a["id"], "url": a["url"], "fileName": a["filename"], "fileSizeBytes": a["size"] })).collect::<Vec<_>>(),
        "embeds": m["embeds"].as_array().into_iter().flatten().map(embed).collect::<Vec<_>>(),
        "stickers": m["sticker_items"].as_array().into_iter().flatten().map(sticker).collect::<Vec<_>>(),
        "reactions": m["reactions"].as_array().into_iter().flatten().map(|r| {
            let e = &r["emoji"];
            let image = e["id"].as_str().map(|i| format!("https://cdn.discordapp.com/emojis/{i}.png"));
            json!({ "emoji": { "id": or_null(&e["id"]), "name": e["name"], "imageUrl": image }, "count": r["count"], "users": [] })
        }).collect::<Vec<_>>(),
        "mentions": m["mentions"].as_array().into_iter().flatten().map(|u| user(u, &u["member"]["nick"])).collect::<Vec<_>>(),
        "reference": Value::Null,
    });
    let r = &m["message_reference"];
    if r.is_object() {
        out["reference"] = json!({ "messageId": or_null(&r["message_id"]), "channelId": r["channel_id"], "guildId": or_null(&r["guild_id"]) });
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn reads_a_gateway_message() {
        let m = json!({ "id": "175928847299117063", "type": 19, "content": "hi", "pinned": false, "author": { "id": "5", "username": "kari", "global_name": null, "discriminator": "0", "avatar": "ab" },
            "member": { "nick": "K" }, "attachments": [], "embeds": [{ "title": "t", "color": 255, "fields": [{ "name": "n", "value": "v" }] }], "sticker_items": [{ "id": "9", "name": "wave", "format_type": 4 }],
            "message_reference": { "message_id": "1", "channel_id": "2" } });
        let d = super::to_dce(&m);
        assert_eq!(d["timestamp"], "2016-04-30T11:18:25.796Z");
        assert_eq!((d["type"].as_str(), d["author"]["nickname"].as_str(), d["author"]["avatarUrl"].as_str()), (Some("Reply"), Some("K"), Some("https://cdn.discordapp.com/avatars/5/ab.png?size=128")));
        assert_eq!(d["embeds"][0]["color"], "#0000ff");
        assert_eq!(d["stickers"][0]["sourceUrl"], "https://media.discordapp.net/stickers/9.gif");
        assert_eq!(d["reference"], json!({ "messageId": "1", "channelId": "2", "guildId": null }));
    }
}
