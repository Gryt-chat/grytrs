use gryt_core::trn;
use gryt_core::trf;
use gryt_core::lang::{Msg, msg, tr};
use gryt_core::bots::{self as b, Policy, Status};
use gryt_core::protocol::{ms_to_iso, stamp_ms, Attachment, BotEntry};
use gryt_core::reports::{self as rp, MessageAction, UserAction};
use gryt_core::session::Command;
use gryt_core::{moderation as md, server_settings as ss};
use gryt_session::state::ServerState;
use serde_json::{json, Value};

use crate::settings_form::{note, section};

// The pages that ask the server for their contents, where the phones have a row for them.
const PAGES: [(&str, Msg, Msg); 9] = [
    ("roles", msg("Roles"), msg("Who may do what")),
    ("emoji", msg("Emoji"), msg("This server\u{2019}s own emoji")),
    ("reports", rp::TITLE, msg("Messages and people somebody reported")),
    ("waiting", msg("Waiting"), msg("People asking to be let in")),
    ("audit", msg("Audit log"), msg("What moderators and admins have done")),
    ("bots", msg("Bots"), msg("Which bots are here, and what they may do")),
    ("webhooks", msg("Webhooks"), msg("Links that let other services post here")),
    ("storage", msg("Storage"), msg("What the files here take up")),
    ("folders", msg("Folders"), msg("Group channels, and who may see them")),
];

pub fn rows(st: &ServerState) -> Vec<Value> {
    let has = |p: &str| crate::admin::holds(st, p);
    let open: Vec<&str> = ss::visible(st.permissions_known, &has, false).iter().flat_map(|t| ss::pages(st.permissions_known, &has, t)).map(|p| p.value).collect();
    let shown = |value: &str| match value {
        "storage" => crate::admin::can_view_storage(st),
        "roles" => st.is_owner || has("manage_roles"),
        "emoji" => st.is_owner || has("manage_emojis"),
        "folders" => crate::sidebar::can_move(st) && !st.sidebar.is_empty(),
        value => open.contains(&value),
    };
    PAGES.iter().filter(|(value, ..)| shown(value)).map(|(value, label, hint)| json!({ "value": value, "label": tr(*label), "hint": tr(*hint), "sections": [] })).collect()
}

pub fn load(value: &str) -> Option<Command> {
    match value {
        "reports" => Some(Command::ListReports),
        "waiting" => Some(Command::ListJoinRequests),
        "audit" => Some(Command::ListAudit),
        "bots" => Some(Command::ListBots),
        "storage" => Some(Command::StorageOverview),
        _ => None,
    }
}

pub fn page(value: &str, sections: Vec<Value>, toast: Option<String>) -> Value {
    let (value, label, hint) = PAGES.iter().find(|(v, ..)| *v == value).expect("a page of ours");
    json!({ "type": "settings_page", "toast": toast, "page": { "value": value, "label": tr(*label), "hint": tr(*hint), "sections": sections } })
}

pub fn cards(title: &str, cards: Vec<Value>) -> Value {
    json!({ "title": title, "parts": [], "cards": cards })
}

pub fn act(label: &str, danger: bool, command: Value, confirm: Option<(String, String, &str)>) -> Value {
    json!({ "label": label, "danger": danger, "command": command, "confirm": confirm.map(|(title, text, label)| json!({ "title": title, "text": text, "label": label })) })
}

pub fn storage(o: &gryt_core::storage::Overview) -> Value {
    use gryt_core::{discord_import::format_file_size as size, storage as so};
    let line = |label: String, size: String| note(&format!("{label} \u{b7} {size}"));
    let used = o.limit.map_or_else(|| size(o.used), |l| trf!("{done} of {total}", done = size(o.used), total = size(l)));
    let mut sections = vec![section(tr(so::SPACE_USED), std::iter::once(note(&used)).chain(so::kinds(o).into_iter().map(|(k, bytes)| line(so::kind_label(k).to_string(), size(bytes)))).collect())];
    if !o.channels.is_empty() {
        sections.push(section(tr(so::BIGGEST_CHANNELS), o.channels.iter().map(|c| line(so::channel_label(c).to_string(), trn!(c.files, "{size} in {count} file", "{size} in {count} files", size = size(c.bytes)))).collect()));
    }
    page("storage", sections, None)["page"].clone()
}

