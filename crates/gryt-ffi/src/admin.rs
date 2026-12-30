use gryt_core::lang::tr;
use std::sync::Mutex;

use gryt_core::member_facts::{RoleSummary, BAN_DURATIONS};
use gryt_core::protocol::stamp_ms;
use gryt_core::server_confirm as sc;
use gryt_core::server_overview::JoinPolicy;
use gryt_core::server_settings as ss;
use gryt_core::session::Command;
use gryt_core::{confirm_phrase, invites as inv, report_user};
use gryt_session::state::ServerState;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::now_ms;

pub const COMMANDS: &[&str] = &["folder_save", "folder_move", "sidebar_move", "storage_overview", "server_settings", "server_setting", "settings_page", "folder_new", "folder_name", "folder_place", "folder_delete", "report_resolve", "user_report_resolve", "join_request_decide", "bot_policy", "bot_tick", "bot_create", "bot_token_seen", "bot_approve", "bot_decline", "bot_revoke", "invites", "invite_create", "invite_revoke", "bans", "unban", "member_actions", "kick", "ban", "server_mute", "server_deafen", "voice_disconnect", "report_user", "member_roles", "member_role"];

pub fn handle(commands: &UnboundedSender<Command>, state: &Mutex<ServerState>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let field = |key: &str| command.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |key: &str, or: bool| command.get(key).and_then(Value::as_bool).unwrap_or(or);
    let send = |c: Command| {
        let _ = commands.send(c);
        None
    };
    let kind = command["type"].as_str().unwrap_or_default();
    let refuse = |what: &str| Some(json!({ "type": "error", "message": format!("{kind} needs {what}") }));
    match (kind, text("server_user_id")) {
        ("folder_save" | "folder_move" | "sidebar_move", _) => {
            let st = state.lock().expect("state");
            match super::sidebar::edit(&st, command) {
                Some(c) => send(c),
                None => refuse("a valid folder change and Manage channels permission"),
            }
        }
        ("storage_overview", _) => {
            if can_view_storage(&state.lock().expect("state")) {
                send(Command::StorageOverview)
            } else {
                Some(json!({ "type": "storage_error", "message": tr("Manage server permission required.") }))
            }
        }
        ("server_setting", _) => match crate::settings_form::save(&mut state.lock().expect("state"), command["key"].as_str().unwrap_or_default(), &command["value"]) {
            Ok(Some(save)) => send(save),
            Ok(None) => None,
            Err(message) => Some(json!({ "type": "chat_error", "message": message })),
        },
        ("settings_page", _) if command["value"] == "folders" => Some(crate::folders::view(&state.lock().expect("state"))),
        (kind, _) if crate::folders::COMMANDS.contains(&kind) => crate::folders::change(&state.lock().expect("state"), command).map_or_else(|| Some(json!({ "type": "chat_error", "message": tr("That folder couldn\u{2019}t be changed. Your role may not allow it.") })), send),
        ("settings_page", _) => crate::moderation_pages::load(command["value"].as_str().unwrap_or_default()).map_or_else(|| refuse("a page"), send),
        ("bot_create", _) if field("value").trim().is_empty() => Some(json!({ "type": "chat_error", "message": tr(gryt_core::bots::NAME_LABEL) })),
        ("bot_tick" | "bot_token_seen", _) => crate::moderation_pages::tick(&mut state.lock().expect("state"), command),
        ("report_resolve" | "user_report_resolve" | "join_request_decide" | "bot_policy" | "bot_create" | "bot_approve" | "bot_decline" | "bot_revoke", _) => match crate::moderation_pages::decide(&state.lock().expect("state"), command) {
            Some(c) => send(c),
            None => Some(json!({ "type": "chat_error", "message": tr("Somebody has already answered that one.") })),
        },
        ("server_settings", _) => send(Command::GetServerSettings),
        ("invites", _) => {
            let _ = commands.send(Command::ListRoleDefinitions);
            send(Command::ListInvites)
        }
        ("invite_create", _) => {
            let draft = inv::Draft { infinite: flag("infinite", false), max_uses: field("max_uses"), expires_in_hours: field("expires_in_hours"), custom_code: inv::filter_code_input(&field("custom_code")), note: field("note"), grants_role: field("grants_role") };
            send(Command::CreateInvite(inv::create_payload(&draft)))
        }
        ("invite_revoke", _) => text("code").map_or_else(|| refuse("a code"), |code| send(Command::RevokeInvite(code))),
        ("bans", _) => send(Command::ListBans),
        ("unban", _) => text("gryt_user_id").map_or_else(|| refuse("a gryt_user_id"), |gryt_user_id| send(Command::Unban { gryt_user_id })),
        ("member_roles", _) => {
            let _ = commands.send(Command::ListRoleDefinitions);
            send(Command::ListMemberRoles)
        }
        ("member_role", Some(server_user_id)) => match text("role") {
            Some(role) => send(Command::MemberRole { add: flag("add", true), server_user_id, role }),
            None => refuse("a role"),
        },
        ("member_actions", Some(id)) => Some(member_actions(&state.lock().expect("state"), &id)),
        ("kick", Some(target_server_user_id)) => send(Command::Kick { target_server_user_id, reason: sc::reason(&field("reason")) }),
        ("ban", Some(target_server_user_id)) => {
            let known = state.lock().expect("state").members.iter().find(|m| m.id == target_server_user_id).map(|m| m.name.clone());
            if !confirm_phrase::phrase_matches(&field("phrase"), known.or(text("name")).as_deref()) {
                return Some(json!({ "type": "error", "message": "ban needs the name typed to confirm" }));
            }
            let duration = text("duration").unwrap_or_else(|| BAN_DURATIONS[sc::DEFAULT_DURATION].0.into());
            let Some(&(_, _, expires_in_minutes)) = BAN_DURATIONS.iter().find(|d| d.0 == duration) else { return refuse("a duration from 1h, 1d, 7d, 30d or permanent") };
            let reason = sc::reason(&field("reason").chars().take(sc::REASON_MAX).collect::<String>());
            send(Command::Ban { target_server_user_id, reason, expires_in_minutes, delete_content: flag("delete_content", true), revoke_invite: false })
        }
        ("server_mute", Some(target_server_user_id)) => send(Command::ServerMute { target_server_user_id, muted: flag("muted", true) }),
        ("server_deafen", Some(target_server_user_id)) => send(Command::ServerDeafen { target_server_user_id, deafened: flag("deafened", true) }),
        ("voice_disconnect", Some(target_server_user_id)) => send(Command::DisconnectFromVoice { target_server_user_id }),
        ("report_user", Some(server_user_id)) => {
            let reason = field("reason");
            if !report_user::can_submit(&reason) {
                return refuse(&format!("a reason of 1 to {} characters", report_user::REASON_MAX));
            }
            state.lock().expect("state").report_waiting.start(&server_user_id, now_ms());
            send(Command::ReportUser { server_user_id, reason: reason.trim().to_string() })
        }
        (_, _) => refuse("a server_user_id"),
    }
}

