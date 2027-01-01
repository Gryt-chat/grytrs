use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde_json::Value;

use crate::auth::identity::{BOT_SUB_PREFIX, Tier, tier_of};
use crate::db::members::{self, FALLBACK_ROLE_ID, ServerConfig};
use crate::db::channels::{self, Rule, SidebarItem};
use crate::db::roles;

pub type Permission = &'static str;

pub const PERMISSIONS: &[Permission] = &[
    "read_messages", "send_messages", "send_direct_messages", "create_groups", "edit_own_messages",
    "delete_own_messages", "attach_files", "add_reactions", "use_external_emojis", "report_messages",
    "use_link_previews", "mention_everyone", "join_voice", "speak", "share_video", "share_screen", "open_private_browser",
    "open_public_browser", "join_browser", "use_browser", "navigate_browser", "manage_browser_tabs",
    "edit_browser_favorites", "clear_browser_data", "start_calls",
    "change_nickname", "set_activity", "change_avatar", "upload_avatar_image", "upload_banner_image",
    "view_members", "create_invite", "manage_invites", "manage_messages", "kick_members", "ban_members",
    "view_bans", "mute_members", "deafen_members", "disconnect_members", "view_reports", "manage_reports",
    "manage_join_requests", "manage_channels", "manage_sidebar", "manage_emojis", "manage_webhooks",
    "manage_roles", "manage_bots", "manage_server", "replace_identity", "view_audit_log",
    "view_server_status", "view_diagnostics",
];

pub const CHANNEL_PERMISSIONS: &[Permission] = &[
    "read_messages", "send_messages", "edit_own_messages", "delete_own_messages", "attach_files",
    "add_reactions", "report_messages", "use_link_previews", "mention_everyone", "manage_messages",
    "join_voice", "speak", "share_video", "share_screen", "open_private_browser", "open_public_browser", "join_browser",
    "use_browser", "navigate_browser", "manage_browser_tabs", "edit_browser_favorites", "clear_browser_data",
];

pub const OWNER_ROLE_ID: &str = "owner";
pub const BOT_ROLE_ID: &str = "bot";

pub fn normalize(v: &Value) -> Vec<Permission> {
    let Value::Array(a) = v else { return Vec::new() };
    PERMISSIONS.iter().copied().filter(|p| a.iter().any(|e| e.as_str() == Some(p))).collect()
}

pub fn parse_permissions(raw: Option<&str>) -> Vec<Permission> {
    raw.and_then(|s| serde_json::from_str(s).ok()).map(|v| normalize(&v)).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    pub role_id: String,
    pub role_ids: Vec<String>,
    pub rank: i64,
    pub permissions: Vec<Permission>,
    pub is_owner: bool,
    // Made or claimed the server. Only they choose the other owners, and nobody acts on them.
    pub is_main_owner: bool,
    // Rules they haven't agreed to yet. Until then `HELD_BACK` is off, whatever a role says.
    pub gate: Option<crate::readme::Gate>,
}

impl Standing {
    fn none() -> Self {
        Self { role_id: FALLBACK_ROLE_ID.into(), role_ids: vec![FALLBACK_ROLE_ID.into()], rank: 0, permissions: Vec::new(), is_owner: false, is_main_owner: false, gate: None }
    }

    pub fn has(&self, p: &str) -> bool {
        self.permissions.contains(&p)
    }
}

fn default_role_for_tier(tier: Tier, cfg: Option<&ServerConfig>) -> String {
    match (cfg, tier) {
        (None, _) => FALLBACK_ROLE_ID.into(),
        (Some(c), Tier::Local) => c.default_role_local.clone(),
        (Some(c), _) => c.default_role_account.clone(),
    }
}

fn gryt_id_of(db: &Connection, server_user_id: &str) -> rusqlite::Result<Option<String>> {
    Ok(members::user_by_server_id(db, server_user_id)?.map(|u| u.gryt_user_id))
}

pub fn effective_standing(db: &Connection, server_user_id: &str, gryt_user_id: Option<&str>) -> Standing {
    compute(db, server_user_id, gryt_user_id).unwrap_or_else(|_| Standing::none())
}

// A failed read counts as outranking everyone, so a kick or ban is refused rather than let through.
pub(crate) fn owns(db: &Connection, p: &crate::auth::tokens::TokenPayload) -> bool {
    effective_standing(db, &p.server_user_id, Some(&p.gryt_user_id)).is_owner
}

pub(crate) fn rank_of(db: &Connection, server_user_id: &str) -> i64 {
    compute(db, server_user_id, None).map_or(i64::MAX, |s| s.rank)
}

