use rusqlite::{Connection, OptionalExtension};

use crate::permissions;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    Allowed,
    Denied,
    Undetermined,
}

struct Ownership {
    uploaded_by: Option<String>,
    is_avatar: bool,
    attached_to: Vec<String>,
    group_icon_of: Vec<String>,
    theme_of: Vec<String>,
}

fn ownership(db: &Connection, file_id: &str) -> rusqlite::Result<Option<Ownership>> {
    db.query_row(
        "SELECT
           f.uploaded_by_server_user_id AS uploader,
           EXISTS (SELECT 1 FROM users u WHERE u.avatar_file_id = f.file_id OR u.banner_file_id = f.file_id) AS user_avatar,
           EXISTS (SELECT 1 FROM webhooks w WHERE w.avatar_file_id = f.file_id) AS webhook_avatar,
           EXISTS (SELECT 1 FROM server_config s WHERE CASE WHEN json_valid(s.theme) THEN f.file_id IN (json_extract(s.theme, '$.chat.image.file'), json_extract(s.theme, '$.chat.image.dark')) END) AS server_theme,
           (SELECT json_group_array(DISTINCT t.conversation_id) FROM (
              SELECT a.conversation_id FROM message_attachments a WHERE a.file_id = f.file_id
              UNION SELECT g.conversation_id FROM mls_attachments m JOIN mls_groups g ON g.group_id = m.group_id
               WHERE m.file_id = f.file_id) t) AS attached_to,
           (SELECT json_group_array(c.conversation_id) FROM conversations c WHERE c.icon_file_id = f.file_id) AS icon_of,
           (SELECT json_group_array(c.conversation_id) FROM conversations c
             WHERE CASE WHEN json_valid(c.theme) THEN f.file_id IN (json_extract(c.theme, '$.image.file'), json_extract(c.theme, '$.image.dark')) END) AS theme_of
         FROM files f WHERE f.file_id = ?",
        [file_id],
        |r| {
            let list = |k: &str| -> rusqlite::Result<Vec<String>> {
                let raw: Option<String> = r.get(k)?;
                Ok(serde_json::from_str::<Vec<Option<String>>>(raw.as_deref().filter(|s| !s.is_empty()).unwrap_or("[]")).unwrap_or_default().into_iter().flatten().collect())
            };
            Ok(Ownership {
                uploaded_by: r.get("uploader")?,
                is_avatar: r.get::<_, i64>("user_avatar")? != 0 || r.get::<_, i64>("webhook_avatar")? != 0 || r.get::<_, i64>("server_theme")? != 0,
                attached_to: list("attached_to")?,
                group_icon_of: list("icon_of")?,
                theme_of: list("theme_of")?,
            })
        },
    )
    .optional()
}

fn pending_report_conversations(db: &Connection, file_id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare(
        "SELECT DISTINCT r.conversation_id AS conversation_id FROM reports r,
           json_each(CASE WHEN json_valid(r.message_attachments) THEN r.message_attachments ELSE '[]' END) j
         WHERE r.status = 'pending' AND j.value = ?",
    )?;
    stmt.query_map([file_id], |r| r.get(0))?.collect()
}

fn banner_in(db: &Connection, file_id: &str) -> rusqlite::Result<Vec<String>> {
    Ok(crate::readme::banner_channels(db, Some(file_id))?.into_iter().map(|(c, _)| c).collect())
}

fn decide(db: &Connection, file_id: &str, sid: &str, gryt: Option<&str>) -> rusqlite::Result<Verdict> {
    let Some(mut o) = ownership(db, file_id)? else { return Ok(Verdict::Denied) };
    o.attached_to.extend(banner_in(db, file_id)?);
    if o.is_avatar || o.uploaded_by.as_deref() == Some(sid) {
        return Ok(Verdict::Allowed);
    }
    if o.uploaded_by.is_none() && o.attached_to.is_empty() && o.group_icon_of.is_empty() && o.theme_of.is_empty() {
        return Ok(Verdict::Allowed);
    }
    for c in o.group_icon_of.iter().chain(&o.theme_of) {
        if crate::db::messages::is_conversation_member(db, c, sid)? {
            return Ok(Verdict::Allowed);
        }
    }
    let mut undetermined = false;
    for c in &o.attached_to {
        match crate::chat::conversation_access(db, c, sid)? {
            Ok(_) => return Ok(Verdict::Allowed),
            Err(refusal) => undetermined |= refusal["error"] == "unavailable",
        }
    }
    let st = permissions::effective_standing(db, sid, gryt);
    if st.has("view_reports") {
        for c in pending_report_conversations(db, file_id)? {
            if crate::reports::may_see_reported(db, &c, &st, sid, gryt)? {
                return Ok(Verdict::Allowed);
            }
        }
    }
    Ok(if undetermined { Verdict::Undetermined } else { Verdict::Denied })
}

pub fn read_verdict(db: &Connection, file_id: &str, server_user_id: Option<&str>, gryt_user_id: Option<&str>) -> Verdict {
    let Some(sid) = server_user_id.filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { return Verdict::Denied };
    decide(db, file_id, sid, gryt_user_id).unwrap_or(Verdict::Undetermined)
}