fn named(name: Option<&String>, id: &str, people: &[(String, String)]) -> String {
    name.filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| rp::live_name(id, people))
}

pub fn reports(st: &ServerState, url: &dyn Fn(&str, bool) -> String, toast: Option<String>) -> Value {
    let people: Vec<(String, String)> = st.members.iter().map(|m| (m.id.clone(), m.name.clone())).collect();
    let mut sections = vec![section("", vec![note(tr(rp::INTRO))])];
    if st.reports.is_empty() && st.user_reports.is_empty() {
        sections.push(section("", vec![note(tr(rp::NONE_PENDING))]));
    }
    let users: Vec<Value> = st
        .user_reports
        .iter()
        .map(|r| {
            let name = named(r.reported_nickname.as_ref(), &r.reported_server_user_id, &people);
            let answer = |label: &str, action: UserAction| {
                let confirm = (action != UserAction::Dismiss).then(|| (rp::user_confirm_title(action, &name), rp::user_confirm_description(action), if action == UserAction::Ban { tr("Ban") } else { tr("Kick") }));
                act(label, action != UserAction::Dismiss, json!({ "type": "user_report_resolve", "id": r.reported_server_user_id, "action": action.as_str() }), confirm)
            };
            let mut actions = vec![answer(tr("Dismiss"), UserAction::Dismiss)];
            actions.extend(crate::admin::holds(st, "kick_members").then(|| answer(tr("Kick"), UserAction::Kick)));
            actions.extend(crate::admin::holds(st, "ban_members").then(|| answer(tr("Ban"), UserAction::Ban)));
            let lines: Vec<Value> = r.reasons.iter().map(|e| json!({ "text": e.reason, "note": rp::reporter_name(e.reporter_nickname.as_deref(), &e.reporter_server_user_id, &people) })).collect();
            json!({ "id": r.reported_server_user_id, "title": name, "chips": [rp::count_chip(r.report_count)], "lines": lines, "actions": actions })
        })
        .collect();
    let messages: Vec<Value> = st
        .reports
        .iter()
        .map(|r| {
            let name = named(r.sender_nickname.as_ref(), &r.sender_server_user_id, &people);
            let answer = |label: &str, action: MessageAction| {
                let kind = rp::confirm_kind(action, r.unverified);
                let text = if kind == rp::Confirm::Ban { rp::ban_description(r.sender_nickname.as_deref()).0 } else { kind.description().to_string() };
                let confirm = (action != MessageAction::Approve).then(|| (kind.title().to_string(), text, kind.label()));
                act(label, action != MessageAction::Approve, json!({ "type": "report_resolve", "id": r.message_id, "action": action.as_str() }), confirm)
            };
            let known = r.enriched_attachments.clone().unwrap_or_default();
            let files: Vec<Attachment> = r.attachments.iter().flatten().enumerate().map(|(i, id)| known.get(i).cloned().flatten().unwrap_or_else(|| Attachment { file_id: id.clone(), ..Default::default() })).collect();
            let text = r.message_text.clone().filter(|t| !t.is_empty()).or_else(|| rp::is_empty_message(r).then(|| tr(rp::EMPTY_MESSAGE).to_string()));
            let mut chips = vec![rp::count_chip(r.report_count)];
            chips.extend(r.unverified.then(|| tr(rp::UNVERIFIED_CHIP).to_string()));
            let lines = [json!({ "text": text, "note": rp::reported_by(&r.reporters, &people) })];
            let actions = [answer(tr("Dismiss"), MessageAction::Approve), answer(if r.unverified { tr("Close") } else { tr("Delete") }, MessageAction::Delete), answer(tr("Ban"), MessageAction::DeleteAllAndBan)];
            json!({ "id": r.message_id, "title": name, "chips": chips, "lines": lines, "files": files.iter().map(|a| crate::file_json(a, url)).collect::<Vec<_>>(), "actions": actions })
        })
        .collect();
    if !users.is_empty() {
        sections.push(cards(&rp::section_label(true, users.len()), users));
    }
    if !messages.is_empty() {
        sections.push(cards(&rp::section_label(false, messages.len()), messages));
    }
    page("reports", sections, toast)
}