pub fn holds(st: &ServerState, permission: &str) -> bool {
    st.permissions.iter().any(|p| p == permission)
}

pub fn can_view_storage(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && holds(st, "manage_server"))
}

pub fn storage_overview(overview: &gryt_core::storage::Overview) -> Value {
    use gryt_core::{discord_import::format_file_size as size, storage};
    let kinds: Vec<_> = storage::kinds(overview).into_iter()
        .map(|(kind, bytes)| json!({"label": storage::kind_label(kind), "size": size(bytes)})).collect();
    let channels: Vec<_> = overview.channels.iter()
        .map(|c| json!({"label": storage::channel_label(c), "size": size(c.bytes), "files": c.files})).collect();
    json!({"type": "storage_overview", "used": size(overview.used), "limit": overview.limit.map(size), "kinds": kinds, "channels": channels, "page": crate::moderation_pages::storage(overview)})
}

pub fn rights(st: &ServerState) -> Value {
    let has = |p: &str| holds(st, p);
    let tabs: Vec<Value> = ss::visible(st.permissions_known, &has, false)
        .iter()
        .map(|t| json!({ "value": t.value, "label": tr(t.label), "pages": ss::pages(st.permissions_known, &has, t).iter().map(|p| json!({ "value": p.value, "label": tr(p.label) })).collect::<Vec<_>>() }))
        .collect();
    json!({ "type": "rights", "role": st.role, "owner": st.is_owner, "permissions": st.permissions_known.then_some(&st.permissions), "tabs": tabs, "forms": crate::moderation_pages::rows(st), "agree_first": st.agree_first.as_ref().map(|g| json!({ "channel_id": g.channel_id, "page_id": g.page_id })) })
}

// What the server's name stands on: its banner, or its own colour with a readable ink.
fn look(o: &gryt_session::state::Overview, host: &str, secure: bool) -> Value {
    let root = format!("{}://{host}", if secure { "https" } else { "http" });
    let version = o.banner.clone().flatten();
    let video = version.as_deref().filter(|v| gryt_core::server_overview::art_is_video(v)).map(|v| format!("{root}/banner/video?v={v}"));
    let colour = o.banner_colour.as_deref().filter(|_| version.is_none()).and_then(gryt_core::links::parse_hex).map(|c| format!("#{c:06x}"));
    let ink = colour.as_deref().map(gryt_core::theme::editor::readable_on);
    json!({ "banner": version.map(|v| format!("{root}/banner?v={v}")), "video": video, "colour": colour, "ink": ink })
}

