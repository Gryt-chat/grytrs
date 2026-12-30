use gryt_core::lang::tr;
use gryt_core::mention_bar::{self, Candidate, Kind};
use gryt_core::permissions::{can_in, knows};
use gryt_session::state::ServerState;
use serde_json::{json, Value};

pub fn search(st: &ServerState, command: &Value) -> Value {
    let conversation = command["conversation_id"].as_str().unwrap_or_default();
    let sigil = command["sigil"].as_str().unwrap_or("@");
    let query = command["query"].as_str().unwrap_or_default();
    let mut response = json!({
        "type": "mention_candidates", "conversation_id": conversation, "sigil": sigil,
        "query": query, "request_id": command["request_id"], "items": [],
    });
    let Some(channel) = st.channels.iter().find(|c| c.id == conversation) else { return response };
    let may = |p: &str| can_in(Some(&channel.answers), |p| st.can(p), p);
    if !may("read_messages") || command["scope"].as_str().is_some_and(|s| s != "channel") {
        return response;
    }
    let mut list = Vec::new();
    let mut add = |kind, id: &str, name: &str, tag: Option<String>, hint: Option<&str>| {
        if !name.contains([']', '[', '\n', '\r']) && !name.ends_with('\\') {
            list.push(Candidate { kind, id: id.into(), name: name.into(), tag, hint: hint.map(str::to_owned), colour: None });
        }
    };
    if sigil == "#" {
        for c in &st.channels {
            if can_in(Some(&c.answers), |p| st.can(p), "read_messages") {
                add(Kind::Channel, &c.id, &c.name, None, None);
            }
        }
    } else if sigil == "@" {
        for m in &st.members {
            if !matches!(m.id.as_str(), "everyone" | "here") {
                add(Kind::Member, &m.id, &m.name, m.tag.clone(), None);
            }
        }
        if knows(&st.catalogue, "mention_everyone") {
            let mass = (st.permissions_known || channel.answers.my_permissions.is_some()) && may("mention_everyone");
            if mass {
                add(Kind::Everyone, "everyone", "everyone", None, Some(tr(mention_bar::EVERYONE_HINT)));
                add(Kind::Here, "here", "here", None, Some(tr(mention_bar::HERE_HINT)));
            }
            for r in &st.roles {
                if mass || r.mentionable {
                    add(Kind::Role, &r.id, &r.name, None, Some(tr("Role")));
                }
            }
        }
    }
    response["items"] = Value::Array(mention_bar::filter(&list, query).into_iter().map(|item| {
        let kind = match item.kind {
            Kind::Member => "member", Kind::Channel => "channel", Kind::Role => "role",
            Kind::Everyone => "everyone", Kind::Here => "here",
        };
        let insert = match item.kind {
            Kind::Here | Kind::Everyone => format!("[@{}](mention:{}) ", item.name, item.id),
            _ => item.insert(),
        };
        let avatar = (item.kind == Kind::Member).then(|| st.members.iter().find(|m| m.id == item.id).and_then(|m| m.avatar.as_deref())).flatten();
        let color = (item.kind == Kind::Role).then(|| st.roles.iter().find(|r| r.id == item.id).and_then(|r| r.color.as_deref())).flatten();
        json!({ "kind": kind, "id": item.id, "name": item.name, "tag": item.tag, "hint": item.hint, "insert": insert, "avatar": avatar, "color": color })
    }).collect());
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_scope_and_identity_are_preserved() {
        let mut st = ServerState::default();
        st.apply_channels(serde_json::from_value(json!([
            {"id":"a","name":"chat","myPermissions":["read_messages","mention_everyone"]},
            {"id":"b","name":"private","myPermissions":[]}
        ])).unwrap());
        st.apply_members(serde_json::from_value(json!([
            {"serverUserId":"u1","nickname":"Ada"}, {"serverUserId":"u2","nickname":"Ada"}
        ])).unwrap());
        let ask = |st: &ServerState, q: &str| search(st, &json!({"conversation_id":"a","query":q,"request_id":"r"}));
        let hits = ask(&st, "ada");
        assert_eq!(hits["request_id"], "r");
        assert_eq!(hits["items"].as_array().unwrap().len(), 2);
        assert_ne!(hits["items"][0]["insert"], hits["items"][1]["insert"]);
        assert_eq!(ask(&st, "everyone")["items"], json!([]));
        assert_eq!(search(&st, &json!({"conversation_id":"a","scope":"dm"}))["items"], json!([]));
        assert_eq!(search(&st, &json!({"conversation_id":"a","sigil":"#"}))["items"].as_array().unwrap().len(), 1);
        st.catalogue.push("mention_everyone".into());
        assert_eq!(ask(&st, "everyone")["items"][0]["insert"], "[@everyone](mention:everyone) ");
        st.channels[0].answers.my_permissions = Some(vec!["read_messages".into()]);
        assert_eq!(ask(&st, "everyone")["items"], json!([]));
        st.roles = serde_json::from_value(json!([{"id":"mod","name":"Mods","mentionable":true},{"id":"admin","name":"Admins"}])).unwrap();
        assert_eq!(ask(&st, "mod")["items"][0]["insert"], "[@Mods](role:mod) ");
        assert_eq!(ask(&st, "admin")["items"], json!([]));
    }
}