pub fn waiting(st: &ServerState, toast: Option<String>) -> Value {
    let requests: Vec<Value> = st
        .join_requests
        .iter()
        .map(|r| {
            let answer = |decision: md::Decision, label: &str| act(label, decision == md::Decision::Denied, json!({ "type": "join_request_decide", "id": r.gryt_user_id, "decision": decision.as_str() }), None);
            let lines: Vec<Value> = r.note.iter().filter(|n| !n.is_empty()).map(|n| json!({ "text": n, "note": null })).collect();
            json!({ "id": r.gryt_user_id, "title": r.nickname, "chips": [], "lines": lines, "actions": [answer(md::Decision::Approved, tr(md::LET_IN)), answer(md::Decision::Denied, tr(md::TURN_DOWN))] })
        })
        .collect();
    let mut sections = vec![section("", vec![note(&md::requests_note().0)])];
    sections.push(if requests.is_empty() { section("", vec![note(tr(md::NOBODY_WAITING))]) } else { cards(&md::waiting_count(true, requests.len()), requests) });
    page("waiting", sections, toast)
}

// The desktop shows an entry's details as JSON. A phone has room for a line of them.
fn details(meta: Option<&Value>) -> Option<String> {
    let Some(Value::Object(m)) = meta else { return md::audit_meta(meta) };
    let shown = m.iter().filter(|(_, v)| !v.is_null() && *v != "").map(|(k, v)| format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), str::to_string)));
    Some(shown.collect::<Vec<_>>().join(" \u{b7} ")).filter(|l| !l.is_empty())
}

pub fn audit(st: &ServerState) -> Value {
    let name = |id: &str| st.members.iter().find(|m| m.id == id).map(|m| m.name.clone());
    let rows: Vec<Value> = st
        .audit
        .iter()
        .map(|e| {
            let by = gryt_core::actor::describe(e.actor_server_user_id.as_deref(), None).label;
            let by = e.actor_server_user_id.as_deref().and_then(name).unwrap_or(by);
            let target = e.target.as_deref().map(|t| name(t).unwrap_or_else(|| t.to_string()));
            let meta: Vec<Value> = details(e.meta.as_ref()).map(|m| json!({ "text": null, "note": m })).into_iter().collect();
            json!({ "id": e.event_id, "title": md::audit_title(&e.action, target.as_deref()), "by": format!("by {by}"), "at": stamp_ms(e.created_at.as_ref()).map(ms_to_iso), "chips": [], "lines": meta, "actions": [] })
        })
        .collect();
    page("audit", if rows.is_empty() { vec![section("", vec![note(tr(md::NO_AUDIT))])] } else { vec![cards("", rows)] }, None)
}

fn permission(bot: &BotEntry, id: &str, on: bool) -> Value {
    let (label, text) = gryt_core::permission_labels::describe(id);
    json!({ "kind": "switch", "key": id, "label": label, "text": text, "on": on, "command": { "type": "bot_tick", "id": bot.registration_id, "permission": id } })
}