fn compute(db: &Connection, server_user_id: &str, gryt_user_id: Option<&str>) -> rusqlite::Result<Standing> {
    let subject = match gryt_user_id {
        Some(g) => g.to_string(),
        None => gryt_id_of(db, server_user_id)?.unwrap_or_default(),
    };
    if subject.starts_with(BOT_SUB_PREFIX) {
        return Ok(match roles::bot_grant(db, &subject)? {
            Some(b) if b.approved => Standing { role_id: BOT_ROLE_ID.into(), role_ids: vec![BOT_ROLE_ID.into()], rank: b.rank, permissions: b.granted, is_owner: false, is_main_owner: false, gate: None },
            _ => Standing::none(),
        });
    }

    let cfg = members::server_config(db)?;
    let owner = cfg.as_ref().and_then(|c| c.owner_gryt_user_id.clone()).filter(|o| !o.is_empty());
    let mut subject_id = gryt_user_id.filter(|g| !g.is_empty()).map(String::from);
    if subject_id.is_none() && owner.is_some() {
        subject_id = gryt_id_of(db, server_user_id)?;
    }
    let is_main_owner = owner.is_some() && subject_id.as_deref().is_some_and(|s| !s.is_empty()) && owner == subject_id;

    let mut role_ids = Vec::new();
    for r in members::member_roles(db, server_user_id)? {
        if roles::role_definition(db, &r)?.is_some() {
            role_ids.push(r);
        }
    }
    if is_main_owner && !role_ids.iter().any(|r| r == OWNER_ROLE_ID) {
        role_ids.insert(0, OWNER_ROLE_ID.into());
    }
    if role_ids.is_empty() {
        let tier_subject = match subject_id.filter(|s| !s.is_empty()) {
            Some(s) => s,
            None => gryt_id_of(db, server_user_id)?.unwrap_or_default(),
        };
        role_ids.push(default_role_for_tier(tier_of(&tier_subject), cfg.as_ref()));
    }

    let mut defs = Vec::new();
    for r in &role_ids {
        if let Some(d) = roles::role_definition(db, r)? {
            defs.push(d);
        }
    }
    if defs.is_empty() {
        if is_main_owner {
            return Ok(Standing { role_id: OWNER_ROLE_ID.into(), role_ids: vec![OWNER_ROLE_ID.into()], rank: 9007199254740991, permissions: PERMISSIONS.to_vec(), is_owner: true, is_main_owner: true, gate: None });
        }
        return Ok(Standing::none());
    }
    defs.sort_by(|a, b| b.rank.cmp(&a.rank));
    let mut permissions: Vec<Permission> = Vec::new();
    for p in defs.iter().flat_map(|d| d.permissions.iter()) {
        if !permissions.contains(p) {
            permissions.push(p);
        }
    }
    let mut st = Standing {
        role_id: defs[0].role_id.clone(),
        role_ids: defs.iter().map(|d| d.role_id.clone()).collect(),
        rank: defs.iter().map(|d| d.rank).max().unwrap(),
        permissions,
        is_owner: is_main_owner || role_ids.iter().any(|r| r == OWNER_ROLE_ID),
        is_main_owner,
        gate: None,
    };
    st.gate = crate::readme::gate(db, server_user_id, &st)?;
    if st.gate.is_some() {
        st.permissions.retain(|p| !crate::readme::HELD_BACK.contains(p));
    }
    Ok(st)
}

pub struct Rules {
    by_scope: HashMap<String, Vec<Rule>>,
    scope_by_channel: Vec<(String, Option<String>)>,
}

impl Rules {
    pub fn read(db: &Connection) -> rusqlite::Result<Self> {
        let scopes = channels::resolve_scopes(&channels::list_channels(db)?, &channels::list_sidebar_items(db)?);
        let scope_by_channel = scopes.into_iter().map(|(id, r)| (id, r.scope_id.filter(|s| !s.is_empty()))).collect();
        Ok(Self { by_scope: channels::all_permission_rules(db)?, scope_by_channel })
    }

    fn scope_of(&self, channel_id: &str) -> Option<Option<&str>> {
        self.scope_by_channel.iter().find(|(id, _)| id == channel_id).map(|(_, s)| s.as_deref())
    }

    pub(crate) fn allows(&self, channel_id: &str, st: &Standing, p: &str) -> bool {
        self.allows_scope(self.scope_of(channel_id).flatten(), st, p)
    }

    fn allows_scope(&self, scope: Option<&str>, st: &Standing, p: &str) -> bool {
        let held_back = st.gate.is_some() && crate::readme::HELD_BACK.contains(&p);
        st.is_owner || (!held_back && scope.and_then(|s| self.verdict(s, &st.role_ids, p)).unwrap_or(st.has(p)))
    }

