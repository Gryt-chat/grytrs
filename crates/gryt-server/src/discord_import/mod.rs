//! Importing a DiscordChatExporter export (`import/discord/`). The JSON is untrusted, so it's
//! read as plain values and every field is optional.

pub(crate) mod cdn;
pub(crate) mod content;
mod folder;
mod route;
pub(crate) mod rows;
pub(crate) mod run;
pub(crate) mod store;

pub(crate) use route::route;
pub(crate) use run::kick as resume;

use serde_json::Value;

/// Fixed forever: changing it gives every imported row a new id, and a rerun duplicates the lot.
const NAMESPACE: [u8; 16] = [0x3f, 0x0d, 0x9a, 0x57, 0x2c, 0x1b, 0x4e, 0x8f, 0x9a, 0x61, 0x7d, 0x2b, 0x5e, 0x4c, 0x1f, 0x08];

pub(crate) const THREAD_TYPES: [&str; 3] = ["GuildNewsThread", "GuildPublicThread", "GuildPrivateThread"];
pub(crate) const VOICE_TYPES: [&str; 2] = ["GuildVoiceChat", "GuildStageVoice"];
pub(crate) const DM_TYPES: [&str; 2] = ["DirectTextChat", "DirectGroupTextChat"];
/// What becomes a Gryt message. The rest are notices Gryt has no equivalent for.
pub(crate) const IMPORTED_TYPES: [&str; 3] = ["Default", "Reply", "ThreadCreated"];

/// `importedId`: the same Discord thing gets the same Gryt id on every run.
pub(crate) fn imported_id(kind: &str, key: &str) -> String {
    crate::send::uuid_v5(&NAMESPACE, &format!("{kind}:{key}"))
}

/// The masquerade: a sender id no member can hold, since theirs are `user_<uuid>`.
pub(crate) fn sender_id(discord_user_id: &str) -> String {
    format!("discord:{discord_user_id}")
}

pub(crate) fn folder_item_id(category_id: &str) -> String {
    format!("sb_discord_{}", imported_id("folder", category_id))
}

/// A string field, as `typeof v === "string"` reads it.
pub(crate) fn text<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a str> {
    v?.get(key)?.as_str()
}

/// Discord ids are snowflakes. Anything else in an id field is refused.
pub(crate) fn snowflake<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a str> {
    text(v, key).filter(|s| (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn ids_match_uuid_v5() {
        assert_eq!(crate::send::uuid_v5(&[0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0, 0xc0, 0x4f, 0xd4, 0x30, 0xc8], "www.example.com"), "2ed6657d-e927-568b-95e1-2665a8aea6a2");
        assert_eq!(super::imported_id("channel", "123"), "8e61f126-6202-5829-bbb9-94665c8ac891");
        let m = json!({ "id": "123", "x": "12a", "n": 5 });
        assert_eq!((super::snowflake(Some(&m), "id"), super::snowflake(Some(&m), "x"), super::snowflake(Some(&m), "n")), (Some("123"), None, None));
    }
}