pub fn bots(st: &ServerState, toast: Option<String>) -> Value {
    let list = st.bots.as_deref().unwrap_or_default();
    let ask = |kind: &str, bot: &BotEntry| json!({ "type": kind, "id": bot.registration_id });
    let policy = json!({ "kind": "switch", "key": "policy", "label": tr(b::POLICY_TITLE), "on": st.bot_policy.is_on(), "command": { "type": "bot_policy" } });
    let mut sections = vec![section("", vec![note(tr(b::INTRO))]), section("", vec![policy, note(tr(b::POLICY_BODY))])];
    let waiting: Vec<Value> = list
        .iter()
        .filter(|bot| b::is_waiting(Status::parse(&bot.status), &bot.more))
        .map(|bot| {
            let more = Status::parse(&bot.status) == Status::Approved;
            let wanted = if more { &bot.more } else { &bot.requested };
            let ticked = st.bot_ticked.get(&bot.registration_id);
            let mut lines = vec![json!({ "text": null, "note": if wanted.is_empty() { tr(b::NOTHING_AT_ALL).to_string() } else { b::asking_for(wanted.len()) } })];
            lines.extend(more.then(|| json!({ "text": null, "note": trf!("It keeps: {permissions}", permissions = b::granted_line(&bot.granted)) })));
            let switches: Vec<Value> = wanted.iter().map(|p| permission(bot, p, ticked.is_some_and(|t| t.contains(p)))).collect();
            let title = if more { trf!(b::WANTS_MORE, name = bot.nickname) } else { bot.nickname.clone() };
            json!({ "id": format!("ask-{}", bot.registration_id), "title": title, "chips": [], "lines": lines, "parts": switches, "actions": [act(tr(b::APPROVE), false, ask("bot_approve", bot), None), act(tr(b::DECLINE), true, ask("bot_decline", bot), None)] })
        })
        .collect();
    let answered: Vec<Value> = list
        .iter()
        .filter(|bot| Status::parse(&bot.status) != Status::Pending)
        .map(|bot| {
            let state = b::settled_state(Status::parse(&bot.status), bot.awaiting_claim);
            let confirm = (trf!("Remove {name}?", name = bot.nickname), tr("It leaves the server and has to ask again to come back.").to_string(), tr("Remove"));
            json!({ "id": bot.registration_id, "title": bot.nickname, "by": state.trim_start_matches("\u{b7} "), "at": stamp_ms(bot.decided_at.as_ref()).map(ms_to_iso), "chips": [], "lines": [{ "text": null, "note": b::granted_line(&bot.granted) }], "actions": [act(tr("Remove"), true, ask("bot_revoke", bot), Some(confirm))] })
        })
        .collect();
    sections.push(if waiting.is_empty() { section(tr(b::WAITING_TITLE), vec![note(tr(b::NOTHING_WAITING))]) } else { cards(tr(b::WAITING_TITLE), waiting) });
    let create = json!({ "kind": "form", "key": "bot", "label": tr(b::NAME_LABEL), "placeholder": tr(b::NAME_PLACEHOLDER), "text": tr(b::CREATE), "command": { "type": "bot_create" } });
    sections.push(section(tr(b::AHEAD_TITLE), vec![note(tr(b::AHEAD_BODY)), create]));
    if let Some((name, token)) = &st.bot_token {
        let actions = [act(tr("Copy token"), false, json!({ "type": "copy", "text": token, "toast": tr(b::COPIED) }), None), act(tr(b::TOKEN_DISMISS), false, json!({ "type": "bot_token_seen" }), None)];
        sections.push(cards("", vec![json!({ "id": "token", "title": trf!(b::TOKEN_READY, name), "chips": [], "lines": [{ "text": token, "note": b::token_body() }], "actions": actions })]));
    }
    sections.push(if answered.is_empty() { section(tr(b::ANSWERED), vec![note(tr(b::NO_BOTS))]) } else { cards(tr(b::ANSWERED), answered) });
    page("bots", sections, toast)
}