    fn verdict(&self, scope_id: &str, role_ids: &[String], p: &str) -> Option<bool> {
        let rules = self.by_scope.get(scope_id)?;
        let mine = rules.iter().filter(|r| r.permission == p && role_ids.contains(&r.role_id));
        let (mut allow, mut deny) = (false, false);
        for r in mine {
            if r.allow { allow = true } else { deny = true }
        }
        if allow { Some(true) } else if deny { Some(false) } else { None }
    }
}

fn unjoined(server_user_id: Option<&str>) -> bool {
    server_user_id.is_none_or(|s| s.is_empty() || s.starts_with("temp_"))
}

pub fn may_in_channel(db: &Connection, channel_id: &str, server_user_id: Option<&str>, p: Permission, gryt_user_id: Option<&str>) -> bool {
    if unjoined(server_user_id) {
        return false;
    }
    let Ok(rules) = Rules::read(db) else { return false };
    let st = effective_standing(db, server_user_id.unwrap(), gryt_user_id);
    rules.allows(channel_id, &st, p)
}

pub fn channel_permissions_by_channel(db: &Connection, server_user_id: Option<&str>, gryt_user_id: Option<&str>) -> Vec<(String, Vec<Permission>)> {
    if unjoined(server_user_id) {
        return Vec::new();
    }
    let Ok(rules) = Rules::read(db) else { return Vec::new() };
    let st = effective_standing(db, server_user_id.unwrap(), gryt_user_id);
    rules
        .scope_by_channel
        .iter()
        .map(|(id, scope)| (id.clone(), CHANNEL_PERMISSIONS.iter().copied().filter(|p| rules.allows_scope(scope.as_deref(), &st, p)).collect()))
        .collect()
}

pub fn keeps_empty_folders(db: &Connection, server_user_id: Option<&str>, gryt_user_id: Option<&str>) -> bool {
    if unjoined(server_user_id) {
        return false;
    }
    let st = effective_standing(db, server_user_id.unwrap(), gryt_user_id);
    st.is_owner || st.has("manage_channels")
}

pub fn visible_sidebar_items(items: &[SidebarItem], visible: &HashSet<&str>, keep_empty_folders: bool) -> Vec<SidebarItem> {
    let shown = |it: &&SidebarItem| it.kind != "channel" || it.channel_id.as_deref().is_none_or(|c| c.is_empty() || visible.contains(c));
    let kept: Vec<SidebarItem> = items.iter().filter(shown).cloned().collect();
    if keep_empty_folders {
        return kept;
    }
    let filled: HashSet<&str> = kept
        .iter()
        .filter(|it| it.kind == "channel" && it.channel_id.as_deref().is_some_and(|c| !c.is_empty()))
        .filter_map(|it| it.parent_item_id.as_deref().filter(|p| !p.is_empty()))
        .collect();
    kept.iter().filter(|it| it.kind != "folder" || filled.contains(it.item_id.as_str())).cloned().collect()
}

pub fn may_view_channel(db: &Connection, channel_id: &str, sid: &str, gryt: Option<&str>) -> rusqlite::Result<bool> {
    if unjoined(Some(sid)) {
        return Ok(false);
    }
    if Rules::read(db)?.scope_of(channel_id).is_none() {
        return Ok(true);
    }
    Ok(may_in_channel(db, channel_id, Some(sid), "read_messages", gryt))
}

pub fn channel_readers(db: &Connection, channel_id: &str, people: &[(String, String)]) -> Vec<(String, Vec<String>)> {
    let Ok(rules) = Rules::read(db) else { return Vec::new() };
    let scope = rules.scope_of(channel_id).flatten();
    people
        .iter()
        .filter(|(sid, _)| !unjoined(Some(sid)))
        .filter_map(|(sid, gryt)| {
            let st = effective_standing(db, sid, Some(gryt));
            let may = st.is_owner || scope.and_then(|s| rules.verdict(s, &st.role_ids, "read_messages")).unwrap_or(st.has("read_messages"));
            may.then(|| (sid.clone(), st.role_ids))
        })
        .collect()
}

pub fn scoped_channel_ids(db: &Connection) -> Option<HashSet<String>> {
    let rules = Rules::read(db).ok()?;
    Some(rules.scope_by_channel.into_iter().filter(|(_, s)| s.is_some()).map(|(id, _)| id).collect())
}