pub fn settings(st: &ServerState, host: &str, secure: bool, saved: bool) -> Value {
    let o = &st.overview;
    json!({ "type": "server_settings", "saved": saved, "name": o.display_name, "description": o.description, "system_channel": o.system_channel, "message_count": o.message_count, "join": o.join.as_str(), "link": inv::invite_link(host, None), "look": look(o, host, secure), "pages": crate::settings_form::pages(st, &format!("{}://{host}", if secure { "https" } else { "http" })) })
}

pub fn invites(st: &ServerState, host: &str) -> Value {
    let now = now_ms();
    let invites: Vec<Value> = st
        .invites
        .iter()
        .map(|i| json!({ "code": i.code, "line": inv::uses_line(i, stamp_ms(i.expires_at.as_ref()), now), "note": i.note, "revoked": i.revoked, "link": inv::invite_link(host, Some(&i.code)) }))
        .collect();
    let intro = if st.overview.join == JoinPolicy::Open { tr(inv::INTRO_OPEN) } else { tr(inv::INTRO_INVITE_ONLY) };
    let roles: Vec<Value> = st.invite_roles.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    json!({ "type": "invites", "intro": intro, "invites": invites, "roles": roles })
}

pub fn bans(st: &ServerState) -> Value {
    let bans: Vec<Value> = st
        .bans
        .iter()
        .map(|b| {
            let by = b.banned_by_nickname.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| b.banned_by_server_user_id.clone());
            json!({ "id": b.gryt_user_id, "nickname": b.nickname, "reason": b.reason, "by": by, "created_ms": stamp_ms(b.created_at.as_ref()), "expires_ms": stamp_ms(b.expires_at.as_ref()) })
        })
        .collect();
    json!({ "type": "bans", "loaded": st.bans_loaded, "bans": bans })
}

pub fn member_roles(st: &ServerState) -> Value {
    let roles: Vec<Value> = st.roles.iter().map(|r| json!({ "id": r.id, "name": r.name, "rank": r.rank, "color": r.color })).collect();
    let held: Vec<Value> = st.members.iter().map(|m| json!({ "id": m.id, "roles": their_roles(st, &m.id) })).collect();
    json!({ "type": "member_roles", "roles": roles, "held": held, "mine": st.role })
}

fn their_roles(st: &ServerState, id: &str) -> Vec<String> {
    st.member_roles.get(id).cloned().or_else(|| st.members.iter().find(|m| m.id == id).map(|m| m.roles.clone())).unwrap_or_default()
}

fn member_actions(st: &ServerState, id: &str) -> Value {
    let roles: Vec<RoleSummary> = st.roles.iter().map(|r| RoleSummary { id: r.id.clone(), name: r.name.clone(), rank: r.rank }).collect();
    let theirs = their_roles(st, id);
    let client = st.clients.iter().find(|c| c.server_user_id == id);
    let (disconnect, voice, removal) = sc::items(&sc::Input {
        is_self: id == st.me,
        in_voice: client.is_some_and(|c| c.has_joined_channel),
        server_muted: client.is_some_and(|c| c.is_server_muted),
        server_deafened: client.is_some_and(|c| c.is_server_deafened),
        permissions: &st.permissions,
        roles: &roles,
        my_role: (!st.role.is_empty()).then_some(st.role.as_str()),
        their_roles: &theirs,
    });
    let items: Vec<Value> = disconnect
        .into_iter()
        .chain(voice)
        .chain(removal)
        .map(|item| {
            let (kind, on) = match item {
                sc::Item::Disconnect => ("disconnect", None),
                sc::Item::Mute { muted } => ("mute", Some(muted)),
                sc::Item::Deafen { deafened } => ("deafen", Some(deafened)),
                sc::Item::Kick => ("kick", None),
                sc::Item::Ban => ("ban", None),
            };
            json!({ "kind": kind, "label": item.label(), "danger": item.danger(), "on": on })
        })
        .collect();
    let report = id != st.me && st.can("report_messages");
    json!({ "type": "member_actions", "id": id, "items": items, "report": report })
}

#[cfg(test)]
mod tests {
    #[test]
    fn storage_summary_excludes_file_details_and_keeps_unknown_quota() {
        let mut overview = gryt_core::storage::Overview { used: 2048, ..Default::default() };
        overview.files.push(gryt_core::storage::File::default());
        let summary = super::storage_overview(&overview);
        assert_eq!(summary["used"], "2.0 KB");
        assert!(summary["limit"].is_null());
        assert!(summary.get("files").is_none());
    }