pub fn tick(st: &mut ServerState, command: &Value) -> Option<Value> {
    if command["type"] == "bot_token_seen" {
        st.bot_token = None;
        return Some(bots(st, None));
    }
    let (id, permission) = (command["id"].as_str()?, command["permission"].as_str()?);
    let bot = st.bots.as_ref()?.iter().find(|b| b.registration_id == id)?;
    if !bot.requested.iter().chain(&bot.more).any(|p| p == permission) {
        return None;
    }
    st.tick_bot(id, permission);
    Some(bots(st, None))
}

// What a button on one of the cards asked for, checked against what the server sent.
pub fn decide(st: &ServerState, command: &Value) -> Option<Command> {
    if command["type"] == "bot_policy" {
        return Some(Command::BotPolicy(if command["on"] == "true" { Policy::Request } else { Policy::Disabled }));
    }
    if command["type"] == "bot_create" {
        let name: String = command["value"].as_str()?.trim().chars().take(b::MAX_NICKNAME).collect();
        return b::can_create(&name, false).then_some(Command::RegisterBot(name));
    }
    let id = command["id"].as_str()?;
    match command["type"].as_str()? {
        "bot_approve" => st.answer_bot(id, true),
        "bot_decline" => st.answer_bot(id, false),
        "bot_revoke" => st.bots.as_ref()?.iter().any(|b| b.registration_id == id).then(|| Command::RevokeBot(id.into())),
        "report_resolve" => {
            let report = st.reports.iter().find(|r| r.message_id == id)?;
            Some(Command::ResolveReport(rp::resolve_payload(report, MessageAction::parse(command["action"].as_str()?)?)))
        }
        "user_report_resolve" => {
            st.user_reports.iter().find(|r| r.reported_server_user_id == id)?;
            Some(Command::ResolveUserReport(rp::resolve_user_payload(id, UserAction::parse(command["action"].as_str()?)?)))
        }
        "join_request_decide" => {
            st.join_requests.iter().find(|r| r.gryt_user_id == id)?;
            Some(Command::DecideJoinRequest { gryt_user_id: id.into(), decision: md::Decision::parse(command["decision"].as_str()?) })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ServerState {
        let mut st = ServerState { permissions_known: true, permissions: vec!["view_reports".into(), "kick_members".into(), "manage_join_requests".into()], ..Default::default() };
        st.apply_reports(
            vec![serde_json::from_value(json!({ "messageId": "m1", "conversationId": "c", "messageText": "buy now", "attachments": ["f1"], "enrichedAttachments": [{ "file_id": "f1", "mime": "image/png", "original_name": "a.png" }], "senderServerUserId": "spam", "senderNickname": "Spammer", "reportCount": 2, "reporters": ["u"] })).unwrap()],
            vec![serde_json::from_value(json!({ "reportedServerUserId": "rude", "reportedNickname": "Rude", "reportCount": 1, "reasons": [{ "reporterServerUserId": "u", "reporterNickname": "Kim", "reason": "Shouting" }] })).unwrap()],
        );
        st
    }

    #[test]
    fn a_report_card_offers_only_what_you_may_do_and_asks_first() {
        let st = state();
        let page = reports(&st, &|id, _| format!("/{id}"), None)["page"].clone();
        let labels = |card: &Value| card["actions"].as_array().unwrap().iter().map(|a| (a["label"].as_str().unwrap().to_string(), !a["confirm"].is_null())).collect::<Vec<_>>();
        let person = &page["sections"][1]["cards"][0];
        assert_eq!(labels(person), [("Dismiss".into(), false), ("Kick".into(), true)]);
        assert_eq!((person["lines"][0]["text"].as_str(), person["lines"][0]["note"].as_str()), (Some("Shouting"), Some("Kim")));
        let message = &page["sections"][2]["cards"][0];
        assert_eq!(labels(message), [("Dismiss".into(), false), ("Delete".into(), true), ("Ban".into(), true)]);
        assert_eq!(message["files"][0]["url"], "/f1");
    }

    #[test]
    fn a_button_sends_back_the_command_its_card_carried() {
        let st = state();
        let page = reports(&st, &|_, _| String::new(), None)["page"].clone();
        let Some(Command::ResolveReport(sent)) = decide(&st, &page["sections"][2]["cards"][0]["actions"][2]["command"]) else { panic!("a report answer") };
        assert_eq!((sent["action"].as_str(), sent["senderServerUserId"].as_str()), (Some("delete_all_and_ban"), Some("spam")));
        assert!(decide(&st, &json!({ "type": "report_resolve", "id": "gone", "action": "delete" })).is_none());
        assert!(decide(&st, &json!({ "type": "user_report_resolve", "id": "rude", "action": "promote" })).is_none());
    }

    #[test]
    fn a_bot_gets_only_what_it_asked_for_and_you_ticked() {
        let mut st = ServerState::default();
        let bot = |id: &str, status: &str, requested: Value, granted: Value, more: Value| serde_json::from_value(json!({ "registrationId": id, "botId": format!("bot-{id}"), "nickname": id, "status": status, "requested": requested, "granted": granted, "more": more, "rank": 5 })).unwrap();
        st.apply_bots(vec![bot("new", "pending", json!(["read_messages", "send_messages"]), json!([]), json!([])), bot("old", "approved", json!([]), json!(["read_messages"]), json!(["kick_members"]))], Policy::Request);
        let shown = bots(&st, None)["page"]["sections"].clone();
        assert_eq!((shown[2]["cards"].as_array().unwrap().len(), shown[4]["cards"].as_array().unwrap().len()), (2, 1));
        assert_eq!(shown[2]["cards"][0]["parts"][1]["on"], true);
        assert!(tick(&mut st, &shown[2]["cards"][0]["parts"][1]["command"]).is_some());
        assert!(tick(&mut st, &json!({ "id": "new", "permission": "manage_server" })).is_none());
        let sent = |st: &ServerState, c: &Value| match decide(st, c) { Some(Command::DecideBot { permissions, rank, approved, .. }) => (permissions, rank, approved), _ => panic!("an answer") };
        assert_eq!(sent(&st, &shown[2]["cards"][0]["actions"][0]["command"]), (vec!["read_messages".to_string()], None, true));
        assert_eq!(sent(&st, &shown[2]["cards"][1]["actions"][0]["command"]), (vec!["read_messages".to_string(), "kick_members".into()], Some(5), true));
        assert!(matches!(decide(&st, &json!({ "type": "bot_policy", "on": "false" })), Some(Command::BotPolicy(Policy::Disabled))));
        assert!(decide(&st, &json!({ "type": "bot_revoke", "id": "gone" })).is_none());
        assert!(matches!(decide(&st, &json!({ "type": "bot_create", "value": " Deploybot " })), Some(Command::RegisterBot(n)) if n == "Deploybot"));
        assert!(decide(&st, &json!({ "type": "bot_create", "value": " " })).is_none());
        st.apply_bot_registered("Deploybot".into(), "secret".into());
        assert!(bots(&st, None).to_string().contains("secret"));
        assert!(!tick(&mut st, &json!({ "type": "bot_token_seen" })).unwrap().to_string().contains("secret"), "shown once");
    }

    #[test]
    fn an_entrys_details_fit_on_a_line() {
        assert_eq!(details(Some(&json!({ "name": "Random", "type": "text", "old": null, "note": "" }))).as_deref(), Some("name: Random \u{b7} type: text"));
        assert_eq!(details(Some(&json!("spam"))).as_deref(), Some("spam"));
        assert_eq!(details(Some(&json!({ "a": null }))), None);
    }

    #[test]
    fn only_the_pages_your_role_opens_get_a_row() {
        let values: Vec<String> = rows(&state()).iter().map(|r| r["value"].as_str().unwrap().into()).collect();
        assert_eq!(values, ["reports", "waiting"]);
    }
}