pub fn visible_channel_ids(db: &Connection, server_user_id: Option<&str>, gryt_user_id: Option<&str>) -> HashSet<String> {
    channel_permissions_by_channel(db, server_user_id, gryt_user_id).into_iter().filter(|(_, l)| l.contains(&"read_messages")).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_rank_read_outranks_everyone() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        assert_eq!(super::rank_of(&db, "u1"), i64::MAX);
    }

    use serde_json::{Value, json};

    // The corpora come from the TS server, which has no browser.
    fn as_ts(held: &[super::Permission]) -> Vec<super::Permission> {
        held.iter().copied().filter(|p| !p.contains("browser")).collect()
    }

    #[test]
    fn every_permission_has_a_label_and_a_group() {
        use gryt_core::permission_labels::{GROUPS, LABELS};
        for p in super::PERMISSIONS {
            assert!(LABELS.iter().any(|l| l.0 == *p) && GROUPS.iter().any(|g| g.2.contains(p)), "{p}");
        }
    }

    #[test]
    fn standing_matches_ts_step_by_step() {
        let d: Value = serde_json::from_str(include_str!("standing_corpus.json")).unwrap();
        let dir = std::env::temp_dir().join(format!("gryt-standing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        for s in d["steps"].as_array().unwrap() {
            if let Some(sql) = s["sql"].as_str() {
                db.execute_batch(sql).unwrap();
                continue;
            }
            let sid = s["serverUserId"].as_str().unwrap();
            let st = super::effective_standing(&db, sid, s["grytUserId"].as_str());
            let got = json!({ "roleId": st.role_id, "roleIds": st.role_ids, "rank": st.rank, "permissions": as_ts(&st.permissions), "isOwner": st.is_main_owner });
            assert_eq!(got, s["standing"], "{sid} {:?}", s["grytUserId"]);
        }
    }

    #[test]
    fn channels_scopes_and_channel_permissions_match_ts() {
        use crate::db::channels::{list_channels, list_sidebar_items, resolve_scopes};
        let d: Value = serde_json::from_str(include_str!("channel_corpus.json")).unwrap();
        let dir = std::env::temp_dir().join(format!("gryt-channels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        for sql in d["steps"].as_array().unwrap() {
            db.execute_batch(sql.as_str().unwrap()).unwrap();
        }
        let channels = list_channels(&db).unwrap();
        let got: Vec<Value> = channels.iter().map(|c| json!({
            "channel_id": c.channel_id, "name": c.name, "type": c.kind, "position": c.position, "description": c.description,
            "require_push_to_talk": c.require_push_to_talk, "disable_rnnoise": c.disable_rnnoise, "max_bitrate": c.max_bitrate,
            "esports_mode": c.esports_mode, "text_in_voice": c.text_in_voice, "layout": c.layout, "automated": c.automated,
            "default_notification": c.default_notification, "forum_tags": c.forum_tags, "permission_scope_id": c.permission_scope_id,
            "follows_folder": c.follows_folder, "level": c.notification_level(),
        })).collect();
        assert_eq!(Value::Array(got), d["channels"]);
        let items = list_sidebar_items(&db).unwrap();
        let got: Vec<Value> = items.iter().map(|i| json!({
            "item_id": i.item_id, "kind": i.kind, "position": i.position, "channel_id": i.channel_id, "spacer_height": i.spacer_height,
            "label": i.label, "parent_item_id": i.parent_item_id, "permission_scope_id": i.permission_scope_id,
        })).collect();
        assert_eq!(Value::Array(got), d["items"]);
        let got: Vec<Value> = resolve_scopes(&channels, &items).into_iter()
            .map(|(id, r)| json!([id, { "scopeId": r.scope_id, "folderId": r.folder_id, "followsFolder": r.follows_folder }])).collect();
        assert_eq!(Value::Array(got), d["scopes"]);

        let asks = d["asks"].as_array().unwrap();
        for p in d["people"].as_array().unwrap() {
            let (sid, gryt) = (p["sid"].as_str(), p["gryt"].as_str());
            let held = super::channel_permissions_by_channel(&db, sid, gryt);
            let as_ts: Vec<_> = held.iter().map(|(id, l)| (id, as_ts(l))).collect();
            assert_eq!(json!(as_ts), p["held"], "{sid:?} held");
            let keep = super::keeps_empty_folders(&db, sid, gryt);
            assert_eq!(json!(keep), p["keep"], "{sid:?} keep");
            let may: Vec<bool> = asks.iter().map(|a| {
                let perm = super::CHANNEL_PERMISSIONS.iter().find(|x| **x == a[1]).unwrap();
                super::may_in_channel(&db, a[0].as_str().unwrap(), sid, perm, gryt)
            }).collect();
            assert_eq!(json!(may), p["may"], "{sid:?} may");
            let visible = held.iter().filter(|(_, l)| l.contains(&"read_messages")).map(|(id, _)| id.as_str()).collect();
            let shown: Vec<String> = super::visible_sidebar_items(&items, &visible, keep).into_iter().map(|i| i.item_id).collect();
            assert_eq!(json!(shown), p["sidebar"], "{sid:?} sidebar");
        }
    }
}