    use super::*;
    use gryt_core::protocol::PublicClient;
    use tokio::sync::mpsc::unbounded_channel;

    fn moderator() -> ServerState {
        let mut st = ServerState { me: "me".into(), role: "mod".into(), permissions_known: true, permissions: ["kick_members", "ban_members", "mute_members", "view_bans"].map(String::from).to_vec(), ..Default::default() };
        st.roles = serde_json::from_value(json!([{ "id": "mod", "name": "Mod", "rank": 60 }])).unwrap();
        st.apply_members(serde_json::from_value(json!([{ "serverUserId": "bo", "nickname": "Bo", "role": "member", "status": "online" }, { "serverUserId": "boss", "nickname": "Boss", "role": "owner", "status": "online" }])).unwrap());
        st
    }

    #[test]
    fn a_moderator_gets_core_items_for_somebody_below_and_none_for_somebody_above() {
        let mut st = moderator();
        st.clients = vec![PublicClient { server_user_id: "bo".into(), has_joined_channel: true, is_server_muted: true, ..Default::default() }];
        let bo = member_actions(&st, "bo");
        let kinds: Vec<&str> = bo["items"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["mute", "kick", "ban"]);
        assert_eq!(bo["items"][0]["label"], "Remove server mute");
        assert_eq!(member_actions(&st, "boss")["items"], json!([]));
        assert_eq!(member_actions(&st, "me")["report"], false);
    }

    #[test]
    fn the_tabs_follow_the_permissions_the_server_sent() {
        let st = moderator();
        let tabs: Vec<String> = rights(&st)["tabs"].as_array().unwrap().iter().map(|t| t["value"].as_str().unwrap().to_string()).collect();
        assert_eq!(tabs, ["overview", "settings", "moderation"]);
        assert_eq!(rights(&ServerState::default())["permissions"], Value::Null);
    }

    #[test]
    fn a_ban_needs_the_typed_name_and_sends_the_picked_length() {
        let (tx, mut rx) = unbounded_channel();
        let st = Mutex::new(moderator());
        let ban = |phrase: &str| handle(&tx, &st, &json!({ "type": "ban", "server_user_id": "bo", "name": "Bo", "phrase": phrase, "duration": "1d", "reason": "  spam " }));
        assert_eq!(ban("nope").unwrap()["type"], "error");
        assert_eq!(handle(&tx, &st, &json!({ "type": "ban", "server_user_id": "bo", "phrase": "" })).unwrap()["type"], "error");
        assert_eq!(handle(&tx, &st, &json!({ "type": "ban", "server_user_id": "bo", "phrase": "bo", "duration": "1 day" })).unwrap()["type"], "error");
        assert!(rx.try_recv().is_err());
        assert!(ban(" bo ").is_none());
        assert_eq!(rx.try_recv().unwrap(), Command::Ban { target_server_user_id: "bo".into(), reason: Some("spam".into()), expires_in_minutes: Some(1440), delete_content: true, revoke_invite: false });
    }

    #[test]
    fn an_invite_is_made_from_cores_draft_and_a_report_needs_a_reason() {
        let (tx, mut rx) = unbounded_channel();
        let st = Mutex::new(moderator());
        assert!(handle(&tx, &st, &json!({ "type": "invite_create", "max_uses": "5000", "custom_code": "Hi there!" })).is_none());
        let Command::CreateInvite(payload) = rx.try_recv().unwrap() else { panic!("not an invite") };
        assert_eq!((payload["maxUses"].clone(), payload["customCode"].clone()), (json!(1000), json!("hithere")));
        assert_eq!(handle(&tx, &st, &json!({ "type": "report_user", "server_user_id": "bo", "reason": "   " })).unwrap()["type"], "error");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_banner_hides_the_colour_and_only_a_moving_one_has_a_video() {
        let mut o = gryt_session::state::Overview { banner_colour: Some("#FFEE88".into()), ..Default::default() };
        let plain = super::look(&o, "h", true);
        assert_eq!((plain["colour"].as_str(), plain["banner"].is_null()), (Some("#ffee88"), true));
        assert!(plain["ink"].is_string());
        o.banner = Some(Some("7".into()));
        let still = super::look(&o, "h", false);
        assert_eq!((still["banner"].as_str(), still["video"].is_null(), still["colour"].is_null()), (Some("http://h/banner?v=7"), true, true));
        o.banner = Some(Some("8-video".into()));
        assert_eq!(super::look(&o, "h", true)["video"], "https://h/banner/video?v=8-video");
    }
}
